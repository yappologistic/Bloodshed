//! Icons, drawn once by the shell and kept as PNG files in the cache.

use super::util::Wide;
use ::windows::Win32::Foundation::{GENERIC_WRITE, SIZE};
use ::windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP, ReleaseDC,
};
use ::windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICBitmapEncoderNoCache,
};
use ::windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IBindCtx};
use ::windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use ::windows::core::IUnknown;
use std::path::{Path, PathBuf};

const SIZE_PX: i32 = 64;

/// Path of a PNG for anything the shell can name, or an empty string when it has no icon.
/// `stamp` changes the file name, so an updated app gets a fresh picture. Needs COM.
pub fn icon(cache: &Path, shell_name: &str, stamp: u64) -> String {
    let file = cache.join(format!("{:016x}.png", hash(shell_name, stamp)));
    if !file.exists() && draw(&file, shell_name).is_none() {
        return String::new();
    }
    file.to_str().unwrap_or_default().to_owned()
}

fn hash(name: &str, stamp: u64) -> u64 {
    let bytes = name.bytes().map(|b| b.to_ascii_lowercase()).chain(stamp.to_le_bytes());
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn draw(file: &Path, shell_name: &str) -> Option<()> {
    let name = Wide::new(shell_name).ok()?;
    let (width, height, pixels) = {
        // SAFETY: the name outlives the call; the bitmap is ours and freed by the guard.
        let bitmap = unsafe {
            let item: IShellItemImageFactory = SHCreateItemFromParsingName(name.ptr(), None::<&IBindCtx>).ok()?;
            item.GetImage(SIZE { cx: SIZE_PX, cy: SIZE_PX }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?
        };
        let bitmap = Bitmap(bitmap);
        read(bitmap.0)?
    };
    std::fs::create_dir_all(file.parent()?).ok()?;
    // Two threads may draw the same icon; each writes its own file and the rename is atomic.
    let part = file.with_extension(format!("{:?}.part", std::thread::current().id()).replace(['(', ')'], ""));
    let done = write_png(&part, width, height, &pixels).and_then(|()| std::fs::rename(&part, file).ok());
    if done.is_none() {
        _ = std::fs::remove_file(&part);
    }
    done
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the guard owns the bitmap and no device context has it selected.
        unsafe {
            _ = DeleteObject(self.0.into());
        }
    }
}

pub fn header(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// BGRA with straight alpha.
fn read(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    // SAFETY: the first call only fills the header; the second writes exactly the buffer it describes.
    let pixels = unsafe {
        let screen = GetDC(None);
        let known = GetDIBits(screen, bitmap, 0, 0, None, &mut info, DIB_RGB_COLORS) != 0;
        let (w, h) = (info.bmiHeader.biWidth, info.bmiHeader.biHeight.abs());
        let mut pixels = Vec::new();
        if known && (1..=1024).contains(&w) && (1..=1024).contains(&h) {
            pixels = vec![0u8; (w * h * 4) as usize];
            info = header(w, h);
            let rows =
                GetDIBits(screen, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            if rows != h {
                pixels.clear();
            }
        }
        ReleaseDC(None, screen);
        pixels
    };
    if pixels.is_empty() {
        return None;
    }
    let (w, h) = (info.bmiHeader.biWidth as u32, info.bmiHeader.biHeight.unsigned_abs());
    Some((w, h, straighten(pixels)))
}

/// The shell multiplies colour by alpha. Icons from before alpha existed leave it at zero.
fn straighten(mut pixels: Vec<u8>) -> Vec<u8> {
    let opaque = pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        if opaque {
            p[3] = 255;
            continue;
        }
        let a = u32::from(p[3]);
        if a == 0 {
            continue;
        }
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
        }
    }
    pixels
}

fn write_png(file: &PathBuf, width: u32, height: u32, bgra: &[u8]) -> Option<()> {
    let name = Wide::new(file).ok()?;
    // SAFETY: plain COM calls on objects created here; the buffer holds `height` rows of `width * 4`.
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None::<&IUnknown>, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(name.ptr(), GENERIC_WRITE.0).ok()?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let (mut frame, mut options) = (None, None);
        encoder.CreateNewFrame(&mut frame, &mut options).ok()?;
        let frame = frame?;
        frame.Initialize(options.as_ref()).ok()?;
        frame.SetSize(width, height).ok()?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format).ok()?;
        if format != GUID_WICPixelFormat32bppBGRA {
            return None;
        }
        frame.WritePixels(height, width * 4, bgra).ok()?;
        frame.Commit().ok()?;
        encoder.Commit().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_divided_back_out() {
        assert_eq!(straighten(vec![64, 0, 128, 128, 9, 9, 9, 0]), [128, 0, 255, 128, 9, 9, 9, 0]);
        assert_eq!(straighten(vec![1, 2, 3, 0]), [1, 2, 3, 255]);
    }

    #[test]
    fn the_shell_draws_a_png_once() {
        let _com = super::super::util::Com::enter();
        let dir = std::env::temp_dir().join(format!("bloodshed-icons-{}", std::process::id()));
        let exe = std::env::current_exe().unwrap();
        let path = icon(&dir, exe.to_str().unwrap(), 1);
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(icon(&dir, exe.to_str().unwrap(), 1), path);
        assert_ne!(icon(&dir, exe.to_str().unwrap(), 2), path);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no half-written files stay behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_file_has_no_icon() {
        let _com = super::super::util::Com::enter();
        assert_eq!(icon(&std::env::temp_dir(), r"C:\nowhere\nothing.exe", 0), "");
    }
}
