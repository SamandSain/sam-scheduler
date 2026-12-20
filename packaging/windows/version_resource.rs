//! Shared by the build scripts of the three Windows programs (apps/cli, apps/desktop, apps/server): writes a Windows
//! resource file (.res) holding the program's version information (File version, Product version, description), taken
//! from the crate version, so Explorer's Properties > Details and installers show the same number the program prints
//! for `version`. link.exe takes.res files directly (the icon in packaging/windows/sam-scheduler.res is linked the same
//! way), so no resource-compiler crate is needed. Each build script includes this file with a #[path] module.
use std::path::{Path, PathBuf};

const LANGUAGE: u16 = 0x0409;
const CODE_PAGE: u16 = 0x04B0;

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn pad4(bytes: &mut Vec<u8>) {
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
}

/// One version-info block: length, value length, type, key, value, then the children (each on a four-byte boundary).
fn block(key: &str, value_length: u16, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend(value_length.to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(utf16(key));
    out.extend([0, 0]);
    pad4(&mut out);
    out.extend(value);
    for child in children {
        pad4(&mut out);
        out.extend(child);
    }
    let length = u16::try_from(out.len()).unwrap_or(u16::MAX).to_le_bytes();
    out[0] = length[0];
    out[1] = length[1];
    out
}

fn text_entry(key: &str, value: &str) -> Vec<u8> {
    let mut bytes = utf16(value);
    bytes.extend([0, 0]);
    let words = u16::try_from(bytes.len() / 2).unwrap_or(u16::MAX);
    block(key, words, true, &bytes, &[])
}

/// The four numbers of a crate version such as 0.4.3 (a pre-release or build suffix is ignored; a missing part is 0).
fn numbers(version: &str) -> [u16; 4] {
    let mut out = [0u16; 4];
    for (slot, part) in out.iter_mut().zip(version.split(['-', '+']).next().unwrap_or("").split('.')) {
        *slot = part.parse().unwrap_or(0);
    }
    out
}

fn version_info(version: &str, description: &str, original_filename: &str) -> Vec<u8> {
    let n = numbers(version);
    let ms = (u32::from(n[0]) << 16) | u32::from(n[1]);
    let ls = (u32::from(n[2]) << 16) | u32::from(n[3]);
    let mut fixed = vec![];
    for word in [0xFEEF_04BD_u32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(word.to_le_bytes());
    }
    let full = format!("{}.{}.{}.{}", n[0], n[1], n[2], n[3]);
    let strings = [
        text_entry("CompanyName", "Sam&Sain"),
        text_entry("FileDescription", description),
        text_entry("FileVersion", &full),
        text_entry("InternalName", original_filename.trim_end_matches(".exe")),
        text_entry("LegalCopyright", "GPL-3.0-only"),
        text_entry("OriginalFilename", original_filename),
        text_entry("ProductName", "SAM Scheduler"),
        text_entry("ProductVersion", version),
    ];
    let table = block(&format!("{LANGUAGE:04X}{CODE_PAGE:04X}"), 0, true, &[], &strings);
    let string_info = block("StringFileInfo", 0, true, &[], &[table]);
    let mut translation = LANGUAGE.to_le_bytes().to_vec();
    translation.extend(CODE_PAGE.to_le_bytes());
    let var = block("Translation", 4, false, &translation, &[]);
    let var_info = block("VarFileInfo", 0, true, &[], &[var]);
    // The root block: its value is the 52-byte fixed file info.
    block("VS_VERSION_INFO", 52, false, &fixed, &[string_info, var_info])
}

fn resource_header(data_size: usize, kind: u16, name: u16) -> Vec<u8> {
    let mut out = vec![];
    out.extend(u32::try_from(data_size).unwrap_or(0).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for word in [0xFFFF_u16, kind, 0xFFFF, name] {
        out.extend(word.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    out.extend(0x0030u16.to_le_bytes());
    out.extend(LANGUAGE.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out
}

/// Writes `version.res` into `out_dir` (RT_VERSION, resource 1) and returns its path.
pub fn write(out_dir: &Path, version: &str, description: &str, original_filename: &str) -> std::io::Result<PathBuf> {
    let data = version_info(version, description, original_filename);
    // A.res file starts with an empty resource entry (no data, type 0, name 0).
    let mut file = vec![0u8; 32];
    file[4] = 32;
    for at in [8, 12] {
        file[at] = 0xFF;
        file[at + 1] = 0xFF;
    }
    file.extend(resource_header(data.len(), 16, 1));
    file.extend(&data);
    pad4(&mut file);
    let path = out_dir.join("version.res");
    std::fs::write(&path, file)?;
    Ok(path)
}
