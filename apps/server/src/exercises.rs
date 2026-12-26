//! Exercises for a class (migration 083; the words and the comparison are sam_commands::exercises). Teachers are the
//! administrators of the server. Whoever starts an exercise gets a copy of its project, which is theirs like any project they
//! made; the teacher can open it too. Handing in keeps the number of the version that counts, so work goes on in the same
//! project afterwards. What was handed in is compared with the teacher's answer when a teacher looks, and kept.
//!
//! A person of the class is told an exercise's name and who put it up, never which projects are behind it.
use crate::{
    admin_preferences,
    authz::{self, authorize_admin},
    error::Failure,
    seats, sharing,
    store::{Account, COMPANY_BATCH_LOCK, ProjectAccess, Store, xer_sources},
    team_access,
};
use sam_commands::exercises::{self, Change, Changed, Exercise, Exercises, FORMAT, Found, Results, Student, Teaching, Yours};
use sam_domain::{admin_preferences::IdKind, workspace::ProjectState};
use std::{sync::Arc, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tokio_postgres::{IsolationLevel, Transaction};

/// Two whole projects are read for a comparison, so one is made at a time.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
/// How long one answer goes on comparing; what is left is asked for again.
const LONG_ENOUGH: Duration = Duration::from_secs(4);
const MOST_EXERCISES: i64 = 500;
const MOST_NAME: usize = 120;

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

/// Changes of exercises one after the other: the numbers are given here, and a copy is made once.
async fn lock(tx: &Transaction<'_>) -> Result<(), Failure> {
    for lock in [COMPANY_BATCH_LOCK, crate::accounts::ACCOUNT_LOCK] { tx.query_one("SELECT pg_advisory_xact_lock($1)", &[&lock]).await?; }
    Ok(())
}

async fn is_teacher(tx: &Transaction<'_>, account: &Account) -> Result<bool, Failure> {
    match authorize_admin(tx, account, false).await { Ok(()) => Ok(true), Err(Failure::AdminRequired) => Ok(false), Err(error) => Err(error) }
}

const TIME: &str = "'YYYY-MM-DD HH24:MI'";

async fn read(tx: &Transaction<'_>, account: &Account) -> Result<Exercises, Failure> {
    let teacher = is_teacher(tx, account).await?;
    let rows = tx.query(&format!(
        "SELECT e.exercise_id, e.name, coalesce(nullif(btrim(i.display_name), ''), e.made_by), e.is_open AND e.start_project IS NOT NULL,
                c.project_id, to_char(c.handed_in_at AT TIME ZONE 'UTC', {TIME}), coalesce(p.head_revision > c.handed_in_revision, false), e.start_project, e.answer_project,
                (SELECT count(*) FROM sam_exercise_copies n WHERE n.exercise_id = e.exercise_id), (SELECT count(n.handed_in_at) FROM sam_exercise_copies n WHERE n.exercise_id = e.exercise_id)
         FROM sam_exercises e LEFT JOIN sam_account_info i ON i.account_id = e.made_by
         LEFT JOIN sam_exercise_copies c ON c.exercise_id = e.exercise_id AND c.account_id = $1 LEFT JOIN sam_projects p ON p.project_id = c.project_id
         WHERE $2 OR c.project_id IS NOT NULL OR (e.is_open AND e.start_project IS NOT NULL) ORDER BY e.exercise_id DESC"), &[&account.id, &teacher]).await?;
    // Where everybody opens every project there are no exercises to put up, so nothing of them shows there.
    Ok(Exercises { teacher: teacher && (!team_access::on() || !rows.is_empty()), exercises: rows.iter().map(|row| Exercise {
        id: row.get(0), name: row.get(1), by: row.get(2), open: row.get(3),
        yours: row.get::<_, Option<String>>(4).map(|project| Yours { project, handed_in: row.get(5), changed: row.get(6) }),
        teaching: teacher.then(|| Teaching { start: row.get(7), answer: row.get(8), started: row.get(9), handed_in: row.get(10) }),
    }).collect() })
}

/// The saved head of a project, whoever may open it.
async fn head(tx: &Transaction<'_>, project: &str) -> Result<(i64, ProjectState), Failure> {
    let row = tx.query_opt(
        "SELECT p.head_revision, r.state_payload FROM sam_projects p JOIN sam_project_revisions r ON (r.project_id, r.revision) = (p.project_id, p.head_revision)
         WHERE p.project_id = $1 AND p.converted_into IS NULL", &[&project]).await?.ok_or(Failure::NotFound)?;
    Ok((row.get(0), serde_json::from_slice(&xer_sources::materialize(tx, row.get(1)).await?)?))
}

/// What a person is called here.
async fn called(tx: &Transaction<'_>, id: &str) -> Result<String, Failure> {
    Ok(tx.query_opt("SELECT nullif(btrim(display_name), '') FROM sam_account_info WHERE account_id = $1", &[&id]).await?.and_then(|row| row.get(0)).unwrap_or_else(|| id.to_owned()))
}

async fn save(tx: &Transaction<'_>, account: &Account, id: Option<i64>, name: &str, start: &str, answer: Option<&str>) -> Result<String, Failure> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MOST_NAME || name.chars().any(char::is_control) { return Err(invalid(format!("Give the exercise a name of at most {MOST_NAME} letters."))); }
    if answer == Some(start) { return Err(invalid("The answer is a project of its own. The class starts from the other one.")); }
    // Everybody would see the answer, and what the others hand in.
    if team_access::on() { return Err(invalid("Everybody here can open every project, so the class would see the answer and each other's work. Turn that off first: it is a switch on your company's Team page.")); }
    for (project, starts) in [(Some(start), true), (answer, false)] {
        let Some(project) = project else { continue };
        let loaded = Store::load_in(tx, project, account, ProjectAccess::FullRead).await.map_err(|error| match error {
            Failure::NotFound | Failure::Forbidden if starts => invalid("Choose a project to start from that you can open."),
            Failure::NotFound | Failure::Forbidden => invalid("Choose an answer that you can open."),
            error => error,
        })?;
        let needs = sam_commands::lan::project_read_scope(&loaded.project.state).map_err(Failure::Invalid)?;
        if starts && !needs.is_empty() {
            return Err(invalid(format!("{} also holds data of {}, which the class cannot open. Start from a copy of it without that.", project, needs.into_keys().collect::<Vec<_>>().join(", "))));
        }
    }
    let message = match id {
        Some(id) => {
            let changed = tx.execute("UPDATE sam_exercises SET name = $2, start_project = $3, answer_project = $4 WHERE exercise_id = $1", &[&id, &name, &start, &answer]).await?;
            if changed == 0 { return Err(gone()); }
            format!("{name} is changed. Copies that were made before stay as they are.")
        }
        None => {
            let row = tx.query_one("SELECT coalesce(max(exercise_id), 0) + 1, count(*) FROM sam_exercises", &[]).await?;
            if row.get::<_, i64>(1) >= MOST_EXERCISES { return Err(invalid(format!("A server holds at most {MOST_EXERCISES} exercises. Remove one first."))); }
            tx.execute("INSERT INTO sam_exercises (exercise_id, name, start_project, answer_project, made_by) VALUES ($1, $2, $3, $4, $5)", &[&row.get::<_, i64>(0), &name, &start, &answer, &account.id]).await?;
            format!("{name} is there for the class now.")
        }
    };
    let Some(answer) = answer else { return Ok(message) };
    let others: Vec<String> = tx.query(
        "SELECT coalesce(nullif(btrim(i.display_name), ''), m.account_id) FROM sam_project_memberships m JOIN sam_accounts a ON a.account_id = m.account_id AND NOT a.disabled
         LEFT JOIN sam_account_info i ON i.account_id = m.account_id
         WHERE m.project_id = $1 AND m.account_id <> $2 AND NOT (lower(m.account_id) = ANY($3)) AND NOT EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = m.account_id) ORDER BY 1",
        &[&answer, &account.id, &seats::exempt()]).await?.iter().map(|row| row.get(0)).collect();
    let seen = match others.as_slice() { [] => return Ok(message), [one] => format!("{one} can open the answer."), many => format!("{} people of the class can open the answer.", many.len()) };
    // Under each other: each line is a sentence that SAM says in the reader's language.
    Ok([message, seen].join("\n"))
}

fn gone() -> Failure { invalid("This exercise is no longer there.") }

/// The copy of whoever asks: made now, or the one they have.
async fn start(tx: &Transaction<'_>, account: &Account, id: i64) -> Result<(String, String), Failure> {
    authz::authorize_active_for_write(tx, account).await?;
    if let Some(row) = tx.query_opt("SELECT project_id FROM sam_exercise_copies WHERE exercise_id = $1 AND account_id = $2", &[&id, &account.id]).await? {
        return Ok((row.get(0), "This is the copy you started.".into()));
    }
    let row = tx.query_opt("SELECT name, start_project, made_by FROM sam_exercises WHERE exercise_id = $1 AND is_open", &[&id]).await?.ok_or_else(gone)?;
    let (name, source, teacher): (String, Option<String>, String) = (row.get(0), row.get(1), row.get(2));
    let source = source.ok_or_else(gone)?;
    if seats::seat_of(tx, &account.id).await? == seats::VIEWER { return Err(Failure::ViewerSeat("You have a viewer place here, and an exercise is done by editing. Ask your teacher for an editor place.".into())); }
    let lengths = admin_preferences::load(tx, false).await?.settings.id_lengths;
    let mut new_id = None;
    for n in 0..1000 {
        let id = exercises::copy_id(id, &account.id, lengths.project as usize, n);
        lengths.check(IdKind::Project, &id).map_err(Failure::Invalid)?;
        if tx.query_opt("SELECT 1 FROM sam_projects WHERE lower(project_id) = lower($1)", &[&id]).await?.is_none() { new_id = Some(id); break; }
    }
    let project = new_id.ok_or(Failure::Invariant("No Project ID is free for this copy."))?;
    let title: String = format!("{name}: {}", called(tx, &account.id).await?).chars().take(200).collect();
    Store::copy_for(tx, account, &source, &project, &title).await?;
    if teacher != account.id { sharing::give_editor(tx, &project, &teacher, &account.id).await?; }
    tx.execute("INSERT INTO sam_exercise_copies (exercise_id, account_id, project_id) VALUES ($1, $2, $3)", &[&id, &account.id, &project]).await?;
    Ok((project, format!("{name} is yours to work on. Press Hand In when you are done.")))
}

async fn hand_in(tx: &Transaction<'_>, account: &Account, project: &str) -> Result<String, Failure> {
    authz::authorize_active_for_write(tx, account).await?;
    let row = tx.query_opt(
        "SELECT e.name, e.is_open, p.head_revision, c.handed_in_revision, coalesce(nullif(btrim(i.display_name), ''), e.made_by) FROM sam_exercise_copies c JOIN sam_exercises e ON e.exercise_id = c.exercise_id
         JOIN sam_projects p ON p.project_id = c.project_id LEFT JOIN sam_account_info i ON i.account_id = e.made_by
         WHERE c.project_id = $1 AND c.account_id = $2 FOR UPDATE OF c FOR SHARE OF p", &[&project, &account.id]).await?.ok_or_else(|| invalid("This project is not an exercise of yours."))?;
    let (name, open, revision, before, teacher): (String, bool, i64, Option<i64>, String) = (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4));
    if !open { return Err(invalid(format!("{name} is closed. Ask {teacher} to open it again."))); }
    if before == Some(revision) { return Err(invalid("You handed this in already, and nothing has changed since.")); }
    tx.execute("UPDATE sam_exercise_copies SET handed_in_revision = $3, handed_in_at = statement_timestamp(), compared_with = NULL, compared = NULL WHERE project_id = $1 AND account_id = $2", &[&project, &account.id, &revision]).await?;
    let scheduled: bool = tx.query_one("SELECT position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.get(0);
    let said = if before.is_some() { format!("Handed in again. {teacher} sees this version now.") } else { format!("Handed in. {teacher} can see it now.") };
    Ok(if scheduled { said } else { [said.as_str(), "It has no dates: press F9 to schedule it, then hand it in again."].join("\n") })
}

/// One row of what a teacher sees.
struct Copy { student: Student, revision: Option<i64>, compared_with: Option<String> }

async fn class(tx: &Transaction<'_>, id: i64) -> Result<Vec<Copy>, Failure> {
    let rows = tx.query(&format!(
        "SELECT a.account_id, coalesce(nullif(btrim(i.display_name), ''), a.account_id), c.project_id, to_char(c.handed_in_at AT TIME ZONE 'UTC', {TIME}),
                coalesce(p.head_revision > c.handed_in_revision, false), c.handed_in_revision, c.compared_with, c.compared
         FROM sam_accounts a LEFT JOIN sam_account_info i ON i.account_id = a.account_id
         LEFT JOIN sam_exercise_copies c ON c.exercise_id = $1 AND c.account_id = a.account_id LEFT JOIN sam_projects p ON p.project_id = c.project_id
         WHERE c.project_id IS NOT NULL OR (NOT a.disabled AND a.deleted_at IS NULL AND NOT (lower(a.account_id) = ANY($2))
             AND NOT EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = a.account_id) AND NOT EXISTS (SELECT 1 FROM sam_guests g WHERE g.account_id = a.account_id)
             AND NOT EXISTS (SELECT 1 FROM sam_account_seats s WHERE s.account_id = a.account_id AND s.seat = 'viewer'))
         ORDER BY lower(coalesce(nullif(btrim(i.display_name), ''), a.account_id)), a.account_id"), &[&id, &seats::exempt()]).await?;
    Ok(rows.iter().map(|row| Copy {
        student: Student {
            account: row.get(0), name: row.get(1), project: row.get(2), handed_in: row.get(3), changed: row.get(4),
            found: row.get::<_, Option<serde_json::Value>>(7).and_then(|kept| serde_json::from_value(kept).ok()),
        },
        revision: row.get(5), compared_with: row.get(6),
    }).collect())
}

impl Store {
    pub(crate) async fn read_exercises(&self, account: &Account) -> Result<Exercises, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        let exercises = read(&tx, account).await?;
        tx.commit().await?;
        Ok(exercises)
    }

    pub(crate) async fn change_exercises(&self, account: &Account, change: &Change) -> Result<Changed, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        lock(&tx).await?;
        if matches!(change, Change::Save { .. } | Change::Open { .. } | Change::Remove { .. }) { authorize_admin(&tx, account, true).await?; }
        let (message, project) = match change {
            Change::Save { id, name, start, answer } => (save(&tx, account, *id, name, start, answer.as_deref()).await?, None),
            Change::Open { id, open } => {
                let row = tx.query_opt("UPDATE sam_exercises SET is_open = $2 WHERE exercise_id = $1 RETURNING name, start_project IS NULL", &[id, open]).await?.ok_or_else(gone)?;
                let name: String = row.get(0);
                if *open && row.get(1) { return Err(invalid(format!("The project {name} starts from was deleted. Choose Change and give it another one."))); }
                (if *open { format!("{name} is open again.") } else { format!("{name} is closed. Nobody can start it or hand it in.") }, None)
            }
            Change::Remove { id } => {
                let name: String = tx.query_opt("DELETE FROM sam_exercises WHERE exercise_id = $1 RETURNING name", &[id]).await?.ok_or_else(gone)?.get(0);
                (format!("{name} is removed. The copies stay with the class as ordinary projects."), None)
            }
            Change::Start { id } => { let (project, message) = start(&tx, account, *id).await?; (message, Some(project)) }
            Change::HandIn { project } => (hand_in(&tx, account, project).await?, None),
        };
        let exercises = read(&tx, account).await?;
        tx.commit().await?;
        Ok(Changed { exercises, message, project })
    }

    /// Everybody of the class with what they handed in, compared with the answer as it is now.
    pub(crate) async fn exercise_results(&self, account: &Account, id: i64) -> Result<Results, Failure> {
        let started = Instant::now();
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, account, false).await?;
        let exercise = read(&tx, account).await?.exercises.into_iter().find(|exercise| exercise.id == id).ok_or_else(gone)?;
        let answer = match exercise.teaching.as_ref().and_then(|t| t.answer.as_deref()) { Some(answer) => Some((answer.to_owned(), head(&tx, answer).await?)), None => None };
        let mut copies = class(&tx, id).await?;
        tx.commit().await?;
        drop(client);
        let (named, answer) = match answer { Some((id, (revision, state))) => (format!("{id}@{revision}"), Some(Arc::new(state))), None => (String::new(), None) };
        let answer_finish = answer.as_deref().and_then(exercises::finish);
        let mut waiting = 0;
        for copy in &mut copies {
            let (Some(project), Some(revision)) = (&copy.student.project, copy.revision) else { copy.student.found = None; continue };
            let with = format!("{FORMAT}/{revision}/{named}");
            if copy.student.found.is_some() && copy.compared_with.as_deref() == Some(with.as_str()) { continue; }
            copy.student.found = None;
            if started.elapsed() > LONG_ENOUGH { waiting += 1; continue; }
            copy.student.found = Some(self.work_out(id, project, revision, &with, answer.clone()).await?);
        }
        Ok(Results { exercise, answer_finish, students: copies.into_iter().map(|copy| copy.student).collect(), waiting })
    }

    /// Compares one version that was handed in, which never changes, and keeps what was found.
    async fn work_out(&self, id: i64, project: &str, revision: i64, with: &str, answer: Option<Arc<ProjectState>>) -> Result<Found, Failure> {
        let _turn = ONE_AT_A_TIME.acquire().await.map_err(Failure::internal)?;
        let client = self.pool().get().await?;
        let row = client.query_opt("SELECT state_payload FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.ok_or(Failure::NotFound)?;
        let state: ProjectState = serde_json::from_slice(&xer_sources::materialize(&**client, row.get(0)).await?)?;
        let found = tokio::task::spawn_blocking(move || exercises::compare(answer.as_deref(), &state)).await.map_err(Failure::internal)?.map_err(Failure::Invalid)?;
        // Handed in again meanwhile: what was found is about a version that no longer counts, and is not kept.
        client.execute("UPDATE sam_exercise_copies SET compared_with = $3, compared = $4 WHERE exercise_id = $1 AND project_id = $2 AND handed_in_revision = $5",
            &[&id, &project, &with, &serde_json::to_value(&found)?, &revision]).await?;
        Ok(found)
    }
}
