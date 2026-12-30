//! Exercises for a class (migration 083; the words and the comparison are sam_commands::exercises). Teachers are the
//! administrators of the server. Whoever starts an exercise gets a copy of its project, which is theirs like any project they
//! made; the teacher can open it too. Handing in keeps the number of the version that counts, so work goes on in the same
//! project afterwards. What was handed in is compared with the teacher's answer when a teacher looks, and kept.
//!
//! A person of the class is told an exercise's name and who put it up, never which projects are behind it.
//!
//! The class works on an exercise alone, in groups, or all together (migration 087). A group has one copy, which its people open and
//! change at the same time, and hands it in once. Somebody in no group works alone.
use crate::{
    admin_preferences,
    authz::{self, authorize_admin},
    class,
    error::Failure,
    seats, sharing,
    store::{Account, COMPANY_BATCH_LOCK, ProjectAccess, Store, xer_sources},
    team_access,
};
use sam_commands::exercises::{self, Change, Changed, Did, Exercise, Exercises, FORMAT, Found, Groups, MOST_GROUPS, Member, Results, Student, Teaching, Way, Work, Yours};
use sam_domain::{admin_preferences::IdKind, workspace::ProjectState};
use std::{collections::BTreeMap, sync::Arc, time::{Duration, Instant}};
use tokio::sync::Semaphore;
use tokio_postgres::{IsolationLevel, Transaction};

/// Two whole projects are read for a comparison, so one is made at a time.
static ONE_AT_A_TIME: Semaphore = Semaphore::const_new(1);
/// How long one answer goes on comparing; what is left is asked for again.
const LONG_ENOUGH: Duration = Duration::from_secs(4);
const MOST_EXERCISES: i64 = 500;
const MOST_NAME: usize = 120;
/// The most lines of who did what in one copy, and the most rows of one of them.
const MOST_DID: usize = 300;
const MOST_DID_ROWS: usize = 60;

/// The copy that counts for account `who` in exercise e, whichever way the class works on it: g is a group's (or the whole class's), c is
/// somebody's own. m is the group they are in.
const COPIES: &str = "LEFT JOIN sam_exercise_ways w ON w.exercise_id = e.exercise_id
         LEFT JOIN sam_exercise_members m ON m.exercise_id = e.exercise_id AND m.account_id = who AND w.way = 'groups'
         LEFT JOIN sam_group_copies g ON g.exercise_id = e.exercise_id AND g.group_no = CASE WHEN w.way = 'everybody' THEN 0 ELSE m.group_no END
         LEFT JOIN sam_exercise_copies c ON c.exercise_id = e.exercise_id AND c.account_id = who AND w.way IS DISTINCT FROM 'everybody' AND m.group_no IS NULL";
fn copies(who: &str) -> String { COPIES.replace("who", who) }

