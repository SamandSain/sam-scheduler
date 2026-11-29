//! Exclusive project access and check-out / check-in from the command line (ADMINISTRATION-004 and -005, SAM only).
//! `access` works on a standalone SQLite workspace (the holder is SAM_ACTOR, else the operating system user); the
//! `lan-` forms work on SAM's own server through the account in SAM_LAN_TOKEN. The rules are crates/storage
//! locks.rs; this file only parses and prints.
use sam_lan_client::Client;
use sam_storage::{
    Workspace,
    checkout_transfer::{Baselines, Review},
    locks::{self, Lock, LockKind},
};
use std::path::Path;

pub const HELP: &str = "Project access (SAM only):
  access status WORKSPACE_DB PROJECT_ID
  access take-exclusive WORKSPACE_DB PROJECT_ID
  access check-out WORKSPACE_DB PROJECT_ID NEW_COPY.json [--baselines all|none|ID,ID] [--approve SHA256]
  access check-in WORKSPACE_DB COPY.json [--approve SHA256]
  access release WORKSPACE_DB PROJECT_ID
  access break WORKSPACE_DB PROJECT_ID
  access lan-status SERVER_ORIGIN PROJECT_ID
  access lan-take-exclusive SERVER_ORIGIN PROJECT_ID
  access lan-check-out SERVER_ORIGIN PROJECT_ID NEW_COPY.json [--baselines all|none|ID,ID] [--approve SHA256]
  access lan-check-in SERVER_ORIGIN COPY.json [--approve SHA256]
  access lan-release SERVER_ORIGIN PROJECT_ID
  access lan-break SERVER_ORIGIN PROJECT_ID
Check-out and check-in show Preview first. Repeat with --approve and its SHA-256 to commit.
Exclusive access lets only its holder commit; others can still open and read. A check-out writes the project to a copy
file (COPY.json) and an editable workspace beside it (COPY.work.db, edit it with the workspace commands or the desktop's
Open Workspace) and lets nobody commit the project until the copy is checked in or the check-out is released. A check-in
sends the work database's current project when COPY.work.db exists, otherwise the copy file's own project. Nothing expires. In a standalone
file anyone with the file may break a lock; on a server only an administrator may.";

pub(super) fn run(args: &[&str]) -> Result<u8, String> {
    sam_commands::on_command_stack(|| run_inner(args))
}

fn kind_words(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "open exclusively",
        LockKind::CheckedOut => "checked out",
    }
}

fn describe(project: &str, kind: &str, holder: &str, base: i64, yours: bool) -> String {
    let who = if yours { format!("you ({holder})") } else { holder.to_owned() };
    let words = LockKind::parse(kind).map_or_else(|| kind.to_owned(), |k| kind_words(k).to_owned());
    format!("{project} is {words} by {who}, from revision {base}.")
}

fn local_lock_line(lock: &Lock) -> String {
    describe(&lock.project_id, lock.kind.id(), &lock.holder, lock.base_revision, lock.holder == locks::local_actor())
}

fn options<'a>(mut args: &'a [&'a str], checkout: bool) -> Result<(Baselines, Option<&'a str>), String> {
    let mut baselines = Baselines::All;
    if let ["--baselines", value, rest @ ..] = args {
        if !checkout {
            return Err("Baseline selection belongs to check-out.".into());
        }
        baselines = Baselines::parse(value)?;
        args = rest;
    }
    match args {
        [] => Ok((baselines, None)),
        ["--approve", digest] => Ok((baselines, Some(digest))),
        _ => Err("Use --baselines before --approve. See access help.".into()),
    }
}

fn approve(review: &Review, approved: Option<&str>) -> Result<bool, String> {
    let digest = review.digest()?;
    match approved {
        Some(value) if value == digest => Ok(true),
        Some(_) => Err("The transfer changed since Preview. Run Preview again.".into()),
        None => {
            println!("{}\nApprove with --approve {digest}", review.sentence());
            Ok(false)
        }
    }
}

fn release_note(kind: LockKind) -> &'static str {
    match kind {
        LockKind::Exclusive => "others can commit again.",
        LockKind::CheckedOut => "the checked-out copy is abandoned and its changes will not be accepted.",
    }
}

