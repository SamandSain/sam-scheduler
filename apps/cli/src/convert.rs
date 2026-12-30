//! `sam-scheduler convert`: files of one scheduling program into those of another, as many as are named or lie in a folder, without a
//! workspace. Each project is read as File > Import reads it, calculated, and written as File > Export writes it. The files read are never
//! changed, and nothing that exists is written over.
use sam_commands::{Session, msp_exchange, schd, xer_export::Mode, xml_exchange};
use sam_exchange::{TextEncoding, msp_xml, project_import::ImportContext};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const HELP: &str = "\nConvert files (Microsoft Project to XER and back, a whole folder at once):\n  sam-scheduler convert FILE_OR_FOLDER [MORE ...] --to mpp|xml|xer [--folder NEW_OR_EXISTING_FOLDER] [--encoding utf8|windows1252] [--log NEW_LOG.json]\nReads .mpp, .mpx, .xml (Microsoft Project XML and project XML), .xer and .schd files, and of a folder every such file in it. Each project is calculated by SAM and written as mpp (Microsoft Project), xml (Microsoft Project XML) or xer, beside the file it came from or into --folder, under the same name. A file with several projects gives one file for each, with the project's ID in the name. Files that are in the wanted format already are left out of a folder. An existing file is never written over. An XER is read as UTF-8 when it is that, else as Windows 1252; --encoding says it for you. --log writes what each import and export said: what was left out, and which activities have other dates than in the file. Exit: 0 every file was converted; 2 invalid input, nothing was done; 4 at least one file could not be converted (the others are).";

const KINDS: [&str; 5] = ["mpp", "mpx", "xml", "xer", "schd"];

struct Options { files: Vec<PathBuf>, to: String, folder: Option<PathBuf>, encoding: Option<TextEncoding>, log: Option<PathBuf> }

fn kind(path: &Path) -> Option<String> { path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).filter(|e| KINDS.contains(&e.as_str())) }

fn parse(args: &[&str]) -> Result<Options, String> {
    let (mut named, mut to, mut folder, mut encoding, mut log) = (Vec::new(), None, None, None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = |what: &str| rest.next().map(|v| (*v).to_owned()).ok_or_else(|| format!("{what} needs a value after it.{HELP}"));
        match *arg {
            "--to" => to = Some(value("--to")?.trim_start_matches('.').to_ascii_lowercase()),
            "--folder" => folder = Some(PathBuf::from(value("--folder")?)),
            "--encoding" => encoding = Some(TextEncoding::parse(&value("--encoding")?)?),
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
            let mut inside: Vec<PathBuf> = std::fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?.filter_map(|entry| entry.ok().map(|entry| entry.path()))
.filter(|file| file.is_file() && kind(file).is_some_and(|kind| kind != to)).collect();
            if inside.is_empty() { return Err(format!("{}: there is no file in it that can be made into .{to}.", path.display())); }
            inside.sort();
            files.append(&mut inside);
        } else if !path.is_file() {
            return Err(format!("{}: the file was not found.", path.display()));
        } else if kind(&path).is_none() {
            return Err(format!("{}: convert reads .mpp, .mpx, .xml, .xer and .schd files.", path.display()));
        } else {
            files.push(path);
        }
    }
    Ok(Options { files, to, folder, encoding, log })
}

/// The projects of a file, each with what the import said about it.
fn read(path: &Path, encoding: Option<TextEncoding>) -> Result<Vec<(Session, Value)>, String> {
    let context = || ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true };
    let said = |report: &dyn erased::Report| report.value();
    let project = |format: msp_xml::Format| -> Result<Vec<(Session, Value)>, String> {
        let bytes = std::fs::read(path).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
        let (preview, session) = msp_exchange::import_check(format, bytes, context())?;
        Ok(vec![(session, said(&preview.report))])
    };
    match kind(path).as_deref() {
        Some("mpp") => project(msp_xml::Format::Mpp),
        Some("mpx") => project(msp_xml::Format::Mpx),
        Some("schd") => {
            Ok(vec![(schd::open_file(path)?.session(None)?, Value::Null)])
        }
        Some("xml") if is_microsoft(path)? => project(msp_xml::Format::Xml),
        Some("xml") => xml_exchange::import_packet_check(path, context())?.into_iter().map(|preview| Ok((Session::new(preview.document)?, said(&preview.report)))).collect(),
        _ => {
            let bytes = sam_commands::read_xer(path)?;
            let encoding = encoding.unwrap_or(if std::str::from_utf8(&bytes).is_ok() { TextEncoding::Utf8 } else { TextEncoding::Windows1252 });
            sam_commands::preview_workspace_xer(path, encoding, context())?.into_iter().map(|preview| Ok((Session::new(preview.document)?, said(&preview.report)))).collect()
        }
    }
}

