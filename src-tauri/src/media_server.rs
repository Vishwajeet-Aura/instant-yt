use std::io::{Read, Seek, SeekFrom};

pub const PORT: u16 = 47331;

/// Tiny localhost range server for previewing downloaded videos and
/// frame thumbnails in the webview. Binds 127.0.0.1 only.
pub fn start() {
    std::thread::spawn(|| {
        let server = match tiny_http::Server::http(("127.0.0.1", PORT)) {
            Ok(s) => s,
            Err(_) => return, // already running
        };
        for request in server.incoming_requests() {
            std::thread::spawn(move || handle(request));
        }
    });
}

fn handle(request: tiny_http::Request) {
    let url = request.url().to_string();
    let Some(path_enc) = url.split("path=").nth(1) else {
        let _ = request.respond(tiny_http::Response::empty(400));
        return;
    };
    let path = urlencoding::decode(path_enc)
        .map(|c| c.into_owned())
        .unwrap_or_default();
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
                let _ = request.respond(
                    tiny_http::Response::from_data(buf).with_status_code(206).with_headers(headers),
                );
                return;
            }
        }
    }
    let headers = vec![
        tiny_http::Header::from_bytes(&b"Content-Type"[..], mime.as_bytes()).unwrap(),
        tiny_http::Header::from_bytes(&b"Accept-Ranges"[..], &b"bytes"[..]).unwrap(),
    ];
    let _ = request.respond(tiny_http::Response::from_file(file).with_headers(headers));
}
