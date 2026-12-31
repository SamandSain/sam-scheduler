//! Bring your projects (migrations 088 and 089; the reading is sam_commands::bring). Somebody sends the files of a folder, sees every project in them
//! with its finish in the old program beside SAM's, ticks the ones they want and says who may open them. The server does the work by itself,
//! one file after the other, so the page may be closed, and goes on where it was when it is started again. Files are kept only until then.
use crate::{error::Failure, store::{Account, Store, bring_in::{By, Opens, Piece}}};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use sam_commands::bring::{self, Columns, Line, Remembered, Told};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The largest file, the most of them, and the most they may be together.
const MOST_BYTES: usize = sam_domain::request_policy::BRING_FILE_BYTES;
const MOST_FILES: i64 = 2_000;
const MOST_TOGETHER: i64 = 1024 * 1024 * 1024;
/// How long a list is kept that nobody looks at any more.
const KEPT_DAYS: i32 = 30;
/// What a spreadsheet gets whose headings SAM does not know.
const UNSAID: &str = "SAM does not know what its columns hold.";
/// Work of one step that is meant for a big stack: files nest deeply.
const STACK: usize = 64 << 20;

/// An answer that no browser and no proxy keeps.
fn answer(value: impl Serialize) -> Response { ([(axum::http::header::CACHE_CONTROL, "no-store")], Json(value)).into_response() }

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

/// What SAM says about a project before anything is brought.
mod advice {
    /// Not on the server.
    pub const NEW: &str = "new";
    /// There, from this same file.
    pub const SAME: &str = "same";
    /// There from an older file, and nobody has worked on it since.
    pub const NEWER: &str = "newer";
    /// Changed in the file and in SAM.
    pub const BOTH: &str = "both";
    /// Another project of the server has its ID.
    pub const TAKEN: &str = "taken";
    /// Another of these files holds a newer state of it.
    pub const OLDER: &str = "older";
}

pub(crate) fn router(store: Store) -> Router {
    Router::new()
.route("/api/v1/bring", get(latest).post(begin))
.route("/api/v1/bring/{id}", axum::routing::delete(forget))
.route("/api/v1/bring/{id}/file", post(take))
.route("/api/v1/bring/{id}/read", post(look))
.route("/api/v1/bring/{id}/go", post(go))
.route("/api/v1/bring/{id}/access", post(open))
.route("/api/v1/bring/{id}/columns", get(sheets).post(say))
.layer(DefaultBodyLimit::max(MOST_BYTES))
.layer(axum::middleware::from_fn(few_at_a_time))
.with_state(store)
}

/// A file is in the server's memory while it arrives: two at a time, however many people send theirs, and the others wait their turn.
async fn few_at_a_time(request: axum::extract::Request, next: axum::middleware::Next) -> Response {
    static PLACES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _place = if request.uri().path().ends_with("/file") { PLACES.acquire().await.ok() } else { None };
    next.run(request).await
}

#[derive(Serialize)]
struct Shown {
    id: i64,
    state: String,
    who: Option<Value>,
    started: String,
    files: i64,
    looked_at: i64,
    /// Files that hold nothing SAM reads, or cannot be read, with the reason.
    left_out: Vec<Value>,
    projects: Vec<Value>,
}

