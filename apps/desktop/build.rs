//! The exe's own icon (Explorer, Start, a pinned taskbar button): the MSVC linker embeds the prebuilt resource
//! packaging/windows/sam-scheduler.res (written by tools/icons/gen_app_icon.py from the approved mark). link.exe takes
//!.res files directly, so no resource-compiler crate is needed. Other targets keep only the window icon (renderer.rs).
#[path = "../../packaging/windows/version_resource.rs"]
mod version_resource;

fn main() {
    // The exe's Windows version information (File version and Product version = the crate version), linked like the icon.
    println!("cargo:rerun-if-changed=../../packaging/windows/version_resource.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc")
        && let Some(out_dir) = std::env::var_os("OUT_DIR")
        && let Ok(res) = version_resource::write(
            std::path::Path::new(&out_dir),
            &std::env::var("CARGO_PKG_VERSION").unwrap_or_default(),
            "SAM Scheduler",
            "sam-desktop.exe",
)
    {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
    let res = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/sam-scheduler.res");
    println!("cargo:rerun-if-changed={}", res.display());
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc");
    if windows && msvc && res.exists() {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
    // A debug build keeps every local of a giant function (the dialog and window dispatch) in its own stack slot, so Open Project
    // in a debug build overflowed Windows' default 1 MB main-thread stack (release shares the slots and is fine; r13-uiwalk2).
    // The debug exe reserves 8 MB for its main thread instead; the release exe is unchanged.
    if windows && msvc && std::env::var("PROFILE").is_ok_and(|p| p == "debug") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
