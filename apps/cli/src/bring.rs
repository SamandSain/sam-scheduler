//! `lan bring`: every project of a folder onto a server. First it only reads and shows each project with the finish it had in its old
//! program beside the finish SAM calculates; with --go the projects are put there, one after the other. One that cannot be put there is
//! named with its reason, and the others go on. The files are never changed.
use super::convert::counted;
use sam_commands::bring::{self, Line, Parcel};
use sam_lan_client::Client;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const HELP: &str = "\n\nSee what SAM makes of your files (nothing is written or sent):\n  sam-scheduler bring FILE_OR_FOLDER [MORE ...] [--same newest|versions|copies] [--encoding NAME] [--log NEW_LOG.json]\nReads every schedule in a folder and the folders inside it, whatever the files are called, archives (.zip) too, and shows each project's finish in its old program beside SAM's. --encoding names the letters of the XER files when SAM reads their names wrongly (convert --help lists them). lan bring puts them on a server.";

const WORKED_ON: &str = "The file is newer, and the project has been worked on in SAM since. SAM's was left as it is. --again copy brings the file's beside it, --again replace puts it in its place.";

const USE: &str = "Use lan bring SERVER_ORIGIN FILE_OR_FOLDER [MORE ...] [--go] [--same newest|versions|copies] [--again newer|skip|replace|copy] [--encoding NAME] [--log NEW_LOG.json]. lan --help says what each does. Nothing was sent.";

#[derive(Clone, Copy, PartialEq)]
enum Same { Newest, Versions, Copies }
#[derive(Clone, Copy, PartialEq)]
enum Again { Newer, Skip, Replace, Copy }

/// A project the server has: its version, the file it came from, and whether nobody has worked on it there since.
#[derive(Clone, Default)]
struct There { revision: i64, file: Option<String>, untouched: bool }
type Held = BTreeMap<String, There>;

struct Options { files: Vec<PathBuf>, go: bool, same: Same, again: Again, encoding: Option<String>, log: Option<PathBuf> }

/// What became of a project.
#[derive(Default, Serialize)]
struct Row {
    /// The file, and its name inside an archive.
    file: String,
    #[serde(skip)]
    on_disk: PathBuf,
    #[serde(flatten)]
    line: Line,
    bytes: usize,
    /// The SHA-256 of the file.
    sum: String,
    read_seconds: f64,
    /// The project on the server; nothing while it is not there.
    on_server: Option<String>,
    revision: Option<i64>,
    save_seconds: Option<f64>,
    /// Why it was left out, or why the server refused it.
    left_out: Option<String>,
}

fn parse(args: &[&str]) -> Result<Options, String> {
    let (mut named, mut options) = (vec![], Options { files: vec![], go: false, same: Same::Newest, again: Again::Newer, encoding: None, log: None });
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let mut value = || rest.next().copied().ok_or_else(|| format!("{arg} needs a value after it. {USE}"));
        match *arg {
            "--go" => options.go = true,
            "--same" => options.same = match value()? { "newest" => Same::Newest, "versions" => Same::Versions, "copies" => Same::Copies, other => return Err(format!("--same is newest, versions or copies, not {other}. {USE}")) },
            "--again" => options.again = match value()? { "newer" => Again::Newer, "skip" => Again::Skip, "replace" => Again::Replace, "copy" => Again::Copy, other => return Err(format!("--again is newer, skip, replace or copy, not {other}. {USE}")) },
            "--encoding" => { let name = value()?; sam_exchange::code_page::known(name)?; options.encoding = Some(name.to_owned()) }
            "--log" => options.log = Some(PathBuf::from(value()?)),
            option if option.starts_with("--") => return Err(format!("{option} is not an option of lan bring. {USE}")),
            path => named.push(PathBuf::from(path)),
        }
    }
    if named.is_empty() { return Err(USE.into()); }
    if let Some(log) = options.log.as_ref().filter(|log| log.exists()) { return Err(format!("{}: the log already exists; choose a new name. Nothing was sent.", log.display())); }
    for path in named {
        if path.is_dir() { files_in(&path, &mut options.files)?; }
        else if !path.is_file() { return Err(format!("{}: the file was not found. Nothing was sent.", path.display())); }
        else { options.files.push(path); }
    }
    if options.files.is_empty() { return Err("There is no file SAM reads in it (.mpp, .mpx, .xml, .xer, .schd, or a .zip with such files). Nothing was sent.".into()); }
    Ok(options)
}