impl Store {
    async fn shown_bring(&self, account: &Account) -> Result<Option<Shown>, Failure> {
        let client = self.pool().get().await?;
        let Some(row) = client.query_opt("SELECT bring_id, state, who, to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI') FROM sam_brings WHERE account_id = $1 ORDER BY bring_id DESC LIMIT 1", &[&account.id]).await? else { return Ok(None) };
        let id: i64 = row.get(0);
        let files = client.query("SELECT name, looked_at, problem, file_no, unsaid FROM sam_bring_files WHERE bring_id = $1 ORDER BY file_no", &[&id]).await?;
        let projects = client.query(
            "SELECT p.place, p.name, p.line, p.tied_to, p.advice, p.note, p.state, p.project_id, p.revision, f.changed, p.file_no FROM sam_bring_projects p JOIN sam_bring_files f USING (bring_id, file_no)
             WHERE p.bring_id = $1 ORDER BY p.place", &[&id]).await?;
        Ok(Some(Shown {
            id, state: row.get(1), who: row.get(2), started: row.get(3),
            files: files.len() as i64, looked_at: files.iter().filter(|f| f.get::<_, bool>(1)).count() as i64,
            // `sheet`: a spreadsheet a person can say the columns of (`sheets`), by the number of its file.
            left_out: files.iter().flat_map(|f| {
                let unsaid: Vec<String> = serde_json::from_value(f.get(4)).unwrap_or_default();
                let whole = f.get::<_, Option<String>>(2).filter(|_| unsaid.is_empty()).map(|why| json!({"file": f.get::<_, String>(0), "why": why}));
                unsaid.into_iter().map(|name| json!({"file": name, "why": UNSAID, "sheet": f.get::<_, i32>(3)})).chain(whole).collect::<Vec<_>>()
            }).collect(),
            projects: projects.iter().map(|p| {
                let mut line: Value = p.get(2);
                if let Some(o) = line.as_object_mut() {
                    for (key, value) in [("place", json!(p.get::<_, i32>(0))), ("file", json!(p.get::<_, String>(1))), ("tied_to", json!(p.get::<_, i32>(3))), ("advice", json!(p.get::<_, String>(4))), ("note", json!(p.get::<_, Option<String>>(5))),
                        ("state", json!(p.get::<_, String>(6))), ("on_server", json!(p.get::<_, Option<String>>(7))), ("revision", json!(p.get::<_, Option<i64>>(8))), ("changed", json!(p.get::<_, Option<String>>(9))), ("file_no", json!(p.get::<_, i32>(10)))] { o.insert(key.into(), value); }
                }
                line
            }).collect(),
        }))
    }

    /// The person's own, in the state the step needs.
    async fn own_bring(tx: &tokio_postgres::Transaction<'_>, account: &Account, id: i64, state: &str) -> Result<(), Failure> {
        let row = tx.query_opt("SELECT state FROM sam_brings WHERE bring_id = $1 AND account_id = $2 FOR UPDATE", &[&id, &account.id]).await?.ok_or(Failure::NotFound)?;
        if row.get::<_, String>(0) == state { Ok(()) } else { Err(invalid("This page is not up to date. Load it again.")) }
    }
}

async fn latest(State(store): State<Store>, account: Account) -> Result<Response, Failure> { Ok(answer(store.shown_bring(&account).await?)) }

/// A new one takes the place of what the same person left lying, except while the server is at work on it.
async fn begin(State(store): State<Store>, account: Account) -> Result<Response, Failure> {
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    if tx.query_opt("SELECT 1 FROM sam_brings WHERE account_id = $1 AND state = 'bringing'", &[&account.id]).await?.is_some() { return Err(invalid("Your projects are still on their way. Wait until they are here, then bring more.")); }
    tx.execute("DELETE FROM sam_brings WHERE account_id = $1 OR started_at < statement_timestamp() - make_interval(days => $2)", &[&account.id, &KEPT_DAYS]).await?;
    let id: i64 = tx.query_one("INSERT INTO sam_brings (account_id) VALUES ($1) RETURNING bring_id", &[&account.id]).await?.get(0);
    tx.commit().await?;
    Ok(answer(json!({"id": id})))
}

async fn forget(State(store): State<Store>, account: Account, Path(id): Path<i64>) -> Result<Response, Failure> {
    let gone = store.pool().get().await?.execute("DELETE FROM sam_brings WHERE bring_id = $1 AND account_id = $2 AND state <> 'bringing'", &[&id, &account.id]).await?;
    if gone == 0 { return Err(Failure::NotFound); }
    Ok(answer(json!({})))
}

/// The file's name with its folders, and when it was last changed on the person's computer.
#[derive(Deserialize)]
struct Named { name: String, changed: Option<String> }

async fn take(State(store): State<Store>, account: Account, Path(id): Path<i64>, Query(Named { name, changed }): Query<Named>, body: Bytes) -> Result<Response, Failure> {
    if name.trim().is_empty() || name.chars().count() > 1_000 || name.chars().any(sam_domain::safe_files::is_disguising) { return Err(invalid("A file has a name SAM cannot keep. Rename it and try again.")); }
    let changed = changed.filter(|day| day.len() <= 32 && day.is_ascii());
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    Store::own_bring(&tx, &account, id, "taking").await?;
    let row = tx.query_one("SELECT count(*), coalesce(sum(size), 0)::bigint, coalesce(max(file_no), 0) FROM sam_bring_files WHERE bring_id = $1", &[&id]).await?;
    if row.get::<_, i64>(0) >= MOST_FILES { return Err(invalid(format!("At most {MOST_FILES} files can be brought at once. Bring the rest afterwards."))); }
    if row.get::<_, i64>(1) + body.len() as i64 > MOST_TOGETHER { return Err(invalid("These files are larger together than SAM takes at once. Bring the rest afterwards.")); }
    // What is no schedule is not kept, and named.
    let is_one = bring::kind_inside(&body).is_some() || bring::kind(&name).is_some();
    let kept: Option<&[u8]> = is_one.then_some(&body[..]);
    tx.execute("INSERT INTO sam_bring_files (bring_id, file_no, name, size, changed, bytes, looked_at, problem) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        &[&id, &(row.get::<_, i32>(2) + 1), &name, &(kept.map_or(0, <[u8]>::len) as i64), &changed, &kept, &!is_one, &(!is_one).then_some("It is not a schedule SAM reads.")]).await?;
    tx.commit().await?;
    Ok(answer(json!({"schedule": is_one})))
}

/// Every file is there: the server reads them.
async fn look(State(store): State<Store>, account: Account, Path(id): Path<i64>) -> Result<Response, Failure> {
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    Store::own_bring(&tx, &account, id, "taking").await?;
    tx.execute("UPDATE sam_brings SET state = 'reading' WHERE bring_id = $1", &[&id]).await?;
    tx.commit().await?;
    store.bell.notify_one();
    Ok(answer(json!({})))
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Who { Word(String), People(Vec<String>) }

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    /// The places of the ticked projects; `copies`: those that come beside the one the server has.
    projects: Vec<i32>,
    #[serde(default)]
    copies: Vec<i32>,
    who: Who,
}

async fn go(State(store): State<Store>, account: Account, Path(id): Path<i64>, Json(choice): Json<Choice>) -> Result<Response, Failure> {
    let who = match &choice.who {
        Who::Word(word) if word == "me" || word == "everybody" => json!(word),
        Who::People(people) if people.len() <= 1_000 => json!(people),
        _ => return Err(invalid("Say who may open the projects: only you, everybody, or some people.")),
    };
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    Store::own_bring(&tx, &account, id, "choosing").await?;
    let rows = tx.query("SELECT place, tied_to, advice FROM sam_bring_projects WHERE bring_id = $1", &[&id]).await?;
    let copies: BTreeSet<i32> = choice.copies.iter().copied().collect();
    // Tied projects go together, whichever of them was ticked.
    let ticked: BTreeSet<i32> = rows.iter().filter(|r| choice.projects.contains(&r.get(0)) || copies.contains(&r.get(0))).map(|r| r.get(1)).collect();
    let mut chosen = 0;
    for row in &rows {
        let (place, tied, said): (i32, i32, String) = (row.get(0), row.get(1), row.get(2));
        if !ticked.contains(&tied) { continue; }
        let copy = copies.contains(&place);
        if matches!(said.as_str(), advice::BOTH | advice::TAKEN) && !copy { return Err(invalid("The server has another project with the ID of one of these. Bring it as a copy, or leave it out.")); }
        if copy && rows.iter().filter(|r| r.get::<_, i32>(1) == tied).count() > 1 { return Err(invalid("Projects that are tied to each other cannot be brought as copies.")); }
        tx.execute("UPDATE sam_bring_projects SET state = $3 WHERE bring_id = $1 AND place = $2", &[&id, &place, &if copy { "copy" } else { "chosen" }]).await?;
        chosen += 1;
    }
    if chosen == 0 { return Err(invalid("Tick at least one project.")); }
    tx.execute("UPDATE sam_brings SET state = 'bringing', who = $2 WHERE bring_id = $1", &[&id, &who]).await?;
    tx.commit().await?;
    store.bell.notify_one();
    Ok(answer(json!({"projects": chosen})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Access { who: Who }

/// Lets others into what the person brought, afterwards: everybody, or some people more. Nobody is put out here.
async fn open(State(store): State<Store>, account: Account, Path(id): Path<i64>, Json(access): Json<Access>) -> Result<Response, Failure> {
    let people = match access.who {
        Who::Word(word) if word == "everybody" => None,
        Who::People(people) if !people.is_empty() && people.len() <= 1_000 => Some(people),
        _ => return Err(invalid("Say who may open the projects: everybody, or some people.")),
    };
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&crate::accounts::ACCOUNT_LOCK]).await?;
    crate::authz::authorize_active_for_write(&tx, &account).await?;
    Store::own_bring(&tx, &account, id, "done").await?;
    // Only what the person may still edit: somebody else may have taken a project over since.
    let projects = tx.query("SELECT DISTINCT p.project_id FROM sam_bring_projects p JOIN sam_project_memberships m ON m.project_id = p.project_id AND m.account_id = $2 AND m.profile = 'Editor'
        WHERE p.bring_id = $1 AND p.state = 'there' ORDER BY 1", &[&id, &account.id]).await?;
    for row in &projects {
        let project: String = row.get(0);
        match &people {
            None => crate::team_access::open_for_all(&tx, &project).await?,
            Some(people) => crate::team_access::open_for(&tx, &project, people).await?,
        }
    }
    let was: Option<Value> = tx.query_one("SELECT who FROM sam_brings WHERE bring_id = $1", &[&id]).await?.get(0);
    let who = match people {
        None => json!("everybody"),
        Some(people) => {
            let before = was.and_then(|w| serde_json::from_value::<Vec<String>>(w).ok()).unwrap_or_default();
            json!(before.into_iter().chain(people).collect::<BTreeSet<_>>())
        }
    };
    tx.execute("UPDATE sam_brings SET who = $2 WHERE bring_id = $1", &[&id, &who]).await?;
    tx.commit().await?;
    Ok(answer(json!({"projects": projects.len()})))
}

/// A file, and its name in an archive.
#[derive(Deserialize)]
struct Which { file: i32, name: String }

/// The bytes of a spreadsheet of the person's, as long as nothing is on its way yet.
async fn own_sheet(tx: &tokio_postgres::Transaction<'_>, account: &Account, id: i64, which: &Which) -> Result<Vec<u8>, Failure> {
    let state: String = tx.query_opt("SELECT state FROM sam_brings WHERE bring_id = $1 AND account_id = $2 FOR UPDATE", &[&id, &account.id]).await?.ok_or(Failure::NotFound)?.get(0);
    // Where no file could be read the list is done at once, and the spreadsheets are still here.
    let nothing_yet = state == "choosing" || state == "done" && tx.query_opt("SELECT 1 FROM sam_bring_projects WHERE bring_id = $1", &[&id]).await?.is_none();
    if !nothing_yet { return Err(invalid("This page is not up to date. Load it again.")); }
    let row = tx.query_opt("SELECT name, bytes FROM sam_bring_files WHERE bring_id = $1 AND file_no = $2", &[&id, &which.file]).await?.ok_or(Failure::NotFound)?;
    let (outer, bytes, name): (String, Option<Vec<u8>>, String) = (row.get(0), row.get(1), which.name.clone());
    let bytes = bytes.ok_or(Failure::NotFound)?;
    apart(move || inside(&outer, &name, bytes)).await.map_err(invalid)
}

/// The file of that name: itself, or one of its archive.
fn inside(outer: &str, name: &str, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if outer == name { return Ok(bytes); }
    bring::unpack(outer, bytes)?.into_iter().find(|(file, _)| file == name).map(|(_, bytes)| bytes).ok_or_else(|| "The file is no longer there.".into())
}

/// The first rows of a spreadsheet, and what SAM takes its columns for.
async fn sheets(State(store): State<Store>, account: Account, Path(id): Path<i64>, Query(which): Query<Which>) -> Result<Response, Failure> {
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    let bytes = own_sheet(&tx, &account, id, &which).await?;
    // What was said about it already is where the person goes on.
    let said: Option<Value> = tx.query_one("SELECT said -> $3 FROM sam_bring_files WHERE bring_id = $1 AND file_no = $2", &[&id, &which.file, &which.name]).await?.get(0);
    tx.commit().await?;
    let name = which.name.clone();
    let offers = apart(move || bring::offers(&name, &bytes)).await.map_err(invalid)?;
    if offers.is_empty() { return Err(invalid("There is no table in this file.")); }
    Ok(answer(json!({"sheets": offers, "said": said})))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Said { file: i32, name: String, columns: Columns }

/// What a person says the columns hold. The file is read again that way, and so is every later sheet with the same headings.
async fn say(State(store): State<Store>, account: Account, Path(id): Path<i64>, Json(Said { file, name, columns }): Json<Said>) -> Result<Response, Failure> {
    columns.check().map_err(invalid)?;
    let which = Which { file, name };
    let mut client = store.pool().get().await?;
    let tx = client.transaction().await?;
    let bytes = own_sheet(&tx, &account, id, &which).await?;
    // Tried first, so that whoever says it hears at once what does not work.
    let (name, told) = (which.name.clone(), columns.clone());
    let key = apart(move || { let key = told.key(&name, &bytes)?; bring::read_told(&name, bytes, None, true, &Told { columns: Some(told), ..Told::default() })?; Ok(key) }).await.map_err(invalid)?;
    let columns = serde_json::to_value(&columns)?;
    if let Some(key) = key { tx.execute("INSERT INTO sam_sheet_columns (headings, columns) VALUES ($1, $2) ON CONFLICT (headings) DO UPDATE SET columns = $2, said_at = statement_timestamp()", &[&key, &columns]).await?; }
    // The file, and whatever else may have these headings, is looked at once more.
    let again: Vec<i32> = tx.query("UPDATE sam_bring_files SET said = CASE WHEN file_no = $2 THEN said || jsonb_build_object($3::text, $4::jsonb) ELSE said END, looked_at = false, problem = NULL, unsaid = '[]'
        WHERE bring_id = $1 AND bytes IS NOT NULL AND (file_no = $2 OR unsaid <> '[]') RETURNING file_no", &[&id, &file, &which.name, &columns]).await?.iter().map(|row| row.get(0)).collect();
    tx.execute("DELETE FROM sam_bring_projects WHERE bring_id = $1 AND file_no = ANY($2)", &[&id, &again]).await?;
    tx.execute("UPDATE sam_brings SET state = 'reading' WHERE bring_id = $1", &[&id]).await?;
    tx.commit().await?;
    store.bell.notify_one();
    Ok(answer(json!({})))
}

/// What people of this company said about the columns of their spreadsheets.
async fn remembered(client: &tokio_postgres::Client) -> Result<Remembered, Failure> {
    Ok(client.query("SELECT headings, columns FROM sam_sheet_columns", &[]).await?.iter().filter_map(|row| Some((row.get(0), serde_json::from_value(row.get(1)).ok()?))).collect())
}

// ---- the work

/// Reads and brings what people have sent, one step after the other, as long as the server runs.
pub(crate) async fn work(store: Store) {
    let mut knocked = None::<std::time::Instant>;
    loop {
        match step(&store).await {
            Ok(true) => {
                if knocked.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(60)) { knock().await; knocked = Some(std::time::Instant::now()); }
                continue;
            }
            Ok(false) => {}
            Err(error) => crate::logging::line(&format!("Bringing projects in: {error}")),
        }
        // The bell rings when somebody has sent something; the clock is for what a stopped server left behind.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(60), store.bell.notified()).await;
    }
}

/// Where a server is put to sleep while no line to it is open, its door (`SAM_DOOR`) hears from it once a minute as long as there is work: the
/// person who began it may have closed the page.
async fn knock() {
    let Some(door) = crate::settings::var("SAM_DOOR") else { return };
    let _ = tokio::time::timeout(std::time::Duration::from_secs(2), tokio::net::TcpStream::connect(door.trim().to_owned())).await;
}

/// One file read or one project brought; false when there is nothing to do.
pub(crate) async fn step(store: &Store) -> Result<bool, Failure> {
    let client = store.pool().get().await?;
    let Some(row) = client.query_opt("SELECT bring_id, account_id, state, who FROM sam_brings WHERE state IN ('reading', 'bringing') ORDER BY bring_id LIMIT 1", &[]).await? else { return Ok(false) };
    let (id, account, state, who): (i64, String, String, Option<Value>) = (row.get(0), row.get(1), row.get(2), row.get(3));
    drop(client);
    if state == "reading" { read_next(store, id, &account).await } else { bring_next(store, id, &account, who.unwrap_or_default()).await }
}

/// On a thread of its own with room for deeply nested files; a file that breaks the reader off is named, and the others go on.
async fn apart<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(move || std::thread::Builder::new().stack_size(STACK).spawn(work).map_err(|e| e.to_string())?.join().unwrap_or_else(|_| Err("SAM could not read this file to its end.".into()))).await.map_err(|e| e.to_string())?
}

struct Read { name: String, sum: String, line: Line, tied_to: usize }

/// What a file holds: its projects, why there are none, and the spreadsheets in it a person can say the columns of.
#[derive(Default)]
struct Looked { found: Vec<Read>, problem: Option<String>, unsaid: Vec<String> }

fn read_file(name: &str, bytes: Vec<u8>, said: &BTreeMap<String, Columns>, remembered: &Remembered) -> Result<Looked, String> {
    let mut out: Vec<Read> = vec![];
    let mut unsaid = vec![];
    let mut problems = vec![];
    let several = bring::unpack(name, bytes.clone())?;
    let several = if several.is_empty() { vec![(name.to_owned(), bytes)] } else { several };
    for (name, content) in several {
        let sum = sam_domain::sha256(&content);
        let told = Told { columns: said.get(&name).cloned(), remembered: remembered.clone() };
        match bring::read_told(&name, content.clone(), None, true, &told) {
            Err(why) if why == bring::NOT_ONE && bring::offers(&name, &content).is_ok_and(|offers| !offers.is_empty()) => unsaid.push(name),
            Err(why) => problems.push(format!("{name}: {why}")),
            Ok(found) => {
                let first = out.len();
                let tied = matches!(bring::parcels(&content, None, &found)?.as_slice(), [bring::Parcel::File(..)]);
                for (n, f) in found.iter().enumerate() { out.push(Read { name: name.clone(), sum: sum.clone(), line: f.line(), tied_to: if tied { first } else { first + n } }); }
            }
        }
    }
    // One file: its own reason. Of an archive only what could be read is brought; what could not is said beside it by `read_next`.
    let problem = (out.is_empty() && unsaid.is_empty()).then(|| problems.into_iter().next().map(|p| p.strip_prefix(&format!("{name}: ")).map_or(p.clone(), str::to_owned)).unwrap_or_else(|| "There is no project in it.".into()));
    Ok(Looked { found: out, problem, unsaid })
}

async fn read_next(store: &Store, id: i64, account: &str) -> Result<bool, Failure> {
    let mut client = store.pool().get().await?;
    if let Some(row) = client.query_opt("SELECT file_no, name, bytes, said FROM sam_bring_files WHERE bring_id = $1 AND NOT looked_at ORDER BY file_no LIMIT 1", &[&id]).await? {
        let (file, name, bytes, said): (i32, String, Option<Vec<u8>>, Value) = (row.get(0), row.get(1), row.get(2), row.get(3));
        let (said, before) = (serde_json::from_value(said).unwrap_or_default(), remembered(&client).await?);
        let looked = apart(move || read_file(&name, bytes.unwrap_or_default(), &said, &before)).await.unwrap_or_else(|why| Looked { problem: Some(why), ..Looked::default() });
        let tx = client.transaction().await?;
        match looked {
            Looked { problem: Some(why), .. } => { tx.execute("UPDATE sam_bring_files SET looked_at = true, problem = $3, bytes = NULL WHERE bring_id = $1 AND file_no = $2", &[&id, &file, &why]).await?; }
            Looked { found, unsaid, .. } => {
                let first: i32 = tx.query_one("SELECT coalesce(max(place), -1) + 1 FROM sam_bring_projects WHERE bring_id = $1", &[&id]).await?.get(0);
                for (n, one) in found.iter().enumerate() {
                    tx.execute("INSERT INTO sam_bring_projects (bring_id, place, file_no, name, file_sha256, line, data_date, tied_to) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                        &[&id, &(first + n as i32), &file, &one.name, &one.sum, &serde_json::to_value(&one.line)?, &one.line.data_date, &(first + one.tied_to as i32)]).await?;
                }
                tx.execute("UPDATE sam_bring_files SET looked_at = true, unsaid = $3 WHERE bring_id = $1 AND file_no = $2", &[&id, &file, &serde_json::to_value(&unsaid)?]).await?;
            }
        }
        tx.commit().await?;
        return Ok(true);
    }
    // Everything is read: what is new, what is there already, what is an older state of the same project.
    let tx = client.transaction().await?;
    let there: BTreeMap<String, (Option<String>, bool, bool)> = tx.query(
        "SELECT p.project_id, (SELECT f.file_sha256 FROM sam_project_revisions f WHERE f.project_id = p.project_id AND f.file_sha256 IS NOT NULL ORDER BY f.revision DESC LIMIT 1), r.file_sha256 IS NOT NULL, coalesce(r.editor_account_id = $1, false)
         FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)", &[&account]).await?
.iter().map(|r| (r.get(0), (r.get(1), r.get(2), r.get(3)))).collect();
    let admin = tx.query_opt("SELECT 1 FROM sam_admins WHERE account_id = $1", &[&account]).await?.is_some();
    // Within one project the newest data date first, and of two alike the file that was changed last.
    let rows = tx.query("SELECT p.place, p.line ->> 'project', p.data_date, p.file_sha256, p.name FROM sam_bring_projects p JOIN sam_bring_files f USING (bring_id, file_no)
        WHERE bring_id = $1 ORDER BY 2, 3 DESC, f.changed DESC NULLS LAST, 1 DESC", &[&id]).await?;
    let mut before: Option<(String, String, String)> = None;
    for row in &rows {
        let (place, project, day, sum, file): (i32, String, String, String, String) = (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4));
        let (said, note) = if let Some((_, newest, in_file)) = before.as_ref().filter(|b| b.0 == project) {
            (advice::OLDER, Some(if *newest == day { format!("The same project is in {in_file}, with the same data date.") } else { format!("{in_file} holds a newer state of this project.") }))
        } else {
            match there.get(&project) {
                None => (advice::NEW, None),
                Some((Some(have), ..)) if *have == sum => (advice::SAME, None),
                Some((Some(_), true, own)) if *own || admin => (advice::NEWER, None),
                Some((Some(_), ..)) => (advice::BOTH, None),
                Some((None, ..)) => (advice::TAKEN, None),
            }
        };
        if said != advice::OLDER { before = Some((project, day, file)); }
        tx.execute("UPDATE sam_bring_projects SET advice = $3, note = $4 WHERE bring_id = $1 AND place = $2", &[&id, &place, &said, &note]).await?;
    }
    tx.execute("UPDATE sam_brings SET state = CASE WHEN $2 THEN 'choosing' ELSE 'done' END WHERE bring_id = $1", &[&id, &!rows.is_empty()]).await?;
    tx.commit().await?;
    Ok(true)
}

async fn bring_next(store: &Store, id: i64, account: &str, who: Value) -> Result<bool, Failure> {
    let client = store.pool().get().await?;
    let Some(first) = client.query_opt("SELECT tied_to, file_no, name FROM sam_bring_projects WHERE bring_id = $1 AND state IN ('chosen', 'copy') ORDER BY place LIMIT 1", &[&id]).await? else {
        // All of them are here: the files are not needed any more.
        client.execute("UPDATE sam_bring_files SET bytes = NULL WHERE bring_id = $1", &[&id]).await?;
        client.execute("UPDATE sam_brings SET state = 'done', ended_at = statement_timestamp() WHERE bring_id = $1", &[&id]).await?;
        return Ok(true);
    };
    let (tied, file, name): (i32, i32, String) = (first.get(0), first.get(1), first.get(2));
    let rows = client.query("SELECT place, line ->> 'project', state, file_sha256 FROM sam_bring_projects WHERE bring_id = $1 AND tied_to = $2 AND state IN ('chosen', 'copy') ORDER BY place", &[&id, &tied]).await?;
    let wanted: Vec<(i32, String, bool, String)> = rows.iter().map(|r| (r.get(0), r.get(1), r.get::<_, String>(2) == "copy", r.get(3))).collect();
    let (outer, bytes, said): (String, Option<Vec<u8>>, Option<Value>) = { let r = client.query_one("SELECT name, bytes, said -> $3 FROM sam_bring_files WHERE bring_id = $1 AND file_no = $2", &[&id, &file, &name]).await?; (r.get(0), r.get(1), r.get(2)) };
    let taken: BTreeMap<String, i64> = client.query("SELECT project_id, head_revision FROM sam_projects", &[]).await?.iter().map(|r| (r.get(0), r.get(1))).collect();
    let told = Told { columns: said.and_then(|said| serde_json::from_value(said).ok()), remembered: remembered(&client).await? };
    drop(client);
    let pieces = { let wanted = wanted.clone(); apart(move || pieces(&outer, &name, bytes.unwrap_or_default(), &told, &wanted, &taken)).await };
    let opens = match &who {
        Value::Array(people) => Opens::Only(people.iter().filter_map(|p| p.as_str().map(str::to_owned)).collect()),
        Value::String(word) if word == "me" => Opens::Only(vec![]),
        _ => Opens::Everybody,
    };
    let done = match pieces { Ok(pieces) => store.bring(By::Job(account), pieces, &opens).await.map_err(|e| e.to_string()), Err(why) => Err(why) };
    // Whoever reads this has the file and not the server: it says what they can do.
    let done = done.map_err(|why| if why.contains("storage limit") { format!("{why} Leave the baselines out of the file, or split the project, and import it again.") } else { why });
    let client = store.pool().get().await?;
    for (n, (place, ..)) in wanted.iter().enumerate() {
        match &done {
            Ok(there) => { let one = &there[n.min(there.len() - 1)]; client.execute("UPDATE sam_bring_projects SET state = 'there', project_id = $3, revision = $4 WHERE bring_id = $1 AND place = $2", &[&id, place, &one.project_id, &one.revision]).await?; }
            Err(why) => { client.execute("UPDATE sam_bring_projects SET state = 'refused', note = $3 WHERE bring_id = $1 AND place = $2", &[&id, place, why]).await?; }
        }
    }
    Ok(true)
}

/// The projects as they go in, read once more from their file.
fn pieces(outer: &str, name: &str, bytes: Vec<u8>, told: &Told, wanted: &[(i32, String, bool, String)], taken: &BTreeMap<String, i64>) -> Result<Vec<Piece>, String> {
    let several = bring::unpack(outer, bytes.clone())?;
    let content = if several.is_empty() { bytes } else { several.into_iter().find(|(file, _)| file == name).map(|(_, bytes)| bytes).ok_or("The file is no longer there.")? };
    let found = bring::read_told(name, content, None, true, told)?;
    wanted.iter().map(|(_, project, copy, sum)| {
        let one = found.iter().find(|f| f.session.document().input.project.id == *project).ok_or("The project is no longer in its file.")?;
        let bytes = if one.session.state().calculation.is_some() { one.session.whole_project_bytes()? } else { one.session.export_project_bytes()? };
        let ids = || taken.keys().map(|id| id.to_lowercase()).collect::<BTreeSet<_>>();
        let id = if *copy && taken.contains_key(project) { Some(sam_commands::xer_import_actions::free_copy_id(&ids(), project)?) } else { None };
        // One that came in since the list was made is not written over: the server compares the version again.
        let replace = if id.is_none() { taken.get(project).copied() } else { None };
        Ok(Piece { bytes, id, replace, file: Some(sum.clone()) })
    }).collect()
}
