//! The exe's Windows version information (Explorer > Properties > Details): File version and Product version are the
//! crate version, the same number `sam-scheduler` prints for `version`. The.res is written into OUT_DIR by the shared
//! packaging/windows/version_resource.rs and linked by link.exe (MSVC only, like the desktop's icon).
#[path = "../../packaging/windows/version_resource.rs"]
mod version_resource;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/version_resource.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if !(windows && msvc) {
        return;
    }
    let Some(out_dir) = std::env::var_os("OUT_DIR") else { return };
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    if let Ok(res) = version_resource::write(std::path::Path::new(&out_dir), &version, "SAM Scheduler command line", "sam-scheduler.exe") {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}
