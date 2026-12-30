//! Live projects: who has a project open, where they are in it, and every saved change, sent to
//! everybody there as it happens.
//!
//! An app opens `GET /api/v1/projects/{id}/live` and keeps it open: a plain streamed answer (`text/event-stream`), so it
//! works through office proxies, with the sign-in and the access checks of every other route. Its person's moves go up in
//! small `POST`s to the same address. Nothing here is saved: a room lives in this server's memory while somebody is in it.
//!
//! Changes are told from the database, not by the code that saves: after any request that wrote something, and every few
//! seconds for the server's own jobs, the head revision of each open project is compared with the last one told. So no way
//! to save a project, an agent's or a later one, can be forgotten here.
use crate::{api, authz::{Need, Privilege, authorize_project}, error::Failure, store::{Account, Store}};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, MatchedPath, Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use sam_domain::live::{COLOURS, Change, Event, MAX_PEOPLE, MAX_PLACE_BYTES, Move, Person, Place, Talk};
use std::{collections::{BTreeMap, BTreeSet, HashMap}, convert::Infallible, sync::{Arc, Mutex, MutexGuard}, time::Duration};
use tokio::sync::mpsc;

/// A quiet line this often keeps proxies from closing the answer and shows the server a connection that has died.
const HEARTBEAT: Duration = Duration::from_secs(15);
/// Lines a slow connection may be behind before it is ended; its app then connects again and starts from what is true now.
const BEHIND: usize = 256;
/// How often the server looks for changes its own jobs made; every third time also for access that was taken away.
const TICK: Duration = Duration::from_secs(5);

struct Seat {
    person: Person,
    digest: [u8; 32],
    profile: String,
    access: String,
    /// May see everything, so also what others are typing (it could be a cost).
    full: bool,
    /// Not on the team, so they see people's names and not the names of their accounts.
    guest: bool,
    /// May read what people write to each other about the activities.
    comments: bool,
    out: mpsc::Sender<Arc<str>>,
}

#[derive(Default)]
struct Room {
    revision: i64,
    people: BTreeMap<u64, Seat>,
    /// The colour each account had last in here, while anybody is here: who loses the connection for a moment comes back in it.
    colours: BTreeMap<String, u8>,
}

#[derive(Default)]
struct Inner {
    last_id: u64,
    closed: bool,
    rooms: HashMap<String, Room>,
}

#[derive(Default)]
pub(crate) struct Hub(Mutex<Inner>);

/// What a person who comes in brings with them.
struct Arrival {
    account: String,
    name: String,
    profile: String,
    access: String,
    can_edit: bool,
    full: bool,
    guest: bool,
    comments: bool,
    /// Whoever opened the project's link: they share one account and one name.
    link: bool,
    digest: [u8; 32],
    revision: i64,
}

fn line(event: &Event) -> Arc<str> { serde_json::to_string(event).unwrap_or_default().into() }

impl Room {
    /// Sends one line to everybody `to` picks and ends the connections that are too far behind to take it.
    fn tell(&mut self, event: &Event, to: impl Fn(u64, &Seat) -> bool) {
        let text = line(event);
        self.people.retain(|id, seat| !to(*id, seat) || seat.out.try_send(text.clone()).is_ok());
    }

    fn tell_who_is_here(&mut self) {
        let people: Vec<Person> = self.people.values().map(|seat| seat.person.clone()).collect();
        let quiet: Vec<Person> = people.iter().cloned().map(|mut p| { p.place.typing = None; p }).collect();
        let revision = self.revision;
        self.people.retain(|id, seat| {
            let mut people = if seat.full { people.clone() } else { quiet.clone() };
            if seat.guest { people.iter_mut().filter(|p| p.id != *id).for_each(|p| p.account.clear()); }
            seat.out.try_send(line(&Event::Here { you: *id, revision, people, access: seat.access.clone() })).is_ok()
        });
    }
}

impl Hub {
    fn inner(&self) -> MutexGuard<'_, Inner> { self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) }

    pub(crate) fn busy(&self) -> bool { !self.inner().rooms.is_empty() }

    /// Whether more than one connection has the project open now.
    pub(crate) fn shared(&self, project: &str) -> bool { self.inner().rooms.get(project).is_some_and(|room| room.people.len() > 1) }

    /// Who has the project open now, each name once, for the list of projects.
    pub(crate) fn names(&self, project: &str) -> Vec<String> {
        let inner = self.inner();
        let mut names: Vec<String> = inner.rooms.get(project).into_iter().flat_map(|room| room.people.values().map(|seat| seat.person.name.clone())).collect();
        names.sort_by_key(|name| name.to_lowercase());
        names.dedup();
        names
    }

