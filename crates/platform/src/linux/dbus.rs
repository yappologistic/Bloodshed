//! Short, blocking D-Bus conversations. Nothing stays connected between calls, so nothing wakes
//! the process while it is hidden.

use super::limit::{LIMIT, within};
use crate::{Failure, Result};
use futures_core::Stream;
use serde::ser::Serialize;
use std::collections::HashMap;
use std::pin::Pin;
use std::time::Duration;
use zbus::{Connection, DynamicType, Message, Variant, block_on, connection::Builder};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    Session,
    System,
}

pub type Options<'a> = HashMap<&'a str, Variant<'a>>;

pub async fn connect(bus: Bus, patience: Duration) -> Result<Connection> {
    let (builder, name) = match bus {
        Bus::Session => (Builder::session(), "session"),
        Bus::System => (Builder::system(), "system"),
    };
    let failed = |why: String| Failure::Failed(format!("Could not reach the {name} bus: {why}"));
    // The time limit for calls does not cover the greeting.
    match within(LIMIT, builder.method_timeout(patience).build()).await {
        Some(bus) => bus.map_err(|e| failed(e.to_string())),
        None => Err(failed("it does not answer.".into())),
    }
}

/// Who to call: service, object, interface, method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Method<'a>(pub &'a str, pub &'a str, pub &'a str, pub &'a str);

pub fn call<B: Serialize + DynamicType>(bus: Bus, method: Method<'_>, body: &B) -> Result<Message> {
    call_for(bus, method, body, Duration::from_secs(5))
}

pub fn call_for<B: Serialize + DynamicType>(
    bus: Bus,
    method: Method<'_>,
    body: &B,
    patience: Duration,
) -> Result<Message> {
    block_on(async { on(&connect(bus, patience).await?, method, body).await })
}

pub async fn on<B: Serialize + DynamicType>(
    bus: &Connection,
    Method(service, path, interface, name): Method<'_>,
    body: &B,
) -> Result<Message> {
    bus.call_method(Some(service), path, Some(interface), name, body).await.map_err(explain)
}

/// An absent service or method means "not on this desktop"; the caller may try the next one.
fn explain(error: zbus::Error) -> Failure {
    use zbus::{Error, fdo};
    match error {
        Error::FDO(inner) => match *inner {
            fdo::Error::ServiceUnknown(m)
            | fdo::Error::NameHasNoOwner(m)
            | fdo::Error::UnknownMethod(m)
            | fdo::Error::UnknownObject(m)
            | fdo::Error::UnknownInterface(m) => Failure::Unsupported(m),
            fdo::Error::AccessDenied(m)
            | fdo::Error::AuthFailed(m)
            | fdo::Error::InteractiveAuthorizationRequired(m) => Failure::Permission(m),
            other => Failure::Failed(other.to_string()),
        },
        Error::MethodError(name, text, _) => Failure::Failed(text.unwrap_or_else(|| name.to_string())),
        other => Failure::Failed(other.to_string()),
    }
}

/// The next message, or `None` after `limit` without one.
pub async fn next_within(stream: &mut zbus::MessageStream, limit: Duration) -> Option<Message> {
    within(limit, std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx))).await??.ok()
}
