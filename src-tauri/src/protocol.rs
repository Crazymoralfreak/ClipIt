//! The `clipit://` protocol: pictures of the history for the interface,
//! without megabytes passing through JSON.
//!
//! - `/thumb/<id>?size=<pixels>`: a small copy for a list;
//! - `/image/<id>`: the picture itself;
//! - `/qr/<id>?scale=<pixels>`: the text of an entry as a QR code.
//!
//! A picture is addressed by the number of its entry, never by a path, so the
//! protocol cannot be used to read files.

use std::sync::Arc;

use tauri::http::{header, Request, Response, StatusCode};
use tauri::{AppHandle, Manager, UriSchemeResponder, Url};

use clipit_core::{Error, Result};

use crate::app::Core;

pub const SCHEME: &str = "clipit";

const DEFAULT_THUMB: u32 = 96;
/// The side of one square of a QR code, in pixels.
const DEFAULT_QR_SCALE: u32 = 8;
const MAX_QR_SCALE: u32 = 32;

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Thumb { id: i64, side: u32 },
    Image { id: i64 },
    Qr { id: i64, scale: u32 },
}

/// Windows reaches the protocol at `http://clipit.localhost/...`, macOS at
/// `clipit://localhost/...`: only the path and the query matter.
fn parse(uri: &str) -> Option<Wanted> {
    let url = Url::parse(uri).ok()?;
    let segments: Vec<&str> = url
        .path_segments()?
        .filter(|segment| !segment.is_empty())
        .collect();
    let number = |name: &str, default: u32| {
        url.query_pairs()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.parse().ok())
            .unwrap_or(default)
    };
    match segments.as_slice() {
        ["thumb", id] => Some(Wanted::Thumb {
            id: id.parse().ok()?,
            side: number("size", DEFAULT_THUMB),
        }),
        ["qr", id] => Some(Wanted::Qr {
            id: id.parse().ok()?,
            scale: number("scale", DEFAULT_QR_SCALE).clamp(1, MAX_QR_SCALE),
        }),
        ["image", id] => Some(Wanted::Image {
            id: id.parse().ok()?,
        }),
        _ => None,
    }
}

fn serve(core: &Core, wanted: Wanted) -> Result<Vec<u8>> {
    match wanted {
        Wanted::Thumb { id, side } => core.engine.history.thumbnail(id, side),
        Wanted::Image { id } => core.engine.history.picture(id),
        Wanted::Qr { id, scale } => core.engine.history.qr_picture(id, scale),
    }
}

fn respond(responder: UriSchemeResponder, result: Result<Vec<u8>>) {
    let response = match result {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "image/png")
            // The interface puts the hash of the picture into the address:
            // equal addresses are equal pictures.
            .header(header::CACHE_CONTROL, "private, max-age=86400, immutable")
            .body(bytes),
        Err(error) => {
            let status = if error.code == "notFound" {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::UNPROCESSABLE_ENTITY
            };
            Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
                .body(error.code.into_bytes())
        }
    };
    if let Ok(response) = response {
        responder.respond(response);
    }
}

/// Answers a request of the web view. Called on the main thread, so the
/// reading and the resizing go to the worker pool.
pub fn handle(app: &AppHandle, request: &Request<Vec<u8>>, responder: UriSchemeResponder) {
    let core = app.try_state::<Arc<Core>>().map(|core| Arc::clone(&core));
    let wanted = parse(&request.uri().to_string());
    let (Some(core), Some(wanted)) = (core, wanted) else {
        respond(responder, Err(Error::new("notFound")));
        return;
    };
    tauri::async_runtime::spawn_blocking(move || respond(responder, serve(&core, wanted)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_taken_apart_on_both_systems() {
        assert_eq!(
            parse("http://clipit.localhost/thumb/42?size=192&v=abc"),
            Some(Wanted::Thumb { id: 42, side: 192 })
        );
        assert_eq!(
            parse("clipit://localhost/thumb/7"),
            Some(Wanted::Thumb {
                id: 7,
                side: DEFAULT_THUMB
            })
        );
        assert_eq!(
            parse("http://clipit.localhost/image/42?v=abc"),
            Some(Wanted::Image { id: 42 })
        );
        assert_eq!(
            parse("clipit://localhost/qr/-3?v=abc"),
            Some(Wanted::Qr {
                id: -3,
                scale: DEFAULT_QR_SCALE
            })
        );
        assert_eq!(
            parse("http://clipit.localhost/qr/9?scale=500"),
            Some(Wanted::Qr {
                id: 9,
                scale: MAX_QR_SCALE
            })
        );
    }

    #[test]
    fn a_path_is_never_an_address_of_a_picture() {
        for uri in [
            "http://clipit.localhost/",
            "http://clipit.localhost/thumb",
            "http://clipit.localhost/thumb/abc",
            "http://clipit.localhost/image/..%2F..%2Fsettings.json",
            "http://clipit.localhost/image/1/extra",
            "http://clipit.localhost/file/1",
            "not an address",
        ] {
            assert_eq!(parse(uri), None, "{uri}");
        }
    }
}
