//! Instance icons stored as files in the instance folder, served over the `instance-icon` scheme.

use std::path::Path;

use base64::Engine;
use sha1::{Digest, Sha1};
use tauri::http::{header, Response, StatusCode};
use tauri::AppHandle;

use crate::error::Result;
use crate::paths;

pub const SCHEME: &str = "instance-icon";
const PREFIX: &str = "instance-icon:";
const FILE_PREFIX: &str = "icon-";

fn ext_for_mime(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

fn mime_for_ext(ext: &str) -> Option<&'static str> {
    match ext {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

fn is_icon_file_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix(FILE_PREFIX) else {
        return false;
    };
    let Some((hash, ext)) = rest.split_once('.') else {
        return false;
    };
    !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit()) && mime_for_ext(ext).is_some()
}

fn parse_ref(icon: &str) -> Option<(&str, &str)> {
    let (id, file) = icon.strip_prefix(PREFIX)?.split_once('/')?;
    is_icon_file_name(file).then_some((id, file))
}

fn decode_data_uri(icon: &str) -> Option<(&'static str, Vec<u8>)> {
    let (meta, payload) = icon.strip_prefix("data:")?.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    let ext = ext_for_mime(&mime.to_ascii_lowercase())?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(payload.trim()).ok()?;
    (!bytes.is_empty()).then_some((ext, bytes))
}

fn write_icon(dir: &Path, instance_id: &str, ext: &str, bytes: &[u8]) -> Result<String> {
    let hash = hex::encode(Sha1::digest(bytes));
    let name = format!("{FILE_PREFIX}{}.{ext}", &hash[..16]);
    std::fs::create_dir_all(dir)?;
    let path = dir.join(&name);
    if !path.exists() {
        paths::write_atomic(&path, bytes)?;
    }
    Ok(format!("{PREFIX}{instance_id}/{name}"))
}

pub fn normalize(app: &AppHandle, instance_id: &str, icon: Option<String>) -> Result<Option<String>> {
    let dir = paths::instance_dir(app, instance_id)?;
    let icon = match icon {
        Some(icon) => {
            if let Some((ext, bytes)) = decode_data_uri(&icon) {
                Some(write_icon(&dir, instance_id, ext, &bytes)?)
            } else if let Some((owner, file)) = parse_ref(&icon).filter(|(owner, _)| *owner != instance_id) {
                let source = paths::instance_dir(app, owner)?.join(file);
                match std::fs::read(&source) {
                    Ok(bytes) => {
                        let ext = file.rsplit('.').next().unwrap_or("png");
                        Some(write_icon(&dir, instance_id, ext, &bytes)?)
                    }
                    Err(_) => None,
                }
            } else {
                Some(icon)
            }
        }
        None => None,
    };
    remove_stale(&dir, icon.as_deref().and_then(parse_ref).map(|(_, file)| file));
    Ok(icon)
}

fn remove_stale(dir: &Path, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if is_icon_file_name(name) && Some(name) != keep {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

pub fn serve(app: &AppHandle, uri_path: &str) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap()
    };
    let path = uri_path.replace("%2F", "/").replace("%2f", "/");
    let Some((id, file)) = path.trim_start_matches('/').split_once('/') else {
        return not_found();
    };
    if !is_icon_file_name(file) {
        return not_found();
    }
    let Ok(dir) = paths::instance_dir(app, id) else {
        return not_found();
    };
    let Ok(bytes) = std::fs::read(dir.join(file)) else {
        return not_found();
    };
    let mime = file.rsplit('.').next().and_then(mime_for_ext).unwrap_or("image/png");
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .body(bytes)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_only_icon_file_names() {
        assert!(is_icon_file_name("icon-0123abcd.png"));
        assert!(is_icon_file_name("icon-ff.webp"));
        assert!(!is_icon_file_name("icon-.png"));
        assert!(!is_icon_file_name("icon-zz.png"));
        assert!(!is_icon_file_name("icon-ab.svg"));
        assert!(!is_icon_file_name("instance.json"));
        assert!(!is_icon_file_name("icon-ab.png/../x"));
    }

    #[test]
    fn parses_references() {
        assert_eq!(parse_ref("instance-icon:abc/icon-12.png"), Some(("abc", "icon-12.png")));
        assert_eq!(parse_ref("instance-icon:abc/instance.json"), None);
        assert_eq!(parse_ref("data:image/png;base64,AAAA"), None);
    }

    #[test]
    fn decodes_base64_image_data_uris() {
        let (ext, bytes) = decode_data_uri("data:image/png;base64,iVBORw==").unwrap();
        assert_eq!(ext, "png");
        assert_eq!(bytes, vec![0x89, 0x50, 0x4e, 0x47]);
        assert!(decode_data_uri("data:image/svg+xml;base64,PHN2Zz4=").is_none());
        assert!(decode_data_uri("data:image/png,raw").is_none());
        assert!(decode_data_uri("https://example.com/a.png").is_none());
    }
}
