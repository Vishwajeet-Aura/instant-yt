use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

pub const PORT: u16 = 47331;

/// Tiny localhost range server for previewing downloaded videos and
/// frame thumbnails in the webview. Binds 127.0.0.1 only.
pub fn start(allowed_root: PathBuf) {
    let root = std::fs::canonicalize(&allowed_root).unwrap_or(allowed_root);
    std::thread::spawn(move || {
        let server = match tiny_http::Server::http(("127.0.0.1", PORT)) {
            Ok(s) => s,
            Err(_) => return, // already running
        };
        for request in server.incoming_requests() {
            let root = root.clone();
            std::thread::spawn(move || handle(request, &root));
        }
    });
}

fn handle(request: tiny_http::Request, allowed_root: &std::path::Path) {
    let url = request.url().to_string();
    let Some(path_enc) = url.split("path=").nth(1) else {
        let _ = request.respond(tiny_http::Response::empty(400));
        return;
    };
    let path = urlencoding::decode(path_enc)
        .map(|c| c.into_owned())
        .unwrap_or_default();
    // Preview only ever needs media/frames/thumbnails under app data.
    // Canonicalize (resolves .. and symlinks) and refuse anything outside.
    let canonical = match std::fs::canonicalize(&path) {
        Ok(c) if c.starts_with(allowed_root) => c,
        _ => {
            let _ = request.respond(tiny_http::Response::empty(403));
            return;
        }
    };
    let path = canonical.to_string_lossy().into_owned();
    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(_) => {
            let _ = request.respond(tiny_http::Response::empty(404));
            return;
        }
    };
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    let mime = if path.ends_with(".mp4") {
        "video/mp4"
    } else if path.ends_with(".webm") {
        "video/webm"
    } else if path.ends_with(".png") {
        "image/png"
    } else {
        "image/jpeg"
    };
    let range = request
        .headers()
        .iter()
        .find(|h| h.field.as_str().to_ascii_lowercase() == "range")
        .map(|h| h.value.as_str().to_string());

    if let Some(range) = range {
        if let Some(spec) = range.strip_prefix("bytes=") {
            let mut parts = spec.split('-');
            let start: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
            let end: u64 = parts
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(len.saturating_sub(1))
                .min(len.saturating_sub(1));
            if start <= end && len > 0 {
                let _ = file.seek(SeekFrom::Start(start));
                let mut buf = vec![0u8; (end - start + 1) as usize];
                let _ = file.read_exact(&mut buf);
                let headers = vec![
                    tiny_http::Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap(),
                    tiny_http::Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap(),
                    tiny_http::Header::from_bytes(
                        &b"Content-Range"[..],
                        format!("bytes {start}-{end}/{len}").as_bytes(),
                    )
                    .unwrap(),
                ];
                let mut response =
                    tiny_http::Response::from_data(buf).with_status_code(206);
                for header in headers {
                    response.add_header(header);
                }
                let _ = request.respond(response);
                return;
            }
        }
    }
    let headers = vec![
        tiny_http::Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap(),
        tiny_http::Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap(),
    ];
    let mut response = tiny_http::Response::from_file(file);
    for header in headers {
        response.add_header(header);
    }
    let _ = request.respond(response);
}
