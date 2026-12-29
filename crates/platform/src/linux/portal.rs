//! The desktop portals: the way to take a screenshot or press keys where the compositor keeps both
//! to itself. The first use of each shows the desktop's own question.

use super::dbus::{Bus, Method, Options, call, connect, next_within, on};
use super::env::Env;
use super::x11::{CONTROL, LEFT, LETTER_V, PASTED, SHIFT};
use crate::{Bitmap, Failure, Result};
use serde::ser::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use zbus::{
    Connection, DynamicType, MatchRule, MessageStream, ObjectPath, OwnedVariant, Variant, block_on, message::Type,
};

const SERVICE: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";
const KEYS: &str = "org.freedesktop.portal.RemoteDesktop";
/// The desktop file we are installed under, which is how portals remember an answer.
pub const APP_ID: &str = "io.github.yappologistic.Bloodshed";
/// People read the question before they answer it.
const DECIDE: Duration = Duration::from_secs(180);

type Results = HashMap<String, OwnedVariant>;

async fn open() -> Result<Connection> {
    let bus = connect(Bus::Session, Duration::from_secs(20)).await?;
    // Only newer portals know this call, and older ones find the app by other means.
    _ = on(
        &bus,
        Method(SERVICE, DESKTOP, "org.freedesktop.host.portal.Registry", "Register"),
        &(APP_ID, Options::new()),
    )
    .await;
    Ok(bus)
}

/// Whether this desktop's portal has the interface.
pub fn offers(interface: &str) -> bool {
    let get = Method(SERVICE, DESKTOP, "org.freedesktop.DBus.Properties", "Get");
    call(Bus::Session, get, &(interface, "version")).is_ok()
}

fn token() -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    format!("bloodshed_{}_{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// Sends a request and waits for its answer, which comes as a signal on an object of its own.
async fn request<B: Serialize + DynamicType>(
    bus: &Connection,
    interface: &str,
    method: &str,
    token: &str,
    body: &B,
) -> Result<Results> {
    let odd = |e: zbus::Error| Failure::Failed(e.to_string());
    let sender = bus.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let path = format!("{DESKTOP}/request/{sender}/{token}");
    // Listening starts first, as the answer may come before the call returns.
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .member("Response")
        .path(path)
        .build()
        .map_err(odd)?;
    let mut answers = MessageStream::for_match_rule(rule, bus, None).await.map_err(odd)?;
    on(bus, Method(SERVICE, DESKTOP, interface, method), body).await.map_err(|e| match e {
        Failure::Unsupported(_) => Failure::Unsupported(
            "This desktop has no portal for that. Install xdg-desktop-portal and the backend for your desktop.".into(),
        ),
        e => e,
    })?;
    let message = next_within(&mut answers, DECIDE)
        .await
        .ok_or_else(|| Failure::Failed("The desktop's question was not answered.".into()))?;
    let (code, results): (u32, Results) = message.body().deserialize().map_err(odd)?;
    match code {
        0 => Ok(results),
        1 => Err(Failure::Permission("You declined the desktop's question. Try again to be asked once more.".into())),
        _ => Err(Failure::Failed(
            "The desktop refused. If you said no to it before, allow Bloodshed in the desktop's privacy settings."
                .into(),
        )),
    }
}

/// Every monitor, in one picture.
pub fn screenshot() -> Result<Bitmap> {
    let uri: String = block_on(async {
        let bus = open().await?;
        let token = token();
        let options = Options::from([("handle_token", token.as_str().into()), ("interactive", false.into())]);
        let results = request(&bus, "org.freedesktop.portal.Screenshot", "Screenshot", &token, &("", options)).await?;
        results
            .get("uri")
            .and_then(|v| v.downcast_ref::<String>().ok())
            .ok_or_else(|| Failure::Failed("The portal returned no picture.".into()))
    })?;
    let path = super::launch::uri_path(&uri)
        .ok_or_else(|| Failure::Failed(format!("The portal returned {uri}, which is not a file.")))?;
    let picture = std::fs::read(&path).map_err(|e| Failure::Failed(format!("{}: {e}", path.display())));
    // It was made for this call only, often in the user's Pictures folder.
    _ = std::fs::remove_file(&path);
    decode(&picture?)
}

pub fn decode(bytes: &[u8]) -> Result<Bitmap> {
    let bad = |e: png::DecodingError| Failure::Failed(format!("The picture could not be read: {e}"));
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(bad)?;
    let mut data =
        vec![0; reader.output_buffer_size().ok_or_else(|| Failure::Failed("The picture is too large.".into()))?];
    let info = reader.next_frame(&mut data).map_err(bad)?;
    data.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|&[g, a]| [g, g, g, a]).collect(),
        _ => data,
    };
    Ok(Bitmap { width: info.width, height: info.height, rgba })
}