/// The class: everybody with an editor place who is neither a teacher nor a guest. `exempt` is the parameter with the cloud's own accounts.
fn of_the_class(exempt: &str) -> String {
    format!("NOT a.disabled AND a.deleted_at IS NULL AND NOT (lower(a.account_id) = ANY({exempt}))
             AND NOT EXISTS (SELECT 1 FROM sam_admins d WHERE d.account_id = a.account_id) AND NOT EXISTS (SELECT 1 FROM sam_guests x WHERE x.account_id = a.account_id)
             AND NOT EXISTS (SELECT 1 FROM sam_account_seats s WHERE s.account_id = a.account_id AND s.seat = 'viewer')")
}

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
    // Of a group's copy somebody is told once it is theirs to open; until then they have not started.
    let rows = tx.query(&format!(
        "SELECT e.exercise_id, e.name, coalesce(nullif(btrim(i.display_name), ''), e.made_by), e.is_open AND e.start_project IS NOT NULL,
                y.project_id, to_char(y.handed_in_at AT TIME ZONE 'UTC', {TIME}), coalesce(p.head_revision > y.handed_in_revision, false), e.start_project, e.answer_project,
                (SELECT count(*) FROM sam_exercise_copies n WHERE n.exercise_id = e.exercise_id) + (SELECT count(*) FROM sam_group_copies n WHERE n.exercise_id = e.exercise_id),
                (SELECT count(n.handed_in_at) FROM sam_exercise_copies n WHERE n.exercise_id = e.exercise_id) + (SELECT count(n.handed_in_at) FROM sam_group_copies n WHERE n.exercise_id = e.exercise_id),
                y.way, ARRAY(SELECT coalesce(nullif(btrim(j.display_name), ''), o.account_id) FROM sam_exercise_members o LEFT JOIN sam_account_info j ON j.account_id = o.account_id
                    WHERE o.exercise_id = e.exercise_id AND o.group_no = y.group_no AND o.account_id <> $1 ORDER BY 1)
         FROM sam_exercises e LEFT JOIN sam_account_info i ON i.account_id = e.made_by
         LEFT JOIN LATERAL (SELECT w.way, m.group_no, CASE WHEN g.project_id IS NULL THEN c.project_id ELSE g.project_id END AS project_id,
                CASE WHEN g.project_id IS NULL THEN c.handed_in_at ELSE g.handed_in_at END AS handed_in_at, CASE WHEN g.project_id IS NULL THEN c.handed_in_revision ELSE g.handed_in_revision END AS handed_in_revision
             FROM (SELECT e.exercise_id) own {copies}
) y ON true
         LEFT JOIN sam_projects p ON p.project_id = y.project_id
         WHERE $2 OR y.project_id IS NOT NULL OR (e.is_open AND e.start_project IS NOT NULL) ORDER BY e.exercise_id DESC", copies = copies("$1").replace("e.exercise_id", "own.exercise_id")), &[&account.id, &teacher]).await?;
    // Where everybody opens every project there are no exercises to put up, so nothing of them shows there.
    let mut exercises = Vec::with_capacity(rows.len());
    for row in &rows {
        let project: Option<String> = row.get(4);
        let opens = match &project { Some(project) => tx.query_opt("SELECT 1 FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2", &[project, &account.id]).await?.is_some(), None => false };
        exercises.push(Exercise {
            id: row.get(0), name: row.get(1), by: row.get(2), open: row.get(3), way: row.get::<_, Option<&str>>(11).and_then(Way::parse).unwrap_or_default(), with: row.get(12),
            yours: project.filter(|_| opens).map(|project| Yours { project, handed_in: row.get(5), changed: row.get(6) }),
            teaching: teacher.then(|| Teaching { start: row.get(7), answer: row.get(8), started: row.get(9), handed_in: row.get(10) }),
        });
    }
    Ok(Exercises { teacher: teacher && (!team_access::on() || !rows.is_empty()), exercises, class: class::read(tx, &account.id, teacher).await? })
}

/// How the class works on an exercise.
async fn way(tx: &Transaction<'_>, id: i64) -> Result<Way, Failure> {
    Ok(tx.query_opt("SELECT way FROM sam_exercise_ways WHERE exercise_id = $1", &[&id]).await?.and_then(|row| Way::parse(row.get(0))).unwrap_or_default())
}

/// Somebody has started it, alone or in a group.
async fn begun(tx: &Transaction<'_>, id: i64) -> Result<bool, Failure> {
    Ok(tx.query_one("SELECT EXISTS (SELECT 1 FROM sam_exercise_copies WHERE exercise_id = $1) OR EXISTS (SELECT 1 FROM sam_group_copies WHERE exercise_id = $1)", &[&id]).await?.get(0))
}

async fn groups(tx: &Transaction<'_>, id: i64) -> Result<Groups, Failure> {
    tx.query_opt("SELECT 1 FROM sam_exercises WHERE exercise_id = $1", &[&id]).await?.ok_or_else(gone)?;
    let rows = tx.query(&format!(
        "SELECT a.account_id, coalesce(nullif(btrim(i.display_name), ''), a.account_id), b.group_no, EXISTS (SELECT 1 FROM sam_class_links l WHERE l.account_id = a.account_id),
                coalesce(g.project_id, c.project_id) IS NOT NULL
         FROM sam_accounts a CROSS JOIN sam_exercises e LEFT JOIN sam_account_info i ON i.account_id = a.account_id
         LEFT JOIN sam_exercise_members b ON b.exercise_id = e.exercise_id AND b.account_id = a.account_id {copies}
         WHERE e.exercise_id = $1 AND {class} ORDER BY lower(coalesce(nullif(btrim(i.display_name), ''), a.account_id)), a.account_id", copies = copies("a.account_id"), class = of_the_class("$2")), &[&id, &seats::exempt()]).await?;
    Ok(Groups { exercise: id, way: way(tx, id).await?, begun: begun(tx, id).await?, members: rows.iter().map(|row| Member {
        account: row.get(0), name: row.get(1), group: row.get::<_, Option<i32>>(2).map(|n| n as u32), links: row.get(3), started: row.get(4),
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

/// The group whoever asks works in: 0 is the whole class, none is alone.
async fn group_of(tx: &Transaction<'_>, id: i64, account: &str) -> Result<Option<i32>, Failure> {
    Ok(match way(tx, id).await? {
        Way::Alone => None,
        Way::Everybody => Some(0),
        Way::Groups => tx.query_opt("SELECT group_no FROM sam_exercise_members WHERE exercise_id = $1 AND account_id = $2", &[&id, &account]).await?.map(|row| row.get(0)),
    })
}

/// The copy of a group, when it has one.
async fn copy_of(tx: &Transaction<'_>, id: i64, group: i32) -> Result<Option<String>, Failure> {
    Ok(tx.query_opt("SELECT project_id FROM sam_group_copies WHERE exercise_id = $1 AND group_no = $2", &[&id, &group]).await?.map(|row| row.get(0)))
}

/// Gives somebody the group's copy to work in, unless they have it.
async fn let_in(tx: &Transaction<'_>, project: &str, account: &str, by: &str) -> Result<(), Failure> {
    let has = tx.query_opt("SELECT 1 FROM sam_project_memberships WHERE project_id = $1 AND account_id = $2 AND granted_by_obs IS DISTINCT FROM ''", &[&project, &account]).await?;
    if has.is_none() { sharing::give_editor(tx, project, account, by).await?; }
    Ok(())
}

/// The copy of whoever asks, or of their group: made now, or the one there is.
async fn start(tx: &Transaction<'_>, account: &Account, id: i64) -> Result<(String, String), Failure> {
    authz::authorize_active_for_write(tx, account).await?;
    let group = group_of(tx, id, &account.id).await?;
    let viewer = seats::seat_of(tx, &account.id).await? == seats::VIEWER;
    let no_viewer = || Failure::ViewerSeat("You have a viewer place here, and an exercise is done by editing. Ask your teacher for an editor place.".into());
    match group {
        None => if let Some(row) = tx.query_opt("SELECT project_id FROM sam_exercise_copies WHERE exercise_id = $1 AND account_id = $2", &[&id, &account.id]).await? {
            return Ok((row.get(0), "This is the copy you started.".into()));
        },
        Some(group) => if let Some(project) = copy_of(tx, id, group).await? {
            if viewer { return Err(no_viewer()); }
            let teacher: String = tx.query_one("SELECT made_by FROM sam_exercises WHERE exercise_id = $1", &[&id]).await?.get(0);
            let_in(tx, &project, &account.id, &teacher).await?;
            return Ok((project, if group == 0 { "This is the schedule the whole class works in." } else { "This is the schedule your group works in." }.into()));
        },
    }
    let row = tx.query_opt("SELECT name, start_project, made_by FROM sam_exercises WHERE exercise_id = $1 AND is_open", &[&id]).await?.ok_or_else(gone)?;
    let (name, source, teacher): (String, Option<String>, String) = (row.get(0), row.get(1), row.get(2));
    let source = source.ok_or_else(gone)?;
    if viewer { return Err(no_viewer()); }
    let lengths = admin_preferences::load(tx, false).await?.settings.id_lengths;
    let whose = match group { None => account.id.clone(), Some(0) => "CLASS".into(), Some(group) => format!("GROUP{group}") };
    let mut new_id = None;
    for n in 0..1000 {
        let id = exercises::copy_id(id, &whose, lengths.project as usize, n);
        lengths.check(IdKind::Project, &id).map_err(Failure::Invalid)?;
        if tx.query_opt("SELECT 1 FROM sam_projects WHERE lower(project_id) = lower($1)", &[&id]).await?.is_none() { new_id = Some(id); break; }
    }
    let project = new_id.ok_or(Failure::Invariant("No Project ID is free for this copy."))?;
    let title = match group { None => format!("{name}: {}", called(tx, &account.id).await?), Some(0) => name.clone(), Some(group) => format!("{name}, Group {group}") };
    Store::copy_for(tx, account, &source, &project, &title.chars().take(200).collect::<String>()).await?;
    if teacher != account.id { sharing::give_editor(tx, &project, &teacher, &account.id).await?; }
    let Some(group) = group else {
        tx.execute("INSERT INTO sam_exercise_copies (exercise_id, account_id, project_id) VALUES ($1, $2, $3)", &[&id, &account.id, &project]).await?;
        return Ok((project, format!("{name} is yours to work on. Press Hand In when you are done.")));
    };
    tx.execute("INSERT INTO sam_group_copies (exercise_id, group_no, project_id, started_by) VALUES ($1, $2, $3, $4)", &[&id, &group, &project, &account.id]).await?;
    // The others of the group find it at once. Of the whole class everybody gets it when they press Start.
    let others = tx.query("SELECT account_id FROM sam_exercise_members WHERE exercise_id = $1 AND group_no = $2 AND account_id <> $3", &[&id, &group, &account.id]).await?;
    for other in &others { let_in(tx, &project, other.get(0), &teacher).await?; }
    Ok((project, if group == 0 { format!("{name} is there for the whole class to work in, together.") } else { format!("{name} is there for your group to work in, together. One of you presses Hand In when you are done.") }))
}

async fn hand_in(tx: &Transaction<'_>, account: &Account, project: &str) -> Result<String, Failure> {
    authz::authorize_active_for_write(tx, account).await?;
    let of = |table: &str, whose: &str| format!(
        "SELECT e.name, e.is_open, p.head_revision, c.handed_in_revision, coalesce(nullif(btrim(i.display_name), ''), e.made_by) FROM {table} c JOIN sam_exercises e ON e.exercise_id = c.exercise_id
         JOIN sam_projects p ON p.project_id = c.project_id LEFT JOIN sam_account_info i ON i.account_id = e.made_by
         WHERE c.project_id = $1 AND {whose} FOR UPDATE OF c FOR SHARE OF p");
    let own = tx.query_opt(&of("sam_exercise_copies", "c.account_id = $2"), &[&project, &account.id]).await?;
    let together = own.is_none();
    // Whoever is in the group hands in for all of it; of the whole class, whoever works in it.
    let row = match own {
        Some(row) => row,
        None => tx.query_opt(&of("sam_group_copies", "(EXISTS (SELECT 1 FROM sam_exercise_members m WHERE m.exercise_id = c.exercise_id AND m.group_no = c.group_no AND m.account_id = $2)
                 OR (c.group_no = 0 AND EXISTS (SELECT 1 FROM sam_project_memberships k WHERE k.project_id = c.project_id AND k.account_id = $2)))"), &[&project, &account.id]).await?
.ok_or_else(|| invalid("This project is not an exercise of yours."))?,
    };
    let (name, open, revision, before, teacher): (String, bool, i64, Option<i64>, String) = (row.get(0), row.get(1), row.get(2), row.get(3), row.get(4));
    if !open { return Err(invalid(format!("{name} is closed. Ask {teacher} to open it again."))); }
    if before == Some(revision) { return Err(invalid(if together { "This is handed in already, and nothing has changed since." } else { "You handed this in already, and nothing has changed since." })); }
    if together {
        tx.execute("UPDATE sam_group_copies SET handed_in_revision = $2, handed_in_at = statement_timestamp(), handed_in_by = $3, compared_with = NULL, compared = NULL WHERE project_id = $1", &[&project, &revision, &account.id]).await?;
    } else {
        tx.execute("UPDATE sam_exercise_copies SET handed_in_revision = $3, handed_in_at = statement_timestamp(), compared_with = NULL, compared = NULL WHERE project_id = $1 AND account_id = $2", &[&project, &account.id, &revision]).await?;
    }
    let scheduled: bool = tx.query_one("SELECT position(convert_to('\"calculation\":null', 'UTF8') IN state_payload) = 0 FROM sam_project_revisions WHERE project_id = $1 AND revision = $2", &[&project, &revision]).await?.get(0);
    let said = match (before.is_some(), together) {
        (true, _) => format!("Handed in again. {teacher} sees this version now."),
        (false, true) => format!("Handed in for all of you. {teacher} can see it now."),
        (false, false) => format!("Handed in. {teacher} can see it now."),
    };
    Ok(if scheduled { said } else { [said.as_str(), "It has no dates: press F9 to schedule it, then hand it in again."].join("\n") })
}

/// How the class works on an exercise, from now on.
async fn choose_way(tx: &Transaction<'_>, id: i64, wanted: Way) -> Result<String, Failure> {
    let name: String = tx.query_opt("SELECT name FROM sam_exercises WHERE exercise_id = $1", &[&id]).await?.ok_or_else(gone)?.get(0);
    if way(tx, id).await? != wanted {
        if begun(tx, id).await? { return Err(invalid(format!("Somebody has started {name} already, so how the class works on it stays. Put it up as a new exercise to have it another way."))); }
        match wanted {
            Way::Alone => tx.execute("DELETE FROM sam_exercise_ways WHERE exercise_id = $1", &[&id]).await?,
            _ => tx.execute("INSERT INTO sam_exercise_ways (exercise_id, way) VALUES ($1, $2) ON CONFLICT (exercise_id) DO UPDATE SET way = excluded.way", &[&id, &wanted.id()]).await?,
        };
    }
    Ok(match wanted {
        Way::Alone => "Everybody gets a copy of their own.",
        Way::Groups => "Each group works in one schedule together. Whoever is in no group works alone.",
        Way::Everybody => "The whole class works in one schedule together.",
    }.into())
}

/// Puts somebody into a group, or into none. A group that has started lets them in at once, and the one they leave no longer does.
async fn put_into(tx: &Transaction<'_>, by: &Account, id: i64, account: &str, group: Option<u32>) -> Result<String, Failure> {
    if way(tx, id).await? != Way::Groups { return Err(invalid("Choose In groups first.")); }
    if group.is_some_and(|n| !(1..=MOST_GROUPS).contains(&n)) { return Err(invalid(format!("A group has a number from 1 to {MOST_GROUPS}."))); }
    tx.query_opt(&format!("SELECT 1 FROM sam_accounts a WHERE a.account_id = $1 AND {}", of_the_class("$2")), &[&account, &seats::exempt()]).await?.ok_or_else(|| invalid("That person is no longer in the class."))?;
    let name = called(tx, account).await?;
    let before: Option<i32> = tx.query_opt("SELECT group_no FROM sam_exercise_members WHERE exercise_id = $1 AND account_id = $2", &[&id, &account]).await?.map(|row| row.get(0));
    let after = group.map(|n| n as i32);
    if before != after {
        if let Some(before) = before && let Some(project) = copy_of(tx, id, before).await? { sharing::take(tx, &project, account).await?; }
        match after {
            None => tx.execute("DELETE FROM sam_exercise_members WHERE exercise_id = $1 AND account_id = $2", &[&id, &account]).await?,
            Some(n) => tx.execute("INSERT INTO sam_exercise_members (exercise_id, account_id, group_no) VALUES ($1, $2, $3) ON CONFLICT (exercise_id, account_id) DO UPDATE SET group_no = excluded.group_no", &[&id, &account, &n]).await?,
        };
        if let Some(n) = after && let Some(project) = copy_of(tx, id, n).await? { let_in(tx, &project, account, &by.id).await?; }
    }
    let Some(group) = group else { return Ok(format!("{name} works alone.")) };
    let names: Vec<String> = tx.query(
        "SELECT coalesce(nullif(btrim(i.display_name), ''), m.account_id) FROM sam_exercise_members m LEFT JOIN sam_account_info i ON i.account_id = m.account_id WHERE m.exercise_id = $1 AND m.group_no = $2 ORDER BY 1",
        &[&id, &(group as i32)]).await?.iter().map(|row| row.get(0)).collect();
    Ok(if names.len() < 2 { format!("{name} is the only one in group {group} so far.") } else { format!("{} work in one schedule and hand in together.", names.join(", ")) })
}

/// Makes the groups by chance, of everybody who has not started. A group that has started stays as it is.
async fn mix(tx: &Transaction<'_>, id: i64, size: u32) -> Result<String, Failure> {
    if !(2..=exercises::MOST_TOGETHER).contains(&size) { return Err(invalid(format!("A group has 2 to {} people.", exercises::MOST_TOGETHER))); }
    if way(tx, id).await? != Way::Groups { choose_way(tx, id, Way::Groups).await?; }
    tx.execute(
        "DELETE FROM sam_exercise_members m WHERE m.exercise_id = $1 AND NOT EXISTS (SELECT 1 FROM sam_group_copies g WHERE g.exercise_id = m.exercise_id AND g.group_no = m.group_no)", &[&id]).await?;
    let free: Vec<String> = tx.query(&format!(
        "SELECT a.account_id FROM sam_accounts a WHERE {} AND NOT EXISTS (SELECT 1 FROM sam_exercise_members m WHERE m.exercise_id = $2 AND m.account_id = a.account_id)
           AND NOT EXISTS (SELECT 1 FROM sam_exercise_copies c WHERE c.exercise_id = $2 AND c.account_id = a.account_id) ORDER BY random()", of_the_class("$1")), &[&seats::exempt(), &id]).await?.iter().map(|row| row.get(0)).collect();
    if free.is_empty() { return Err(invalid("Everybody has started already, so there is nobody left to mix.")); }
    let last: i32 = tx.query_one("SELECT coalesce(max(group_no), 0) FROM sam_group_copies WHERE exercise_id = $1", &[&id]).await?.get(0);
    let numbers = exercises::mixed(free.len(), size);
    let made = numbers.iter().max().copied().unwrap_or(0);
    if last as u32 + made > MOST_GROUPS { return Err(invalid(format!("An exercise has at most {MOST_GROUPS} groups. Make them larger."))); }
    for (account, n) in free.iter().zip(&numbers) {
        tx.execute("INSERT INTO sam_exercise_members (exercise_id, account_id, group_no) VALUES ($1, $2, $3)", &[&id, account, &(last + *n as i32)]).await?;
    }
    Ok(if made == 1 { "One group, by chance.".into() } else { format!("{made} groups, by chance.") })
}

/// Lets one student, or all of them, send links, or no longer.
async fn let_send(tx: &Transaction<'_>, account: Option<&str>, on: bool) -> Result<String, Failure> {
    if !class::on() { return Err(invalid("This is for the server of a class.")); }
    let who: Vec<String> = tx.query(&format!("SELECT a.account_id FROM sam_accounts a WHERE ($1::text IS NULL OR a.account_id = $1) AND {}", of_the_class("$2")), &[&account, &seats::exempt()]).await?.iter().map(|row| row.get(0)).collect();
    if account.is_some() && who.is_empty() { return Err(invalid("That person is no longer in the class.")); }
    for one in &who {
        if on { tx.execute("INSERT INTO sam_class_links (account_id) VALUES ($1) ON CONFLICT DO NOTHING", &[one]).await?; }
        else if tx.execute("DELETE FROM sam_class_links WHERE account_id = $1", &[one]).await? > 0 { sharing::stop_links_of(tx, one).await?; }
    }
    Ok(match (account, on) {
        (Some(one), true) => format!("{} can send links now.", called(tx, one).await?),
        (Some(one), false) => format!("{} can no longer send links, and the ones sent have stopped.", called(tx, one).await?),
        (None, true) => "The whole class can send links now.".into(),
        (None, false) => "Nobody in the class can send links, and the ones sent have stopped.".into(),
    })
}

/// One row of what a teacher sees.
struct Copy { student: Student, revision: Option<i64>, compared_with: Option<String> }

async fn everybody(tx: &Transaction<'_>, id: i64) -> Result<Vec<Copy>, Failure> {
    // A version that is an exercise's first one was made by SAM, not by whoever pressed Start.
    let rows = tx.query(&format!(
        "SELECT a.account_id, coalesce(nullif(btrim(i.display_name), ''), a.account_id), coalesce(g.project_id, c.project_id),
                to_char((CASE WHEN g.project_id IS NULL THEN c.handed_in_at ELSE g.handed_in_at END) AT TIME ZONE 'UTC', {TIME}),
                coalesce(p.head_revision > CASE WHEN g.project_id IS NULL THEN c.handed_in_revision ELSE g.handed_in_revision END, false),
                CASE WHEN g.project_id IS NULL THEN c.handed_in_revision ELSE g.handed_in_revision END, CASE WHEN g.project_id IS NULL THEN c.compared_with ELSE g.compared_with END,
                CASE WHEN g.project_id IS NULL THEN c.compared ELSE g.compared END, CASE WHEN w.way = 'everybody' THEN 0 ELSE m.group_no END, v.saves, to_char(v.last AT TIME ZONE 'UTC', {TIME})
         FROM sam_accounts a CROSS JOIN sam_exercises e LEFT JOIN sam_account_info i ON i.account_id = a.account_id {copies}
         LEFT JOIN sam_projects p ON p.project_id = coalesce(g.project_id, c.project_id)
         LEFT JOIN LATERAL (SELECT count(*) AS saves, max(r.saved_at) AS last FROM sam_project_revisions r WHERE r.project_id = p.project_id AND r.editor_account_id = a.account_id AND r.revision > 1) v ON true
         WHERE e.exercise_id = $1 AND (c.project_id IS NOT NULL OR ({class}))
         ORDER BY m.group_no NULLS LAST, lower(coalesce(nullif(btrim(i.display_name), ''), a.account_id)), a.account_id", copies = copies("a.account_id"), class = of_the_class("$2")), &[&id, &seats::exempt()]).await?;
    Ok(rows.iter().map(|row| Copy {
        student: Student {
            account: row.get(0), name: row.get(1), project: row.get(2), handed_in: row.get(3), changed: row.get(4),
            found: row.get::<_, Option<serde_json::Value>>(7).and_then(|kept| serde_json::from_value(kept).ok()),
            group: row.get::<_, Option<i32>>(8).map(|n| n as u32), saves: row.get(9), last: row.get(10),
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
        if !matches!(change, Change::Start { .. } | Change::HandIn { .. }) { authorize_admin(&tx, account, true).await?; }
        let mut whose = None;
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
            Change::Way { id, way } => { whose = Some(*id); (choose_way(&tx, *id, *way).await?, None) }
            Change::Group { id, account: who, group } => { whose = Some(*id); (put_into(&tx, account, *id, who, *group).await?, None) }
            Change::Mix { id, size } => { whose = Some(*id); (mix(&tx, *id, *size).await?, None) }
            Change::Links { account: who, on } => (let_send(&tx, who.as_deref(), *on).await?, None),
            Change::OwnProjects { on } => {
                if !class::on() { return Err(invalid("This is for the server of a class.")); }
                class::allow_own_projects(&tx, *on).await?;
                (if *on { "The students can make projects of their own now." } else { "The students work on the exercises you put up." }.into(), None)
            }
        };
        let exercises = read(&tx, account).await?;
        let groups = match whose { Some(id) => Some(groups(&tx, id).await?), None => None };
        tx.commit().await?;
        // Whoever left a group is out of its live view at once, not at the next look.
        if self.live.busy() && !matches!(change, Change::Start { .. } | Change::HandIn { .. }) { self.live_access().await?; }
        Ok(Changed { exercises, message, project, groups })
    }

    /// Who works with whom on an exercise, for the teacher.
    pub(crate) async fn exercise_groups(&self, account: &Account, id: i64) -> Result<Groups, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, account, false).await?;
        let groups = groups(&tx, id).await?;
        tx.commit().await?;
        Ok(groups)
    }

    /// Who did what in the copy `project` of an exercise, the newest first. Versions that one person saved one after the other are one line.
    pub(crate) async fn exercise_work(&self, account: &Account, id: i64, project: &str) -> Result<Work, Failure> {
        let started = Instant::now();
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, account, false).await?;
        tx.query_opt("SELECT 1 FROM sam_exercise_copies WHERE exercise_id = $1 AND project_id = $2 UNION ALL SELECT 1 FROM sam_group_copies WHERE exercise_id = $1 AND project_id = $2", &[&id, &project]).await?.ok_or_else(gone)?;
        let rows = tx.query(&format!(
            "SELECT r.revision, coalesce(r.editor_account_id, ''), coalesce(nullif(btrim(i.display_name), ''), CASE WHEN g.kind IS NOT NULL THEN i.email END, r.editor_account_id, ''), to_char(r.saved_at AT TIME ZONE 'UTC', {TIME})
             FROM sam_project_revisions r LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id LEFT JOIN sam_guests g ON g.account_id = r.editor_account_id
             WHERE r.project_id = $1 ORDER BY r.revision"), &[&project]).await?;
        tx.commit().await?;
        drop(client);
        // The first version is the copy as it was made. A line goes from the version before it to its last one.
        let mut lines: Vec<(i64, i64, Did)> = Vec::new();
        let mut before = rows.first().map_or(0, |row| row.get(0));
        for row in rows.iter().skip(1) {
            let (revision, by, at): (i64, String, String) = (row.get(0), row.get(1), row.get(3));
            match lines.last_mut() {
                Some((_, last, did)) if did.account == by => { *last = revision; did.at = at; did.saves += 1; }
                _ => lines.push((before, revision, Did { account: by, name: row.get(2), at, saves: 1, changes: 0, rows: Vec::new() })),
            }
            before = revision;
        }
        let (mut did, mut waiting) = (Vec::new(), 0);
        for (since, last, mut line) in lines.into_iter().rev().take(MOST_DID) {
            let kept = match self.kept_changes(project, since, last).await? {
                Some(kept) => Some(kept),
                None if started.elapsed() > LONG_ENOUGH => None,
                None => Some(self.work_out_changes(project, since, last).await?),
            };
            match kept {
                Some(changed) => { line.changes = changed.total + changed.parts.len(); line.rows = changed.rows.into_iter().take(MOST_DID_ROWS).collect(); did.push(line); }
                None => waiting += 1,
            }
        }
        Ok(Work { project: project.to_owned(), did, waiting })
    }

    /// Everybody of the class with what they handed in, compared with the answer as it is now.
    pub(crate) async fn exercise_results(&self, account: &Account, id: i64) -> Result<Results, Failure> {
        let started = Instant::now();
        let mut client = self.pool().get().await?;
        let tx = client.build_transaction().isolation_level(IsolationLevel::RepeatableRead).read_only(true).start().await?;
        authorize_admin(&tx, account, false).await?;
        let exercise = read(&tx, account).await?.exercises.into_iter().find(|exercise| exercise.id == id).ok_or_else(gone)?;
        let answer = match exercise.teaching.as_ref().and_then(|t| t.answer.as_deref()) { Some(answer) => Some((answer.to_owned(), head(&tx, answer).await?)), None => None };
        let mut copies = everybody(&tx, id).await?;
        tx.commit().await?;
        drop(client);
        let (named, answer) = match answer { Some((id, (revision, state))) => (format!("{id}@{revision}"), Some(Arc::new(state))), None => (String::new(), None) };
        let answer_finish = answer.as_deref().and_then(exercises::finish);
        let mut waiting = 0;
        // The people of a group handed in one and the same.
        let mut same: BTreeMap<String, Option<Found>> = BTreeMap::new();
        for copy in &mut copies {
            let (Some(project), Some(revision)) = (&copy.student.project, copy.revision) else { copy.student.found = None; continue };
            let with = format!("{FORMAT}/{revision}/{named}");
            if copy.student.found.is_some() && copy.compared_with.as_deref() == Some(with.as_str()) { continue; }
            copy.student.found = None;
            if let Some(found) = same.get(project) { copy.student.found.clone_from(found); continue; }
            if started.elapsed() > LONG_ENOUGH { waiting += 1; same.insert(project.clone(), None); continue; }
            copy.student.found = Some(self.work_out(id, project, revision, &with, answer.clone()).await?);
            same.insert(project.clone(), copy.student.found.clone());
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
        for table in ["sam_exercise_copies", "sam_group_copies"] {
            client.execute(&format!("UPDATE {table} SET compared_with = $3, compared = $4 WHERE exercise_id = $1 AND project_id = $2 AND handed_in_revision = $5"),
                &[&id, &project, &with, &serde_json::to_value(&found)?, &revision]).await?;
        }
        Ok(found)
    }
}
