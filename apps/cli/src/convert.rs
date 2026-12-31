//! `sam-scheduler convert`: files of one scheduling program into those of another, as many as are named or lie in a folder, without a
//! workspace. Each project is read as File > Import reads it, calculated, and written as File > Export writes it. The files read are never
//! changed, and nothing that exists is written over.
use sam_commands::{Session, bring, xer_export::Mode};
use sam_exchange::msp_xml;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const HELP: &str = "\nConvert files (Microsoft Project to XER and back, a whole folder at once):\n  sam-scheduler convert FILE_OR_FOLDER [MORE ...] --to mpp|xml|xer [--folder NEW_OR_EXISTING_FOLDER] [--encoding NAME] [--log NEW_LOG.json]\nReads .mpp, .mpx, .xml (Microsoft Project XML and project XML), .xer and .schd files, and of a folder every such file in it and in the folders inside it. Each project is calculated by SAM and written as mpp (Microsoft Project), xml (Microsoft Project XML) or xer, beside the file it came from or into --folder, under the same name and in the same folders. A file with several projects gives one file for each, with the project's ID in the name. Files that are in the wanted format already are left out of a folder. An existing file is never written over. An XER is read as UTF-8 when it is that; otherwise SAM recognizes its letters by the names in it. --encoding names them when SAM is wrong: western, windows1250 (Central European), 1251 (Cyrillic), 1253 (Greek), 1254 (Turkish), 1255 (Hebrew), 1256 (Arabic, Persian), 1257 (Baltic), windows874 (Thai), gb18030, big5, shift_jis or euc_kr. --log writes what each import and export said: what was left out, and which activities have other dates than in the file. Exit: 0 every file was converted; 2 invalid input, nothing was done; 4 at least one file could not be converted (the others are).";

/// A file to read, and where it lies inside the folder that was named (nothing for a file named itself).
struct Source { file: PathBuf, inside: PathBuf }

struct Options { files: Vec<Source>, to: String, folder: Option<PathBuf>, encoding: Option<String>, log: Option<PathBuf> }

fn kind(path: &Path) -> Option<&'static str> { bring::kind(&path.to_string_lossy()) }

/// The files of `folder` that can be made into `to`, those of its folders too, in the order of their names. A folder that is only a link to
/// another place is left alone, so that nothing is read twice or without end.
fn files_in(folder: &Path, inside: &Path, to: &str, found: &mut Vec<Source>) -> Result<(), String> {
    let said = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut entries = std::fs::read_dir(folder).map_err(said)?.collect::<Result<Vec<_>, _>>().map_err(said)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let (path, is) = (entry.path(), entry.file_type().map_err(said)?);
        if is.is_dir() {
            files_in(&path, &inside.join(entry.file_name()), to, found)?;
        } else if path.is_file() && kind(&path).is_some_and(|kind| kind != to) {
            found.push(Source { file: path, inside: inside.to_path_buf() });
        }
    }
    Ok(())
}

fn parse(args: &[&str]) -> Result<Options, String> {
    let (mut named, mut to, mut folder, mut encoding, mut log) = (Vec::new(), None, None, None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = |what: &str| rest.next().map(|v| (*v).to_owned()).ok_or_else(|| format!("{what} needs a value after it.{HELP}"));
        match *arg {
            "--to" => to = Some(value("--to")?.trim_start_matches('.').to_ascii_lowercase()),
            "--folder" => folder = Some(PathBuf::from(value("--folder")?)),
            "--encoding" => { let name = value("--encoding")?; sam_exchange::code_page::known(&name)?; encoding = Some(name) }
            "--log" => log = Some(PathBuf::from(value("--log")?)),
            option if option.starts_with("--") => return Err(format!("{option} is not an option of convert.{HELP}")),
            file => named.push(PathBuf::from(file)),
        }
    }
    let to = to.filter(|to| ["mpp", "xml", "xer"].contains(&to.as_str())).ok_or_else(|| format!("Say what to make with --to mpp, --to xml or --to xer.{HELP}"))?;
    if named.is_empty() { return Err(format!("Name the files, or a folder with files in it.{HELP}")); }
    if let Some(log) = &log && log.exists() { return Err(format!("{}: the log already exists; choose a new name.", log.display())); }
    let mut files = Vec::new();
    for path in named {
        if path.is_dir() {
            let before = files.len();
            files_in(&path, Path::new(""), &to, &mut files)?;
            if files.len() == before { return Err(format!("{}: there is no file in it that can be made into .{to}.", path.display())); }
        } else if !path.is_file() {
            return Err(format!("{}: the file was not found.", path.display()));
        } else if kind(&path).is_none() {
            return Err(format!("{}: convert reads .mpp, .mpx, .xml, .xer and .schd files.", path.display()));
        } else {
            files.push(Source { file: path, inside: PathBuf::new() });
        }
    }
    Ok(Options { files, to, folder, encoding, log })
}

