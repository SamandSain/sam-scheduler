//! The program's icon and its Windows version information, as apps/desktop/build.rs does it.
#[path = "../../packaging/windows/version_resource.rs"]
mod version_resource;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/version_resource.rs");
    let target = |name: &str, wanted: &str| std::env::var(name).is_ok_and(|value| value == wanted);
    if !target("CARGO_CFG_TARGET_OS", "windows") || !target("CARGO_CFG_TARGET_ENV", "msvc") { return; }
    if let Some(out_dir) = std::env::var_os("OUT_DIR")
        && let Ok(res) = version_resource::write(std::path::Path::new(&out_dir), &std::env::var("CARGO_PKG_VERSION").unwrap_or_default(), "SAM Cloud", "sam-cloud.exe")
    {
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
    let res = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/windows/sam-scheduler.res");
    println!("cargo:rerun-if-changed={}", res.display());
    if res.exists() { println!("cargo:rustc-link-arg-bins={}", res.display()); }
}