mod erased {
    /// A report of any of the imports, as the log has it.
    pub trait Report { fn value(&self) -> serde_json::Value; }
    impl<T: serde::Serialize> Report for T { fn value(&self) -> serde_json::Value { serde_json::to_value(self).unwrap_or_default() } }
}

/// Microsoft Project's XML says so in its first lines.
fn is_microsoft(path: &Path) -> Result<bool, String> {
    use std::io::Read as _;
    let mut head = Vec::new();
    std::fs::File::open(path).and_then(|file| file.take(4096).read_to_end(&mut head)).map_err(|e| sam_domain::file_messages::cannot_open(path, &e))?;
    // UTF-16 has a nought between the letters.
    head.retain(|b| *b != 0);
    Ok(String::from_utf8_lossy(&head).contains("schemas.microsoft.com/project"))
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
            let preview = session.preview_xer_export(path, &today, "USD", None, Mode::Calculated)?;
            serde_json::to_value(session.commit_xer_export(path, &today, "USD", None, Mode::Calculated, &preview.approval_sha256)?)
        }
    };
    report.map_err(|e| e.to_string())
}

fn one(file: &Path, options: &Options) -> Result<Vec<Value>, String> {
    let projects = read(file, options.encoding)?;
    if projects.is_empty() { return Err("There is no project in it.".into()); }
    let several = projects.len() > 1;
    let folder = options.folder.clone().or_else(|| file.parent().map(Path::to_path_buf)).unwrap_or_default();
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("project").to_owned();
    projects.into_iter().map(|(mut session, imported)| {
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

fn counted(n: usize, one: &str, more: &str) -> String { format!("{n} {}", if n == 1 { one } else { more }) }

pub fn run(args: &[&str]) -> Result<u8, String> {
    let options = parse(args)?;
    if let Some(folder) = &options.folder { std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?; }
    let (made, failed, log) = sam_commands::on_command_stack(move || {
        let (mut made, mut failed) = (Vec::new(), Vec::new());
        for file in &options.files {
            match one(file, &options) {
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
            let finish = |path: PathBuf| { let (mut s, _) = read(&path, None).unwrap().remove(0); s.schedule().unwrap(); (s.document().input.activities.len(), s.document().input.relationships.len(), s.state().calculation.as_ref().unwrap().scheduled_finish().map(str::to_owned)) };
            assert_eq!(finish(source.join(name)), finish(xer.join(name)), "{name}");
        }
        // Nothing is written over, and one bad file does not stop the others.
        assert_eq!(run(&[&text(&mpp), "--to", "xer", "--folder", &text(&xer)]).unwrap(), 4);
        std::fs::write(source.join("broken.xer"), "not an XER").unwrap();
        assert_eq!(run(&[&text(&source), "--to", "xml", "--folder", &text(&root.join("xml"))]).unwrap(), 4);
        assert_eq!(std::fs::read_dir(root.join("xml")).unwrap().count(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_cannot_be_meant_is_refused_before_anything_is_done() {
        for args in [&["a.mpp"][..], &["--to", "xer"], &["nowhere.mpp", "--to", "xer"], &["nowhere.mpp", "--to", "docx"], &["x", "--to"], &["x", "--fast", "--to", "xer"]] { assert!(run(args).is_err(), "{args:?}"); }
    }
}
