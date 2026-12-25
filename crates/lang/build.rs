//! The languages of this build: every file in `lang/`, each packed small. Its first line names the language in its own words
//! (`# name: Français`), so a new language is one new file and nothing else. The browser build holds only the names and fetches
//! the words of the one language a person uses.
use std::fmt::Write as _;
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=lang");
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let browser = env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "wasm32");
    let every_script = env::var_os("CARGO_FEATURE_EVERY_SCRIPT").is_some();
    let mut files: Vec<PathBuf> = fs::read_dir("lang").expect("the lang folder").flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "txt")).collect();
    // A browser gives SAM no font for these scripts, and SAM brings none yet: their letters would be empty boxes.
    if browser && !every_script { files.retain(|path| !["zh-CN", "zh-TW", "ja", "ko"].iter().any(|code| path.file_stem().is_some_and(|stem| stem == *code))); }
    files.sort();
    let mut languages: Vec<(String, String)> = files
.iter()
.map(|path| {
            let code = path.file_stem().expect("a file name").to_string_lossy().into_owned();
            let text = fs::read_to_string(path).expect("a language file is UTF-8").replace("\r\n", "\n");
            let name = text.lines().next().and_then(|line| line.strip_prefix("# name: ")).unwrap_or_else(|| panic!("{code}.txt begins with \"# name: \" and the language's own name")).trim().to_owned();
            assert!(code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !name.contains(['"', '\\']), "{code}: {name}");
            let packed = if browser { Vec::new() } else { miniz_oxide::deflate::compress_to_vec(text.as_bytes(), 9) };
            fs::write(out.join(format!("{code}.lang")), packed).expect("the packed language");
            (code, name)
        })
.collect();
    // In the order a person looks for a name: the Latin alphabet with its accents set aside, then the other scripts.
    languages.sort_by_key(|(_, name)| (!name.starts_with(|c: char| c < '\u{0250}'), plain(name)));
    let mut table = String::from("&[ENGLISH,\n");
    for (code, name) in &languages {
        writeln!(table, "Language {{ code: \"{code}\", name: \"{name}\", packed: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{code}.lang\")) }},").expect("a string");
    }
    fs::write(out.join("languages.rs"), table + "]").expect("the list of languages");
}

fn plain(name: &str) -> String {
    name.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'â' | 'ä' | 'å' => 'a', 'č' | 'ç' => 'c', 'é' | 'è' | 'ê' => 'e', 'í' | 'î' => 'i', 'ñ' => 'n', 'ó' | 'ô' | 'ö' => 'o', 'š' | 'ș' => 's', 'ü' | 'ú' => 'u', c => c }).collect()
}