#[inline(never)]
fn run_inner(args: &[&str]) -> Result<u8, String> {
    let actor = locks::local_actor();
    match args {
        ["status", db, id] => {
            let store = Workspace::open_read_only(Path::new(db))?;
            let head = store.load(id)?.revision;
            match store.project_lock(id)? {
                None => println!("{id} is open to everyone at revision {head}."),
                Some(lock) => println!("{} The project is at revision {head}.", local_lock_line(&lock)),
            }
        }
        ["take-exclusive", db, id] => {
            let lock = Workspace::open(Path::new(db))?.take_project_lock(id, LockKind::Exclusive, &actor)?;
            println!("{}", local_lock_line(&lock));
        }
        ["check-out", db, id, copy, args @ ..] => {
            let (baselines, approved) = options(args, true)?;
            let stage = Workspace::open_read_only(Path::new(db))?
.preview_check_out(id, &actor, Path::new(copy), baselines)?;
            if approve(stage.review(), approved)? {
                let review = stage.review().clone();
                let work = Workspace::open(Path::new(db))?.commit_check_out(&review, stage, &actor)?;
                println!("Checked out {id} at revision {}. Open {} to edit.", review.source.revision, work.display());
            }
        }
        ["check-in", db, copy, args @ ..] => {
            let (_, approved) = options(args, false)?;
            let stage = Workspace::open_read_only(Path::new(db))?.preview_check_in_copy(Path::new(copy), &actor)?;
            if approve(stage.review(), approved)? {
                let review = stage.review().clone();
                let revision = Workspace::open(Path::new(db))?.commit_check_in(&review, stage, &actor)?;
                println!("Checked in {} as revision {revision}.", review.source.project);
            }
        }
        ["release", db, id] => {
            let lock = Workspace::open(Path::new(db))?.release_project_lock(id, &actor, false)?;
            println!("Released {}: {}", lock.project_id, release_note(lock.kind));
        }
        ["break", db, id] => {
            let lock = Workspace::open(Path::new(db))?.release_project_lock(id, &actor, true)?;
            println!("Broke the lock on {} held by {}: {}", lock.project_id, lock.holder, release_note(lock.kind));
        }
        ["lan-status", origin, id] => {
            let status = Client::from_env(origin)?.lock_status(id).map_err(|e| e.to_string())?;
            match status.lock {
                None => println!("{id} is open to everyone at revision {}.", status.revision),
                Some(l) => println!(
                    "{} The project is at revision {}.",
                    describe(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours),
                    status.revision
),
            }
        }
        ["lan-take-exclusive", origin, id] => {
            let l = Client::from_env(origin)?.take_exclusive(id).map_err(|e| e.to_string())?.lock;
            println!("{}", describe(&l.project_id, &l.kind, &l.holder, l.base_revision, l.yours));
        }
        ["lan-check-out", origin, id, copy, args @ ..] => {
            let (baselines, approved) = options(args, true)?;
            let client = Client::from_env(origin)?;
            let stage = client.preview_checkout(id, Path::new(copy), baselines)?;
            if approve(stage.review(), approved)? {
                let revision = stage.review().source.revision;
                let work = client.commit_checkout(&stage.review().digest()?, stage)?;
                println!("Checked out {id} at revision {revision}. Open {} to edit.", work.display());
            }
        }
        ["lan-check-in", origin, copy, args @ ..] => {
            let (_, approved) = options(args, false)?;
            let client = Client::from_env(origin)?;
            let stage = client.preview_checkin(Path::new(copy))?;
            if approve(stage.review(), approved)? {
                let id = stage.review().source.project.clone();
                let done = client.commit_checkin(&stage.review().digest()?, stage)?;
                println!("Checked in {id} as revision {}.", done.revision);
            }
        }
        ["lan-release", origin, id] => {
            let released = Client::from_env(origin)?.release_lock(id).map_err(|e| e.to_string())?.released;
            let kind = LockKind::parse(&released.kind).unwrap_or(LockKind::Exclusive);
            println!("Released {}: {}", released.project_id, release_note(kind));
        }
        ["lan-break", origin, id] => {
            let released = Client::from_env(origin)?.break_lock(id).map_err(|e| e.to_string())?.released;
            println!("Broke the lock on {} held by {}.", released.project_id, released.holder);
        }
        _ => return Err(format!("Unknown access command.\n{HELP}")),
    }
    Ok(0)
}
