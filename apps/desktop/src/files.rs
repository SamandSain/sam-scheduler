//! The one place the desktop reads a file the person chose or writes a file for them. On the desktop every function
//! here is the `std::fs` call the callers made before, with the same error sentences. In the browser there is no file
//! system: a file is read from the uploads this page holds (the person brought it with Browse...), and a file is
//! written as a download to the browser's download folder. A flow that needs a real folder says so in plain words
//! (`needs_files`).
#![allow(dead_code)]
use std::io;
use std::path::Path;

/// What a flow says in the browser when it can only work with a real folder of files.
pub(crate) const NEEDS_FILES: &str = "This is not available in the browser yet: it needs a folder of files.";

/// The text a flow shows in the browser when it cannot write its output there yet (`what` names the output).
pub(crate) fn needs_files(what: &str) -> String {
    format!("{what} cannot be made in the browser yet.")
}

// ---------------------------------------------------------------- desktop

/// The bytes of a file.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    std::fs::read(path)
}

/// The text of a file.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    std::fs::read_to_string(path)
}

/// How many bytes a file holds.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn len(path: impl AsRef<Path>) -> io::Result<u64> {
    std::fs::metadata(path).map(|m| m.len())
}

/// Whether a file (or folder) is there.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

/// A file read for a preview, at most `cap` bytes (a longer file is refused, named).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_capped(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(cap + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// A new file written whole: under a temporary name beside it, then given its own name, so nothing half written is ever
/// left under the final name; an existing file is never replaced and a name Windows would misread is refused (the one
/// writer the command line uses, `sam_domain::safe_files`). The words of a refusal name the file and what to do.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_new_io(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    sam_domain::safe_files::write_new(path.as_ref(), bytes).map_err(io::Error::other)
}

/// A file written whole, replacing what was there (for the few outputs that always did): the same temporary name and
/// rename, so a replaced file is never left half written, and the same check of the name.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_io(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    sam_domain::safe_files::check_output_path(path.as_ref()).map_err(io::Error::other)?;
    sam_domain::safe_files::write_replace(path.as_ref(), bytes).map_err(io::Error::other)
}

// ---------------------------------------------------------------- browser

#[cfg(target_arch = "wasm32")]
thread_local! {
    /// The files the person brought into this page, by virtual path (`upload/<file name>`).
    static UPLOADS: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>> = const { std::cell::RefCell::new(std::collections::BTreeMap::new()) };
}

/// The largest file the browser takes in (the most any SAM reader accepts).
#[cfg(target_arch = "wasm32")]
pub(crate) const MAX_UPLOAD_BYTES: usize = 256 * 1024 * 1024;

/// The virtual path an uploaded file is known by.
#[cfg(target_arch = "wasm32")]
pub(crate) fn upload_path(file_name: &str) -> String {
    format!("upload/{file_name}")
}

/// Keeps an uploaded file's bytes under its virtual path and returns the path.
#[cfg(target_arch = "wasm32")]
pub(crate) fn keep_upload(file_name: &str, bytes: Vec<u8>) -> String {
    let path = upload_path(file_name);
    UPLOADS.with(|u| u.borrow_mut().insert(path.clone(), bytes));
    path
}

/// The upload a typed path names: the exact virtual path, else a file of that name.
#[cfg(target_arch = "wasm32")]
fn find_upload(path: &Path) -> Option<Vec<u8>> {
    let text = path.to_string_lossy().replace('\\', "/");
    let text = text.trim();
    UPLOADS.with(|u| {
        let uploads = u.borrow();
        uploads.get(text).cloned().or_else(|| {
            let name = Path::new(text).file_name()?.to_string_lossy().into_owned();
            uploads.get(&upload_path(&name)).cloned()
        })
    })
}

