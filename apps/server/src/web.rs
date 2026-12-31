//! The browser app's files (r33 L7). When `SAM_WEB_DIR` names a folder, the server also serves SAM's browser build from
//! it, at the server's own address: the folder's `index.html` at `/` and every other file at `/web/<name>`. Nothing about
//! the API under `/api` changes, and no CORS header is added, because the page and the API are one origin.
//!
//! Types: `.wasm` is `application/wasm`, `.js` and `.mjs` are `text/javascript`, `.css` is `text/css`. A file whose name
//! carries a content hash (a run of 8 or more hexadecimal digits between `-` or `.` marks, as `sam_web-3fa9c01b.wasm`) may
//! be cached for a year; `index.html` and every other name is sent with `no-cache`, so a new release shows at the next visit.
//! A file that has its compressed copy beside it (`<name>.br`) is sent as that copy to a browser that takes it.
//! Only `GET` and `HEAD` are answered here; every other request keeps the answer it had before (404).
use axum::{
    Router,
    body::Body,
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use std::path::{Component, Path, PathBuf};

/// The folder `SAM_WEB_DIR` names, when it is set.
pub(crate) fn dir_from_settings() -> Option<PathBuf> {
    crate::settings::var_os("SAM_WEB_DIR").map(PathBuf::from)
}

/// A plain-words problem with `SAM_WEB_DIR`, for `check-settings` and `serve`; `None` when it is fine or not set.
pub(crate) fn settings_problem() -> Option<String> {
    let dir = dir_from_settings()?;
    if !dir.is_dir() {
        return Some(format!("SAM_WEB_DIR is {}, which is not a folder. Name the folder that holds the browser app's index.html.", dir.display()));
    }
    if !dir.join("index.html").is_file() {
        return Some(format!("SAM_WEB_DIR is {}, which has no index.html. Name the folder that holds the browser app's files.", dir.display()));
    }
    None
}

/// `router` with the browser app added when `SAM_WEB_DIR` is set; `router` itself when it is not.
pub(crate) fn serve_from_settings(router: Router) -> Router {
    match dir_from_settings() {
        Some(dir) => with_dir(router, dir),
        None => router,
    }
}

/// `router` with the files of `dir` answering every GET or HEAD the API has no route for under `/` and `/web/`.
pub(crate) fn with_dir(router: Router, dir: PathBuf) -> Router {
    router.fallback(move |method: Method, uri: Uri, asked: HeaderMap| {
        let dir = dir.clone();
        async move { answer(&dir, &method, uri.path(), takes_brotli(&asked)).await }
    })
}

/// Whether the browser said it takes a file compressed with Brotli (`Accept-Encoding: gzip, br;q=0.9`).
fn takes_brotli(asked: &HeaderMap) -> bool {
    asked.get_all(header::ACCEPT_ENCODING).iter().filter_map(|value| value.to_str().ok()).flat_map(|value| value.split(',')).any(|one| {
        let mut parts = one.split(';').map(str::trim);
        parts.next() == Some("br") && !parts.any(|part| part.strip_prefix("q=").is_some_and(|q| q.parse::<f32>() == Ok(0.)))
    })
}

async fn answer(dir: &Path, method: &Method, path: &str, brotli: bool) -> Response {
    let relative = match file_for(path) {
        Some(relative) => relative,
        None => return StatusCode::NOT_FOUND.into_response(),
    };
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::NOT_FOUND.into_response();
    }
    let full = dir.join(&relative);
    let root = dir.to_path_buf();
    let head = method == Method::HEAD;
    let read = tokio::task::spawn_blocking(move || {
        let copy = full.file_name().map(|name| { let mut name = name.to_owned(); name.push(".br"); full.with_file_name(name) }).filter(|copy| copy.is_file());
        match &copy {
            Some(copy) if brotli => read_inside(&root, copy).map(|bytes| (bytes, true, true)),
            _ => read_inside(&root, &full).map(|bytes| (bytes, false, copy.is_some())),
        }
    }).await;
    match read {
        Ok(Some((bytes, compressed, two))) => {
            let name = relative.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let length = bytes.len();
            let mut response = Response::new(if head { Body::empty() } else { Body::from(bytes) });
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type(name)));
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache_control(name)));
            headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
            if compressed { headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("br")); }
            if two { headers.insert(header::VARY, HeaderValue::from_static("accept-encoding")); }
            headers.insert(HeaderName::from_static("x-content-type-options"), HeaderValue::from_static("nosniff"));
            // Nobody may show SAM inside a page of their own and lead a signed-in person's clicks.
            headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
            headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("frame-ancestors 'none'"));
            headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
            response
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The path inside the web folder that a request path asks for: `/` and `/index.html` are the index, `/web/<name>` is
/// `<name>`. `None` for anything else, for an empty name and for any name that is not plain (`..`, a drive, a leading `/`).
pub(crate) fn file_for(path: &str) -> Option<PathBuf> {
    if path == "/" || path == "/index.html" {
        return Some(PathBuf::from("index.html"));
    }
    let name = path.strip_prefix("/web/")?;
    if name.is_empty() || name.contains('\\') || name.contains('\0') || name.contains('%') {
        return None;
    }
    let mut relative = PathBuf::new();
    for part in Path::new(name).components() {
        match part {
            Component::Normal(piece) => relative.push(piece),
            _ => return None,
        }
    }
    if relative.as_os_str().is_empty() { None } else { Some(relative) }
}