/// Every file of a folder and its folders that is a schedule, or an archive, by what stands in it and not by its name; in the order of the
/// names. A folder that is only a link to another place is left alone, so that nothing is read twice or without end.
fn files_in(folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    use std::io::Read as _;
    let said = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut entries = std::fs::read_dir(folder).map_err(said)?.collect::<Result<Vec<_>, _>>().map_err(said)?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for entry in entries {
        let (path, is) = (entry.path(), entry.file_type().map_err(said)?);
        if is.is_dir() { files_in(&path, found)?; continue; }
        if !is.is_file() { continue; }
        let mut head = vec![];
        // A file that cannot be opened, but has the ending of a schedule, is named later with its reason.
        let known = std::fs::File::open(&path).and_then(|f| f.take(4096).read_to_end(&mut head)).is_ok_and(|_| bring::kind_inside(&head).is_some());
        if known || bring::kind(&path.to_string_lossy()).is_some() { found.push(path); }
    }
    Ok(())
}

fn load(file: &Path) -> Result<Vec<u8>, String> { std::fs::read(file).map_err(|e| sam_domain::file_messages::cannot_open(file, &e)) }

/// Every project of the files, read and calculated, by several workers at once; in the order of the files.
fn look(options: &Options) -> Vec<Row> {
    let workers = std::thread::available_parallelism().map_or(1, usize::from).div_ceil(2).min(8).min(options.files.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut found: Vec<(usize, Vec<Row>)> = std::thread::scope(|scope| {
        let hands: Vec<_> = (0..workers).map(|_| std::thread::Builder::new().stack_size(64 << 20).spawn_scoped(scope, || {
            let mut mine = vec![];
            while let Some(file) = { let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed); options.files.get(at).map(|file| (at, file)) } { mine.push((file.0, look_at(options, file.1))); }
            mine
        })).filter_map(Result::ok).collect();
        hands.into_iter().flat_map(|hand| hand.join().unwrap_or_default()).collect()
    });
    // A file whose worker broke off is not passed over in silence.
    for (at, file) in options.files.iter().enumerate() {
        if !found.iter().any(|f| f.0 == at) { found.push((at, vec![Row { file: file.display().to_string(), on_disk: file.clone(), left_out: Some("SAM could not read this file to its end.".into()), ..Row::default() }])); }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().flat_map(|f| f.1).collect()
}

/// One file: its projects, or a row with the reason why it cannot be read.
fn look_at(options: &Options, on_disk: &PathBuf) -> Vec<Row> {
    let mut rows = vec![];
    let outside = on_disk.display().to_string();
    let files = match load(on_disk).and_then(|bytes| if bytes.is_empty() { Err("The file is empty.".into()) } else { bring::unpack(&outside, bytes) }) {
        // What has the ending of a schedule and is none says so when it is read.
        Ok(files) if files.is_empty() && bring::kind(&outside).is_some() => vec![(outside, b"?".to_vec())],
        Ok(files) => files,
        Err(why) => { rows.push(Row { file: outside, on_disk: on_disk.clone(), left_out: Some(why), ..Row::default() }); return rows }
    };
    for (file, content) in files {
        let started = Instant::now();
        let (bytes, sum) = (content.len(), sam_domain::sha256(&content));
        match bring::told(content, options.encoding.as_deref()).and_then(|(content, encoding)| bring::read(&file, content, encoding, true)) {
            Err(why) => rows.push(Row { file, on_disk: on_disk.clone(), left_out: Some(why), ..Row::default() }),
            Ok(found) => {
                let several = found.len().max(1) as f64;
                let mut lines: Vec<Row> = found.iter().map(|f| Row { file: file.clone(), on_disk: on_disk.clone(), line: f.line(), bytes, sum: sum.clone(), ..Row::default() }).collect();
                let seconds = (started.elapsed().as_secs_f64() / several * 100.).round() / 100.;
                lines.iter_mut().for_each(|row| row.read_seconds = seconds);
                rows.append(&mut lines);
            }
        }
    }
    rows
}

/// Of several files with the same project the older ones are left out, or all are put in order, the oldest first.
fn settle(rows: &mut [Row], same: Same) {
    // Of two with one data date the file saved last counts.
    let saved = |row: &Row| std::fs::metadata(&row.on_disk).and_then(|m| m.modified()).ok();
    rows.sort_by(|a, b| (&a.line.project, &a.line.data_date).cmp(&(&b.line.project, &b.line.data_date)).then_with(|| saved(a).cmp(&saved(b))));
    if same != Same::Newest { return; }
    for at in 1..rows.len() {
        let (before, after) = rows.split_at_mut(at);
        let (older, newer) = (&mut before[at - 1], &after[0]);
        if !older.line.project.is_empty() && older.line.project == newer.line.project && older.left_out.is_none() && newer.left_out.is_none() {
            let day = |row: &Row| row.line.data_date.get(..10).unwrap_or_default().to_owned();
            older.left_out = Some(if day(older) == day(newer) { format!("The same project is in {}, with the same data date.", newer.file) } else { format!("An older state of {} (data date {}); {} is newer.", older.line.project, day(older), newer.file) });
        }
    }
}

fn say(row: &Row) {
    let line = &row.line;
    if line.project.is_empty() { println!("{}: {}", row.file, row.left_out.as_deref().unwrap_or_default()); return; }
    let day = |d: &Option<String>| d.clone().unwrap_or_else(|| "no date".into());
    let dates = if let Some(why) = &line.blocked { format!("SAM cannot calculate it: {why}") }
        else if line.finish_there.is_none() { format!("finish {} in SAM, no dates in the file", day(&line.finish_here)) }
        else if line.same() { format!("finish {}, every date the same", day(&line.finish_here)) }
        else {
            let first = line.first.as_ref().map(|f| format!(", the first one {} {}", f.activity, f.name)).unwrap_or_default();
            format!("finish {} there, {} in SAM; {} of {} activities have other dates{first}", day(&line.finish_there), day(&line.finish_here), line.others, line.compared)
        };
    let where_to = match (&row.on_server, &row.left_out) { (Some(id), _) => format!(" -> on the server as {id}"), (None, Some(why)) => format!(" -> left out: {why}"), _ => String::new() };
    println!("{} ({}): {}, {dates}{where_to}", line.project, row.file, counted(line.activities, "activity", "activities"));
}

/// Puts one file's projects on the server and writes into their rows what became of them.
fn send(client: &Client, options: &Options, held: &mut Held, rows: &mut [Row], picked: &[usize]) -> Result<(), String> {
    let (name, on_disk) = (rows[picked[0]].file.clone(), rows[picked[0]].on_disk.clone());
    let bytes = bring::unpack(&on_disk.display().to_string(), load(&on_disk)?)?.into_iter().find(|(file, _)| *file == name).map(|(_, bytes)| bytes).ok_or("The file has changed since it was read.")?;
    let (bytes, encoding) = bring::told(bytes, options.encoding.as_deref())?;
    let found = bring::read(&name, bytes.clone(), encoding, true)?;
    let sum = rows[picked[0]].sum.clone();
    let id_of = |at: usize| found[at].session.document().input.project.id.clone();
    let wanted: Vec<String> = picked.iter().map(|p| rows[*p].line.project.clone()).collect();
    for parcel in bring::parcels(&bytes, encoding, &found)? {
        let started = Instant::now();
        let mut note = |ids: &[usize], result: Result<Vec<(String, i64)>, String>, held: &mut Held| {
            let seconds = (started.elapsed().as_secs_f64() * 100.).round() / 100.;
            for (n, at) in ids.iter().enumerate() {
                let Some(row) = wanted.iter().position(|id| *id == id_of(*at)).map(|n| &mut rows[picked[n]]) else { continue };
                match &result {
                    Ok(there) => { let (id, revision) = &there[n]; held.insert(id.clone(), There { revision: *revision, file: Some(row.sum.clone()), untouched: true }); row.on_server = Some(id.clone()); row.revision = Some(*revision); row.save_seconds = Some(seconds); }
                    Err(why) => row.left_out = Some(why.clone()),
                }
            }
        };
        match parcel {
            Parcel::Project(at, project) => {
                let id = id_of(at);
                if !wanted.contains(&id) { continue; }
                let plain = |e: sam_lan_client::RequestError| e.plain().to_owned();
                let result = match held.get(&id) {
                    None => client.bring_in(project, None, Some(&sum)).map_err(plain),
                    // Versions of one project out of several files: each newer one takes the place of the one before.
                    Some(there) if there.untouched && (options.same == Same::Versions || options.again == Again::Newer) || options.again == Again::Replace => client.replace_with_file(project, there.revision, Some(&sum)).map_err(plain),
                    Some(_) if options.same == Same::Copies || options.again == Again::Copy => {
                        let taken = held.keys().map(|id| id.to_lowercase()).collect();
                        sam_commands::xer_import_actions::free_copy_id(&taken, &id).and_then(|copy| client.bring_in(project, Some(&copy), Some(&sum)).map_err(plain))
                    }
                    Some(_) => Err(WORKED_ON.into()),
                };
                note(&[at], result.map(|there| vec![(there.project_id, there.revision)]), held);
            }
            Parcel::File(all, mut request) => {
                let there: Held = all.iter().map(|at| id_of(*at)).filter_map(|id| held.get(&id).map(|there| (id, there.clone()))).collect();
                request.expected_revisions = there.iter().map(|(id, there)| (id.clone(), there.revision)).collect();
                let result = if let Some((id, _)) = there.iter().find(|(_, there)| options.again != Again::Replace && !there.untouched) {
                    Err(format!("Its projects are tied to each other and go together, and {id} has been worked on in SAM since. SAM's was left as it is."))
                } else {
                    client.preview_compat_import(&request).and_then(|preview| client.commit_compat_import(*request, &preview.preview_sha256)).map_err(|e| e.plain().to_owned()).map(|_| all.iter().map(|at| { let id = id_of(*at); let revision = there.get(&id).map_or(1, |there| there.revision + 1); (id, revision) }).collect())
                };
                note(&all, result, held);
            }
        }
    }
    Ok(())
}

pub(super) fn run(args: &[&str]) -> Option<Result<u8, String>> {
    match args {
        ["bring", origin, rest @ ..] if !origin.starts_with("--") => Some(bring(Some(origin), rest)),
        ["bring", ..] => Some(Err(USE.into())),
        _ => None,
    }
}

/// `sam-scheduler bring FILE_OR_FOLDER`: the same look without a server, for somebody who wants to know first what SAM makes of their files.
pub(super) fn look_only(args: &[&str]) -> Result<u8, String> {
    if args.contains(&"--go") { return Err("To put the projects on a server, use lan bring SERVER_ORIGIN FILE_OR_FOLDER --go. Nothing was sent.".into()); }
    bring(None, args)
}

fn bring(origin: Option<&str>, args: &[&str]) -> Result<u8, String> {
    let options = parse(args)?;
    let client = origin.map(Client::from_env).transpose()?;
    let mut held: Held = match &client { Some(client) => client.project_catalog().map_err(|e| e.plain().to_owned())?.projects.into_iter().map(|p| (p.id, There { revision: p.revision, file: p.file, untouched: p.untouched })).collect(), None => Held::new() };
    let before = held.clone();
    let (options, mut rows) = sam_commands::on_command_stack(move || { let mut rows = look(&options); settle(&mut rows, options.same); Ok((options, rows)) })?;
    for row in rows.iter_mut().filter(|r| r.left_out.is_none()) {
        let Some(there) = before.get(&row.line.project) else { continue };
        row.left_out = match options.again {
            _ if there.file.as_ref() == Some(&row.sum) => Some("It is there already, and the file has not changed.".into()),
            Again::Skip => Some("The server has a project with this ID already.".into()),
            Again::Newer if there.file.is_none() => Some("The server has another project with this ID. --again replace or --again copy brings it anyway.".into()),
            Again::Newer if !there.untouched => Some(WORKED_ON.into()),
            _ => None,
        };
    }
    if let Some(client) = client.filter(|_| options.go) {
        let mut done = vec![false; rows.len()];
        for at in 0..rows.len() {
            if done[at] || rows[at].left_out.is_some() { continue; }
            // The projects of one file go together, but only one state of each at a time.
            let mut picked: Vec<usize> = vec![at];
            for other in at + 1..rows.len() {
                if !done[other] && rows[other].left_out.is_none() && rows[other].file == rows[at].file && options.same != Same::Versions { picked.push(other); }
            }
            picked.iter().for_each(|p| done[*p] = true);
            if let Err(why) = send(&client, &options, &mut held, &mut rows, &picked) { picked.iter().for_each(|p| rows[*p].left_out = Some(why.clone())); }
        }
    }
    rows.iter().for_each(say);
    let there = rows.iter().filter(|r| r.on_server.is_some()).count();
    let (same, other) = (rows.iter().filter(|r| r.line.same()).count(), rows.iter().filter(|r| r.line.others > 0).count());
    println!("{}: {same} with every date the same, {other} with other dates.", counted(rows.iter().filter(|r| !r.line.project.is_empty()).count(), "project", "projects"));
    if options.go { println!("{} on the server, {} left out.", counted(there, "project is", "projects are"), rows.len() - there); } else { println!("Nothing was sent. --go brings them to the server."); }
    if let Some(log) = &options.log {
        super::write_new(log, &serde_json::to_vec_pretty(&serde_json::json!({"schema": "sam_bring_log_v1", "server": origin, "sent": options.go, "projects": rows})).map_err(|e| e.to_string())?)?;
        println!("Everything about each project: {}", log.display());
    }
    Ok(if options.go && rows.iter().any(|r| r.on_server.is_none()) { 4 } else { 0 })
}