    /// Who is in any of these projects and where, but never what they are typing.
    pub(crate) fn here(&self, projects: &[String]) -> Vec<crate::right_now::Here> {
        let inner = self.inner();
        projects.iter().filter_map(|id| inner.rooms.get(id).map(|room| (id, room))).flat_map(|(id, room)| room.people.values().map(|seat| crate::right_now::Here {
            project: id.clone(), name: seat.person.name.clone(), edit: seat.person.can_edit, page: seat.person.place.page.clone(), activity: seat.person.place.activity.clone(),
        })).collect()
    }

    fn enter(&self, project: &str, who: Arrival) -> Result<(u64, mpsc::Receiver<Arc<str>>), Failure> {
        let mut inner = self.inner();
        if inner.closed { return Err(Failure::Invalid("The SAM server is stopping. Try again in a moment.".into())); }
        if inner.rooms.get(project).is_some_and(|room| room.people.len() >= MAX_PEOPLE) {
            return Err(Failure::Invalid(format!("{MAX_PEOPLE} people have this project open already, which is the most at one time.")));
        }
        inner.last_id += 1;
        let id = inner.last_id;
        let room = inner.rooms.entry(project.to_owned()).or_default();
        room.revision = room.revision.max(who.revision);
        // Whoever opened the link has no account to know them by again.
        let known = |seat: &Seat| !who.link && seat.person.account == who.account;
        let taken: BTreeSet<u8> = room.people.values().filter(|seat| !known(seat)).map(|seat| seat.person.colour).collect();
        let free = |c: &u8| !taken.contains(c);
        let colour = room.colours.get(&who.account).copied().filter(|c| !who.link && free(c))
            // Not the colour of somebody who may come back, as long as there is another.
.or_else(|| (0..COLOURS).find(|c| free(c) && !room.colours.values().any(|had| had == c)))
.or_else(|| (0..COLOURS).find(free)).unwrap_or((id % u64::from(COLOURS)) as u8);
        if !who.link { room.colours.insert(who.account.clone(), colour); }
        let (out, lines) = mpsc::channel(BEHIND);
        // Several people who opened the link are "Guest", "Guest 2" and so on. One person's two windows keep one name.
        let (mut name, mut n) = (who.name.clone(), 1);
        while who.link && room.people.values().any(|seat| seat.person.name == name) {
            n += 1;
            name = format!("{} {n}", who.name);
        }
        let person = Person { id, account: who.account, name, colour, can_edit: who.can_edit, place: Place::default() };
        room.people.insert(id, Seat { person, digest: who.digest, profile: who.profile, access: who.access, full: who.full, guest: who.guest, comments: who.comments, out });
        room.tell_who_is_here();
        Ok((id, lines))
    }

    fn leave(&self, project: &str, id: u64) {
        let mut inner = self.inner();
        let Some(room) = inner.rooms.get_mut(project) else { return };
        room.people.remove(&id);
        room.tell_who_is_here();
        if room.people.is_empty() { inner.rooms.remove(project); }
    }

    /// Moves a person; `false` when this connection is not (any longer) in the project.
    fn moved(&self, project: &str, digest: &[u8; 32], to: Move) -> bool {
        let mut inner = self.inner();
        let Some(room) = inner.rooms.get_mut(project) else { return false };
        let Some(seat) = room.people.get_mut(&to.id).filter(|seat| seat.digest == *digest) else { return false };
        if seat.person.place == to.place { return true; }
        seat.person.place = to.place.clone();
        let mut quiet = to.place.clone();
        quiet.typing = None;
        room.tell(&Event::Moved { id: to.id, place: to.place }, |id, seat| id != to.id && seat.full);
        room.tell(&Event::Moved { id: to.id, place: quiet }, |id, seat| id != to.id && !seat.full);
        true
    }

    fn revisions(&self) -> BTreeMap<String, i64> { self.inner().rooms.iter().map(|(id, room)| (id.clone(), room.revision)).collect() }

    fn changed(&self, project: &str, change: Change) {
        if let Some(room) = self.inner().rooms.get_mut(project).filter(|room| change.revision > room.revision) {
            room.revision = change.revision;
            let outside = Change { account: None, ..change.clone() };
            room.tell(&Event::Changed(change), |_, seat| !seat.guest);
            room.tell(&Event::Changed(outside), |_, seat| seat.guest);
        }
    }