fn token_file(env: &Env) -> PathBuf {
    env.data.join("bloodshed/remote-desktop")
}

/// Whether the user has allowed key presses before. The desktop can still have taken it back.
pub fn allowed(env: &Env) -> bool {
    token_file(env).is_file()
}

/// Opens a keyboard session, sends Ctrl+V (with Shift for a terminal) and so many times Left unless
/// only the question was wanted, and closes it.
pub fn keys(env: &Env, paste: Option<(bool, u32)>) -> Result<()> {
    block_on(async {
        let bus = open().await?;
        let (first, second, third, name) = (token(), token(), token(), token());
        let options =
            Options::from([("handle_token", first.as_str().into()), ("session_handle_token", name.as_str().into())]);
        let created = request(&bus, KEYS, "CreateSession", &first, &(options,)).await?;
        let session: String = created
            .get("session_handle")
            .and_then(|v| v.downcast_ref::<String>().ok())
            .ok_or_else(|| Failure::Failed("The portal opened no session.".into()))?;
        let session = ObjectPath::try_from(session).map_err(|e| Failure::Failed(e.to_string()))?;

        let saved = std::fs::read_to_string(token_file(env)).unwrap_or_default();
        // 1 is the keyboard; 2 is "remember until I take it back".
        let mut options = Options::from([
            ("handle_token", second.as_str().into()),
            ("types", 1u32.into()),
            ("persist_mode", 2u32.into()),
        ]);
        if !saved.is_empty() {
            options.insert("restore_token", saved.trim().into());
        }
        request(&bus, KEYS, "SelectDevices", &second, &(&session, options)).await?;
        let options = Options::from([("handle_token", third.as_str().into())]);
        let started = request(&bus, KEYS, "Start", &third, &(&session, "", options)).await;
        if let Err(Failure::Permission(_)) = &started {
            _ = std::fs::remove_file(token_file(env));
        }
        let started = started?;
        // Each token works once, and the answer carries the next.
        if let Some(next) = started.get("restore_token").and_then(|v| v.downcast_ref::<String>().ok()) {
            save(env, &next)?;
        }
        if started.get("devices").and_then(|v| v.downcast_ref::<u32>().ok()).is_some_and(|d| d & 1 == 0) {
            return Err(Failure::Permission("The keyboard was not allowed, so press Ctrl+V yourself.".into()));
        }
        if let Some((terminal, back)) = paste {
            let mut held = vec![CONTROL];
            if terminal {
                held.push(SHIFT);
            }
            held.push(LETTER_V);
            let presses = held.iter().map(|k| (*k, 1u32)).chain(held.iter().rev().map(|k| (*k, 0u32)));
            let lefts = (0..back).flat_map(|_| [(LEFT, 1), (LEFT, 0)]);
            for (i, (key, state)) in presses.chain(lefts).enumerate() {
                if i == held.len() * 2 {
                    std::thread::sleep(PASTED);
                }
                on(
                    &bus,
                    Method(SERVICE, DESKTOP, KEYS, "NotifyKeyboardKeysym"),
                    &(&session, HashMap::<&str, Variant<'_>>::new(), key as i32, state),
                )
                .await?;
            }
        }
        _ = on(&bus, Method(SERVICE, session.as_str(), "org.freedesktop.portal.Session", "Close"), &()).await;
        Ok(())
    })
}

/// Readable by the user alone: it stands for a permission.
fn save(env: &Env, token: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = token_file(env);
    let write = || {
        std::fs::create_dir_all(path.parent().expect("inside the data folder"))?;
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?
            .write_all(token.as_bytes())
    };
    write().map_err(|e| Failure::Failed(format!("{}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_decode_to_rgba() {
        for (color, data, expect) in [
            (png::ColorType::Rgb, vec![1, 2, 3, 4, 5, 6], vec![1, 2, 3, 255, 4, 5, 6, 255]),
            (png::ColorType::Grayscale, vec![7, 9], vec![7, 7, 7, 255, 9, 9, 9, 255]),
            (png::ColorType::Rgba, vec![1, 2, 3, 4, 5, 6, 7, 8], vec![1, 2, 3, 4, 5, 6, 7, 8]),
        ] {
            let mut file = Vec::new();
            let mut encoder = png::Encoder::new(&mut file, 2, 1);
            encoder.set_color(color);
            encoder.write_header().unwrap().write_image_data(&data).unwrap();
            assert_eq!(decode(&file), Ok(Bitmap { width: 2, height: 1, rgba: expect }));
        }
        assert!(decode(b"not a picture").is_err());
    }
}