/// The projects of a file, each with what the import said about it.
fn read(path: &Path, encoding: Option<&str>) -> Result<Vec<bring::Found>, String> {
    let bytes = std::fs::read(path).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    let (bytes, encoding) = bring::told(bytes, encoding)?;
    bring::read(&path.to_string_lossy(), bytes, encoding, false)
}

/// A project ID as a part of a file's name.
fn file_safe(id: &str) -> String { id.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect() }

fn write(session: &Session, to: &str, path: &Path) -> Result<Value, String> {
    if path.exists() { return Err(format!("{} exists already, and SAM writes over nothing.", path.display())); }
    let report = match to {
        "mpp" => serde_json::to_value(session.export_mpp(path)?),
        "xml" => serde_json::to_value(session.export_msp_version(path, msp_xml::MspVersion::Xml2010)?),
        _ => {
            let today = sam_commands::xer_export::today();
            // An XER holds one currency: the one the project's own prices are in.
            let currency = session.project_currency();
            let preview = session.preview_xer_export(path, &today, &currency, None, Mode::Calculated)?;
            serde_json::to_value(session.commit_xer_export(path, &today, &currency, None, Mode::Calculated, &preview.approval_sha256)?)
        }
    };
    report.map_err(|e| e.to_string())
}

fn one(source: &Source, options: &Options) -> Result<Vec<Value>, String> {
    let file = source.file.as_path();
    let projects = read(file, options.encoding.as_deref())?;
    if projects.is_empty() { return Err("There is no project in it.".into()); }
    let several = projects.len() > 1;
    // In a new folder everything lies as it lay in the old one, so two files of one name don't meet.
    let folder = options.folder.as_ref().map(|new| new.join(&source.inside)).or_else(|| file.parent().map(Path::to_path_buf)).unwrap_or_default();
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("project").to_owned();
    projects.into_iter().map(|found| {
        let (mut session, imported) = (found.session, found.said);
        let id = session.document().input.project.id.clone();
        session.schedule().map_err(|e| format!("{id}: {e}"))?;
        let name = if several { format!("{stem} {}.{}", file_safe(&id), options.to) } else { format!("{stem}.{}", options.to) };
        let out = folder.join(name);
        let exported = write(&session, &options.to, &out)?;
        let doc = session.document();
        let finish = session.state().calculation.as_ref().and_then(|c| c.scheduled_finish()).unwrap_or_default().get(..10).unwrap_or_default().to_owned();
        println!("{} -> {}: {}, {}, finish {finish}", file.display(), out.display(), counted(doc.input.activities.len(), "activity", "activities"), counted(doc.input.relationships.len(), "relationship", "relationships"));
        Ok(json!({"file": file.display().to_string(), "project": id, "made": out.display().to_string(), "activities": doc.input.activities.len(), "relationships": doc.input.relationships.len(), "finish": finish, "import": imported, "export": exported}))
    }).collect()
}

pub(super) fn counted(n: usize, one: &str, more: &str) -> String { format!("{n} {}", if n == 1 { one } else { more }) }