    /// A comment by `account`, or a new owner when there is no `name`, for everybody here who may read them.
    pub(crate) fn talked(&self, project: &str, activity: &str, account: &str, name: Option<String>) {
        let mut inner = self.inner();
        let Some(room) = inner.rooms.get_mut(project) else { return };
        for you in [true, false] {
            let talk = Talk { activity: activity.to_owned(), name: name.clone(), you };
            room.tell(&Event::Talked(talk), |_, seat| seat.comments && (seat.person.account == account) == you);
        }
    }

    /// Ends the connections `which` picks. With no reason their apps connect again, and get what is true then.
    fn end(&self, reason: Option<&str>, which: impl Fn(&str, &[u8; 32], &str) -> bool) {
        let mut inner = self.inner();
        for (project, room) in &mut inner.rooms {
            let before = room.people.len();
            room.people.retain(|_, seat| {
                let out = which(project, &seat.digest, &seat.profile);
                if let (true, Some(reason)) = (out, reason) { let _ = seat.out.try_send(line(&Event::Ended { reason: reason.into() })); }
                !out
            });
            if room.people.len() != before { room.tell_who_is_here(); }
        }
        inner.rooms.retain(|_, room| !room.people.is_empty());
    }

    /// Before the server stops: an open answer would otherwise keep it waiting.
    pub(crate) fn close(&self) {
        let mut inner = self.inner();
        inner.closed = true;
        inner.rooms.clear();
    }

    fn seats(&self) -> Vec<(String, [u8; 32])> {
        self.inner().rooms.iter().flat_map(|(id, room)| room.people.values().map(|seat| (id.clone(), seat.digest))).collect()
    }
}

/// Takes the person out when their connection ends, however it ends.
struct Presence { hub: Arc<Hub>, project: String, id: u64 }
impl Drop for Presence {
    fn drop(&mut self) { self.hub.leave(&self.project, self.id); }
}