/// The file's bytes, only when it is a regular file that really lies inside the web folder (a link out of it is refused).
fn read_inside(root: &Path, full: &Path) -> Option<Vec<u8>> {
    let root = root.canonicalize().ok()?;
    let real = full.canonicalize().ok()?;
    if !real.starts_with(&root) || !real.is_file() {
        return None;
    }
    std::fs::read(real).ok()
}

pub(crate) fn content_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") | Some("map") | Some("webmanifest") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("otf") => "font/otf",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A year for a file named with its content hash, `no-cache` (check with the server every time) for everything else.
pub(crate) fn cache_control(name: &str) -> &'static str {
    if name != "index.html" && has_content_hash(name) { "public, max-age=31536000, immutable" } else { "no-cache" }
}

/// Whether the name holds a run of 8 or more hexadecimal digits that starts after a `-`, `_` or `.` and stops at a `.`,
/// `-` or the end (`app-3fa9c01b.js`, `sam_web_bg.3fa9c01b5d.wasm`).
fn has_content_hash(name: &str) -> bool {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    stem.split(['-', '_', '.']).skip(1).any(|piece| piece.len() >= 8 && piece.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_map_to_plain_names_only() {
        assert_eq!(file_for("/"), Some(PathBuf::from("index.html")));
        assert_eq!(file_for("/index.html"), Some(PathBuf::from("index.html")));
        assert_eq!(file_for("/web/app-3fa9c01b.js"), Some(PathBuf::from("app-3fa9c01b.js")));
        assert_eq!(file_for("/web/sub/a.css"), Some(PathBuf::from("sub").join("a.css")));
        for refused in ["/web/", "/web/../x", "/web/a/../../x", "/web//etc/passwd", "/web/a\\b", "/web/%2e%2e/x", "/api/v1/projects", "/other"] {
            assert_eq!(file_for(refused), None, "{refused}");
        }
    }

    #[tokio::test]
    async fn a_compressed_copy_goes_to_whoever_takes_it() {
        let dir = std::env::temp_dir().join(format!("sam-web-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in [("a-3fa9c01b.wasm", "the whole program"), ("a-3fa9c01b.wasm.br", "small"), ("b.js", "one")] { std::fs::write(dir.join(name), text).unwrap(); }
        let ask = |name: &'static str, takes: &'static str| {
            let dir = dir.clone();
            async move {
                let mut asked = HeaderMap::new();
                asked.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(takes));
                let answer = answer(&dir, &Method::GET, name, takes_brotli(&asked)).await;
                let told = |name: header::HeaderName| answer.headers().get(name).map(|value| value.to_str().unwrap().to_owned());
                let heads = (told(header::CONTENT_ENCODING), told(header::VARY), told(header::CONTENT_TYPE).unwrap(), told(header::CONTENT_LENGTH).unwrap());
                (String::from_utf8(axum::body::to_bytes(answer.into_body(), 100).await.unwrap().to_vec()).unwrap(), heads)
            }
        };
        let (br, vary, wasm) = (Some("br".to_owned()), Some("accept-encoding".to_owned()), "application/wasm".to_owned());
        assert_eq!(ask("/web/a-3fa9c01b.wasm", "gzip, deflate, br, zstd").await, ("small".into(), (br, vary.clone(), wasm.clone(), "5".into())));
        for takes in ["gzip, deflate", "br;q=0, gzip", "brotli"] {
            assert_eq!(ask("/web/a-3fa9c01b.wasm", takes).await, ("the whole program".into(), (None, vary.clone(), wasm.clone(), "17".into())), "{takes}");
        }
        assert_eq!(ask("/web/b.js", "br").await, ("one".into(), (None, None, "text/javascript; charset=utf-8".into(), "3".into())));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn types_and_caching_follow_the_file_name() {
        assert_eq!(content_type("a.wasm"), "application/wasm");
        assert_eq!(content_type("a.js"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("a.css"), "text/css; charset=utf-8");
        assert_eq!(cache_control("index.html"), "no-cache");
        assert_eq!(cache_control("sam_web.js"), "no-cache");
        assert_eq!(cache_control("sam_web-3fa9c01b.wasm"), "public, max-age=31536000, immutable");
        assert_eq!(cache_control("sam_web_bg.3fa9c01b5d.wasm"), "public, max-age=31536000, immutable");
    }
}