#[cfg(target_arch = "wasm32")]
fn not_brought(path: &Path) -> io::Error {
    if path.as_os_str().is_empty() {
        io::Error::new(io::ErrorKind::NotFound, "No file was chosen. Use Browse... to bring a file into the browser.")
    } else {
        io::Error::new(io::ErrorKind::NotFound, "That file has not been brought into the browser. Use Browse... to choose it.")
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    find_upload(path).ok_or_else(|| not_brought(path))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let bytes = read(path)?;
    String::from_utf8(bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "stream did not contain valid UTF-8"))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn len(path: impl AsRef<Path>) -> io::Result<u64> {
    read(path).map(|b| b.len() as u64)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn exists(path: impl AsRef<Path>) -> bool {
    find_upload(path.as_ref()).is_some()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn read_capped(path: &Path, cap: u64) -> io::Result<Vec<u8>> {
    let mut bytes = read(path)?;
    bytes.truncate((cap + 1) as usize);
    Ok(bytes)
}

/// In the browser a "new file" is a download: the bytes go to the browser's download folder under the path's file
/// name. The browser never replaces a file (it numbers the new one), so the create-only rule holds.
#[cfg(target_arch = "wasm32")]
pub(crate) fn write_new_io(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    download(path.as_ref(), bytes).map_err(io::Error::other)
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn write_io(path: impl AsRef<Path>, bytes: &[u8]) -> io::Result<()> {
    write_new_io(path, bytes)
}

#[cfg(target_arch = "wasm32")]
fn mime_for(name: &str) -> &'static str {
    match Path::new(name).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("pdf") => "application/pdf",
        Some("xml") => "application/xml",
        Some("xer" | "txt" | "csv" | "sdef" | "mpx") => "text/plain",
        Some("html" | "htm") => "text/html",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}

/// Starts a download of `bytes` named after the path's file name: a Blob, an object address, a temporary link with the
/// `download` attribute, then the address is let go.
#[cfg(target_arch = "wasm32")]
fn download(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    use web_sys::js_sys::{Array, Uint8Array};
    let name = path.to_string_lossy().replace('\\', "/");
    let name = name.rsplit('/').next().unwrap_or("").trim().to_owned();
    if name.is_empty() {
        return Err("Type a file name for the download first.".into());
    }
    // In the try-out a project leaves this browser with SAM Cloud or with the installed SAM: the pop-up offers both (tryout.rs).
    if crate::tryout::keeps_in() {
        return Err(crate::tryout::STAYS_LINE.to_owned());
    }
    let refused = |_| "The browser would not start the download.".to_owned();
    let document = web_sys::window().and_then(|w| w.document()).ok_or("The browser would not start the download.")?;
    let data = Uint8Array::from(bytes);
    let parts = Array::new();
    parts.push(&data.buffer());
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime_for(&name));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).map_err(refused)?;
    let address = web_sys::Url::create_object_url_with_blob(&blob).map_err(refused)?;
    let anchor = document.create_element("a").map_err(refused)?.dyn_into::<web_sys::HtmlAnchorElement>().map_err(|_| "The browser would not start the download.".to_owned())?;
    anchor.set_href(&address);
    anchor.set_download(&name);
    let _ = anchor.style().set_property("display", "none");
    if let Some(body) = document.body() {
        let _ = body.append_child(&anchor);
        anchor.click();
        let _ = body.remove_child(&anchor);
    } else {
        anchor.click();
    }
    let _ = web_sys::Url::revoke_object_url(&address);
    Ok(())
}

// ---------------------------------------------------------------- both

/// A new file written whole, with the sentences the crate's own writer gave (`sam_commands::write_new`, which the
/// desktop calls itself); in the browser a download.
pub(crate) fn write_new(path: impl AsRef<Path>, bytes: &[u8]) -> Result<(), String> {
    let path = path.as_ref();
    #[cfg(not(target_arch = "wasm32"))]
    {
        sam_commands::write_new(path, bytes)
    }
    #[cfg(target_arch = "wasm32")]
    {
        write_new_io(path, bytes).map_err(|e| e.to_string())
    }
}

/// `write_new` for a file that is not the person's schedule (a problem report): the try-out hands it over without its pop-up.
#[cfg(target_arch = "wasm32")]
pub(crate) fn write_aside(path: impl AsRef<Path>, bytes: &[u8]) -> Result<(), String> {
    crate::tryout::leaving(|| write_new(path, bytes))
}

/// A schedule file as SAM reads it: an XER (a ZIP of one is unpacked), at most the archive limit read.
pub(crate) fn read_xer(path: &Path) -> Result<Vec<u8>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        sam_commands::read_xer(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut bytes = read(path).map_err(|e| e.to_string())?;
        bytes.truncate(sam_exchange::xer_zip::MAX_ARCHIVE_BYTES as usize + 1);
        sam_exchange::xer_zip::unpack_if_zip(bytes)
    }
}

/// A standard-format XML file as SAM reads it (a ZIP of one is unpacked).
pub(crate) fn read_xml(path: &Path) -> Result<Vec<u8>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        sam_commands::xml_exchange::read_xml(path)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = read(path).map_err(|e| e.to_string())?;
        if bytes.len() > sam_exchange::xml_zip::MAX_ARCHIVE_BYTES {
            return Err(format!("{} is larger than {} MiB.", path.display(), sam_exchange::xml_zip::MAX_ARCHIVE_BYTES / 1024 / 1024));
        }
        sam_exchange::xml_zip::unpack_if_zip(bytes)
    }
}