impl Store {
    /// Tells the open projects about saves nobody has told them of yet.
    pub(crate) async fn live_changes(&self) -> Result<(), Failure> {
        let open = self.live.revisions();
        if open.is_empty() { return Ok(()); }
        let ids: Vec<&str> = open.keys().map(String::as_str).collect();
        let client = self.pool().get().await?;
        let rows = client.query(
            "SELECT p.project_id, p.head_revision, r.editor_account_id, i.display_name, r.via_app
             FROM sam_projects p JOIN sam_project_revisions r ON r.project_id = p.project_id AND r.revision = p.head_revision
             LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id
             WHERE p.project_id = ANY($1)", &[&ids]).await?;
        for row in &rows {
            let account: Option<String> = row.get(2);
            let name = row.get::<_, Option<String>>(3).filter(|name| !name.trim().is_empty()).or_else(|| account.clone());
            self.live.changed(row.get(0), Change { revision: row.get(1), account, name, app: row.get(4) });
        }
        let there: BTreeSet<&str> = rows.iter().map(|row| row.get(0)).collect();
        if there.len() < open.len() {
            self.live.end(Some("This project was deleted or got a new ID."), |project, _, _| open.contains_key(project) && !there.contains(project));
        }
        Ok(())
    }

    /// Ends the connections of people who were signed out or lost the project, and lets those whose role changed connect again.
    pub(crate) async fn live_access(&self) -> Result<(), Failure> {
        let seats = self.live.seats();
        if seats.is_empty() { return Ok(()); }
        let (projects, digests): (Vec<&str>, Vec<&[u8]>) = seats.iter().map(|(project, digest)| (project.as_str(), digest.as_slice())).unzip();
        let client = self.pool().get().await?;
        let rows = client.query(
            "SELECT a.token_digest, m.project_id, m.profile FROM sam_active_credentials a
             JOIN sam_project_memberships m ON m.account_id = a.account_id
             WHERE a.token_digest = ANY($1) AND m.project_id = ANY($2)", &[&digests, &projects]).await?;
        let held: HashMap<(String, Vec<u8>), String> = rows.iter().map(|row| ((row.get(1), row.get(0)), row.get(2))).collect();
        let role = |project: &str, digest: &[u8; 32]| held.get(&(project.to_owned(), digest.to_vec()));
        self.live.end(Some("You can no longer open this project."), |project, digest, _| role(project, digest).is_none());
        self.live.end(None, |project, digest, profile| role(project, digest).is_some_and(|now| now != profile));
        Ok(())
    }

    async fn arrival(&self, account: &Account, project: &str) -> Result<Arrival, Failure> {
        let mut client = self.pool().get().await?;
        let tx = client.transaction().await?;
        let held = authorize_project(&tx, account, project, Privilege::View, false).await?;
        let row = tx.query_one(
            "SELECT p.head_revision, (SELECT display_name FROM sam_account_info WHERE account_id = $2) FROM sam_projects p WHERE p.project_id = $1",
            &[&project, &account.id]).await?;
        tx.commit().await?;
        let name = row.get::<_, Option<String>>(1).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| account.id.clone());
        // The same rule as discussions.rs: the team reads the comments, and a guest who may write them.
        let comments = account.guest.is_none() || held.require_item(sam_domain::privileges::AccessItem::PostComments, "").is_ok();
        Ok(Arrival {
            account: account.id.clone(), name, can_edit: held.has(Privilege::EditActivities), full: held.visibility().is_full(),
            guest: account.guest.is_some(), comments, link: account.guest == Some(crate::sharing::Guest::Link),
            access: held.access_header(), profile: held.profile, digest: account.token_digest, revision: row.get(0),
        })
    }
}

/// Looks after the open projects until the server stops.
pub(crate) async fn watch(store: Store) {
    for turn in 1u64.. {
        tokio::time::sleep(TICK).await;
        store.answers.tidy(&store.live);
        store.steps.tidy(&store.live);
        if !store.live.busy() { continue; }
        let looked = if turn.is_multiple_of(3) { store.live_access().await } else { Ok(()) };
        if let Err(error) = looked.and(store.live_changes().await) { crate::logging::line(&format!("Live projects: {error}")); }
    }
}

/// After a request that wrote something: the open projects hear about it at once.
pub(crate) async fn tell_changes(State(store): State<Store>, request: Request, next: Next) -> Response {
    store.answers.asked();
    let reads = matches!(*request.method(), Method::GET | Method::HEAD);
    let response = next.run(request).await;
    if !reads && response.status().is_success() && store.live.busy() {
        tokio::spawn(async move {
            if let Err(error) = store.live_changes().await { crate::logging::line(&format!("Live projects: {error}")); }
        });
    }
    response
}

/// Beside the other routes, not under their layers: those hold a whole answer back, or give a request one of two places.
pub(crate) fn router(store: Store) -> Router {
    Router::new()
.route("/api/v1/projects/{id}/live", get(open).post(place))
.layer(DefaultBodyLimit::max(MAX_PLACE_BYTES))
.with_state(store)
}

async fn open(State(store): State<Store>, account: Account, Path(project): Path<String>, path: MatchedPath, headers: HeaderMap) -> Result<Response, Failure> {
    // An agent's own token opens no live view; what an agent saves is told like any other save.
    crate::agents::check_api(&store, account.token_digest, Some(&path), &Method::GET, &headers).await?;
    debug_assert_eq!(account.need, Need::Project(Privilege::View));
    let arrival = store.arrival(&account, &project).await?;
    let (id, lines) = store.live.enter(&project, arrival)?;
    let presence = Presence { hub: store.live.clone(), project, id };
    let body = futures_util::stream::unfold((lines, presence), |(mut lines, presence)| async move {
        let text = match tokio::time::timeout(HEARTBEAT, lines.recv()).await {
            Ok(Some(text)) => Bytes::from(format!("data: {text}\n\n")),
            Ok(None) => return None,
            Err(_) => Bytes::from_static(b":\n\n"),
        };
        Some((Ok::<_, Infallible>(text), (lines, presence)))
    });
    let mut response = Body::from_stream(body).into_response();
    let head = response.headers_mut();
    head.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    head.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    // Proxies that keep answers back until they are whole (nginx) send this one on as it comes.
    head.insert("x-accel-buffering", HeaderValue::from_static("no"));
    Ok(response)
}

/// A person's new place. The open connection was checked when it was made and is checked again while it lasts, so this
/// only has to come from the same sign-in; it reads nothing from the database.
async fn place(State(store): State<Store>, Path(project): Path<String>, headers: HeaderMap, body: Bytes) -> Result<Response, Failure> {
    let digest = api::credential(&headers).ok_or(Failure::Unauthorized)?;
    let to: Move = serde_json::from_slice(&body).map_err(|_| Failure::Invalid("This is not a place in a live project.".into()))?;
    to.place.check().map_err(Failure::Invalid)?;
    if !store.live.moved(&project, &digest, to) { return Err(Failure::NotFound); }
    Ok((StatusCode::NO_CONTENT, [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))]).into_response())
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