pub fn run(args: &[&str]) -> Result<u8, String> {
    let options = parse(args)?;
    if let Some(folder) = &options.folder { std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?; }
    let (made, failed, log) = sam_commands::on_command_stack(move || {
        let (mut made, mut failed) = (Vec::new(), Vec::new());
        for source in &options.files {
            let file = &source.file;
            match one(source, &options) {
                Ok(mut done) => made.append(&mut done),
                Err(error) => { eprintln!("{}: not converted. {error}", file.display()); failed.push(json!({"file": file.display().to_string(), "error": error})); }
            }
        }
        Ok((made, failed, options.log))
    })?;
    if let Some(log) = log {
        let text = serde_json::to_vec_pretty(&json!({"schema": "sam_convert_log_v1", "converted": made, "failed": failed})).map_err(|e| e.to_string())?;
        super::write_new(&log, &text)?;
        println!("What was left out and which dates differ: {}", log.display());
    }
    println!("{} made, {} not converted.", counted(made.len(), "file", "files"), counted(failed.len(), "file", "files"));
    Ok(if failed.is_empty() { 0 } else { 4 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_goes_from_one_program_to_the_other_and_back() {
        let root = std::env::temp_dir().join(format!("sam-convert-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("in")).unwrap();
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/tests/fixtures");
        for name in ["maple-grove-1-march.xer", "maple-grove-29-march.xer"] { std::fs::copy(fixtures.join(name), root.join("in").join(name)).unwrap(); }
        std::fs::write(root.join("in").join("notes.txt"), "not a schedule").unwrap();
        let (source, mpp, xer) = (root.join("in"), root.join("mpp"), root.join("xer"));
        let text = |path: &Path| path.to_str().unwrap().to_owned();
        assert_eq!(run(&[&text(&source), "--to", "mpp", "--folder", &text(&mpp), "--log", &text(&root.join("log.json"))]).unwrap(), 0);
        assert_eq!(std::fs::read_dir(&mpp).unwrap().count(), 2);
        let log: Value = serde_json::from_slice(&std::fs::read(root.join("log.json")).unwrap()).unwrap();
        assert_eq!((log["converted"].as_array().unwrap().len(), log["failed"].as_array().unwrap().len()), (2, 0));
        // Back again: the same work, links and finish.
        assert_eq!(run(&[&text(&mpp), "--to", "xer", "--folder", &text(&xer)]).unwrap(), 0);
        for name in ["maple-grove-1-march.xer", "maple-grove-29-march.xer"] {
            let finish = |path: PathBuf| { let mut s = read(&path, None).unwrap().remove(0).session; s.schedule().unwrap(); (s.document().input.activities.len(), s.document().input.relationships.len(), s.state().calculation.as_ref().unwrap().scheduled_finish().map(str::to_owned)) };
            assert_eq!(finish(source.join(name)), finish(xer.join(name)), "{name}");
        }
        // Nothing is written over, and one bad file does not stop the others.
        assert_eq!(run(&[&text(&mpp), "--to", "xer", "--folder", &text(&xer)]).unwrap(), 4);
        std::fs::write(source.join("broken.xer"), "not an XER").unwrap();
        assert_eq!(run(&[&text(&source), "--to", "xml", "--folder", &text(&root.join("xml"))]).unwrap(), 4);
        assert_eq!(std::fs::read_dir(root.join("xml")).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// An office keeps its files in a folder a year, and its prices in its own currency.
    #[test]
    fn folders_inside_come_too_and_prices_keep_their_currency() {
        let root = std::env::temp_dir().join(format!("sam-convert-deep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let text = |path: &Path| path.to_str().unwrap().to_owned();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/tests/fixtures/maple-grove-1-march.xer");
        for year in ["2025", "2026"] {
            std::fs::create_dir_all(root.join("in").join(year)).unwrap();
            std::fs::copy(&fixture, root.join("in").join(year).join("job.xer")).unwrap();
        }
        assert_eq!(run(&[&text(&root.join("in")), "--to", "mpp", "--folder", &text(&root.join("mpp"))]).unwrap(), 0);
        for year in ["2025", "2026"] { assert!(root.join("mpp").join(year).join("job.mpp").is_file(), "{year}"); }
        // Beside the old files, when no folder is named.
        assert_eq!(run(&[&text(&root.join("mpp")), "--to", "xml"]).unwrap(), 0);
        let xml = root.join("mpp").join("2026").join("job.xml");
        // The same project with a price in euros.
        let priced = std::fs::read_to_string(&xml).unwrap();
        let euro = priced.replace("<CurrencyCode>USD</CurrencyCode>", "<CurrencyCode>EUR</CurrencyCode>");
        assert_ne!(priced, euro, "the file says its currency");
        std::fs::create_dir_all(root.join("euro")).unwrap();
        std::fs::write(root.join("euro").join("job.xml"), euro).unwrap();
        assert_eq!(run(&[&text(&root.join("euro")), "--to", "xer"]).unwrap(), 0);
        assert!(String::from_utf8_lossy(&std::fs::read(root.join("euro").join("job.xer")).unwrap()).contains("EUR"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_cannot_be_meant_is_refused_before_anything_is_done() {
        for args in [&["a.mpp"][..], &["--to", "xer"], &["nowhere.mpp", "--to", "xer"], &["nowhere.mpp", "--to", "docx"], &["x", "--to"], &["x", "--fast", "--to", "xer"]] { assert!(run(args).is_err(), "{args:?}"); }
    }
}
