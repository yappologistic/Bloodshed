//! The screen's pixels through ScreenCaptureKit, which needs the user's permission.

use super::server::Server;
use super::windows::scale;
use crate::shared::{bounds, join, meet, outside};
use crate::{Bitmap, Failure, Rect, Result};
use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGDisplayBounds, CGImage, CGImageAlphaInfo,
    CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, kCGColorSpaceSRGB,
};
use objc2_foundation::{NSArray, NSError};
use objc2_screen_capture_kit::{
    SCContentFilter, SCDisplay, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use std::ptr::NonNull;
use std::sync::mpsc;
use std::time::Duration;

pub fn allowed(_: Server) -> bool {
    CGPreflightScreenCaptureAccess()
}
pub fn ask(_: Server) {
    CGRequestScreenCaptureAccess();
}

struct Moved<T>(T);
// SAFETY: these are immutable objects that are handed from the framework's thread to ours once.
unsafe impl<T> Send for Moved<T> {}

const PATIENCE: Duration = Duration::from_secs(10);

fn why(error: *mut NSError) -> Failure {
    // SAFETY: the framework passes a valid error or null.
    match unsafe { error.as_ref() } {
        // Permission withdrawn while running.
        Some(e) if e.code() == -3801 => need(),
        Some(e) => Failure::Failed(e.localizedDescription().to_string()),
        None => Failure::Failed("macOS returned no picture.".into()),
    }
}

fn need() -> Failure {
    Failure::Permission(
        "Allow Bloodshed under System Settings, Privacy & Security, Screen & System Audio Recording.".into(),
    )
}

fn content(_: Server) -> Result<Retained<SCShareableContent>> {
    let (tell, told) = mpsc::channel();
    let done = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
        // SAFETY: valid or null, and retained before the handler returns.
        _ = tell.send(unsafe { Retained::retain(content) }.map(Moved).ok_or_else(|| why(error)));
    });
    // SAFETY: the handler is copied by the call.
    unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
    told.recv_timeout(PATIENCE).map_err(|_| Failure::Failed("macOS did not answer.".into()))?.map(|m| m.0)
}

/// One display, or a part of it measured from its own top left corner.
fn picture(display: &SCDisplay, part: Rect, density: f64) -> Result<Bitmap> {
    let (tell, told) = mpsc::channel();
    let done = RcBlock::new(move |image: *mut CGImage, error: *mut NSError| {
        // SAFETY: valid or null, and retained before the handler returns.
        _ = tell.send(NonNull::new(image).map(|i| Moved(unsafe { CFRetained::retain(i) })).ok_or_else(|| why(error)));
    });
    // SAFETY: plain setters on objects of our own; the handler is copied by the call.
    unsafe {
        let filter =
            SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), display, &NSArray::new());
        let how = SCStreamConfiguration::new();
        how.setSourceRect(CGRect {
            origin: CGPoint { x: part.x as f64, y: part.y as f64 },
            size: CGSize { width: part.w as f64, height: part.h as f64 },
        });
        how.setWidth((part.w as f64 * density).round() as usize);
        how.setHeight((part.h as f64 * density).round() as usize);
        how.setShowsCursor(false);
        SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(&filter, &how, Some(&done));
    }
    let image = told.recv_timeout(PATIENCE).map_err(|_| Failure::Failed("macOS did not answer.".into()))??;
    pixels(&image.0)
}

/// The colours of the web and of hex codes, whatever the display's own are.
fn srgb() -> Option<CFRetained<CGColorSpace>> {
    // SAFETY: a constant of the framework.
    CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))
}

/// Draws the image into memory of a known layout, whatever its own was.
fn pixels(image: &CGImage) -> Result<Bitmap> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let mut rgba = vec![0u8; width * height * 4];
    let colors = srgb();
    // SAFETY: the buffer has exactly this layout and outlives the context.
    let context = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            colors.as_deref(),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }
    .ok_or_else(|| Failure::Failed("The picture is too large.".into()))?;
    let whole =
        CGRect { origin: CGPoint { x: 0.0, y: 0.0 }, size: CGSize { width: width as f64, height: height as f64 } };
    CGContext::draw_image(Some(&context), whole, Some(image));
    drop(context);
    // A screen has nothing behind it.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    Ok(Bitmap { width: width as u32, height: height as u32, rgba })
}

pub fn capture(server: Server, area: Option<Rect>) -> Result<Bitmap> {
    if !allowed(server) {
        return Err(need());
    }
    let content = content(server)?;
    // SAFETY: a plain getter.
    let displays = unsafe { content.displays() };
    let frames: Vec<(Retained<SCDisplay>, Rect, f64)> = displays
        .iter()
        .map(|d| {
            // SAFETY: a plain getter.
            let id = unsafe { d.displayID() };
            let b = CGDisplayBounds(id);
            (
                d,
                Rect { x: b.origin.x as i64, y: b.origin.y as i64, w: b.size.width as i64, h: b.size.height as i64 },
                scale(server, id),
            )
        })
        .collect();
    let area = area.unwrap_or_else(|| bounds(frames.iter().map(|f| f.1)));
    let mut parts = Vec::new();
    for (display, frame, density) in &frames {
        let Some(cut) = meet(area, *frame) else { continue };
        parts.push((cut, picture(display, Rect { x: cut.x - frame.x, y: cut.y - frame.y, ..cut }, *density)?));
    }
    match parts.len() {
        0 => Err(outside()),
        1 => Ok(parts.remove(0).1),
        _ => Ok(join(area, &parts)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_come_out_upright_and_in_order() {
        // Two rows: red over blue.
        let mut source = [255u8, 0, 0, 255, 0, 0, 255, 255];
        let colors = srgb();
        // SAFETY: one pixel wide, two high, four bytes each.
        let context = unsafe {
            CGBitmapContextCreate(
                source.as_mut_ptr().cast(),
                1,
                2,
                8,
                4,
                colors.as_deref(),
                CGImageAlphaInfo::PremultipliedLast.0,
            )
        };
        let image = objc2_core_graphics::CGBitmapContextCreateImage(context.as_deref()).unwrap();
        assert_eq!(pixels(&image).unwrap(), Bitmap { width: 1, height: 2, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255] });
    }

    #[test]
    fn capture_works_or_names_the_permission() {
        let server = Server::for_a_test();
        match capture(server, Some(Rect { x: 0, y: 0, w: 10, h: 10 })) {
            Ok(picture) => {
                assert!(picture.width >= 10 && picture.rgba.len() == (picture.width * picture.height * 4) as usize)
            }
            Err(Failure::Permission(why)) => assert!(!allowed(server) || why.contains("Screen"), "{why}"),
            Err(other) => panic!("{other}"),
        }
    }
}
