//! Desktop side of the Activity Discussion and the activity owner on a shared project (ACTIVITIES-020 desktop part and
//! ACTIVITIES-021). SAM-only and shared server only: a standalone workspace has no accounts, so it shows no Discussion tab
//! and its Owner and Unread Comments cells stay blank. The server decides every rule; this module asks, shows the answer
//! and shows the server's refusal as it is. See the project documentation.
//!
//! State lives in egui's memory (one `Hub` per window), not in `App`, so the HOT app files stay small. Every server call
//! runs on its own thread; `poll` runs each frame and keeps the project summary (the two column values) fresh.
use crate::lang::{told, tr, trs};
use crate::app::App;
use eframe::egui;
use sam_domain::{
    discussions::{self, MarkRead, NewPost, OwnerRequest, Post},
    layouts::ActivityColumn,
};
use crate::jobs::wait;
use sam_lan_client::{
    Client, RequestError,
    discussion::{DiscussionSummary, DiscussionView, OwnerReceipt, ReadPosition},
};
use std::sync::{Arc, Mutex, MutexGuard};

const FILTERS: [(&str, &str); 3] = [("all", "All"), ("received", "Received"), ("sent", "Sent")];
const SORTS: [(&str, &str); 2] = [("newest", "Newest"), ("oldest", "Oldest")];

#[derive(Clone, Default)]
pub(crate) struct Hub(Arc<Mutex<Inner>>);

#[derive(Clone, PartialEq, Eq)]
struct Key {
    activity: String,
    filter: usize,
    sort: usize,
}

struct Loaded {
    key: Key,
    view: DiscussionView,
    /// The caller's read position when this view was fetched; later comments are shown as new.
    seen_before: i64,
}

#[derive(Default)]
struct Inner {
    /// Bumped whenever the project changes, so an answer to an older project is dropped.
    epoch: u64,
    project: Option<String>,
    client: Option<Client>,
    editor: bool,
    summary: DiscussionSummary,
    summary_busy: bool,
    summary_stale: bool,
    /// Somebody outside the team who may not write comments does not read them either: the server said so.
    refused: bool,
    filter: usize,
    sort: usize,
    loaded: Option<Loaded>,
    failed: Option<(Key, String)>,
    busy: bool,
    reload: bool,
    pending_mark: Option<(String, i64)>,
    /// The caller's own account, known once the caller has posted from this window.
    me: Option<String>,
    draft: String,
    owner_draft: String,
    notice: Option<(bool, String)>,
}

enum Job {
    Summary,
    Detail(Key),
    Post(NewPost),
    Mark(MarkRead),
    Owner(OwnerRequest),
}

enum Outcome {
    Summary(Result<DiscussionSummary, RequestError>),
    Detail(Key, Result<DiscussionView, String>),
    Posted(Result<Post, String>),
    Marked(Result<ReadPosition, String>),
    Owner(Result<OwnerReceipt, String>),
}

impl Hub {
    pub(crate) fn of(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::NULL.with("sam-discussion-hub"), Hub::default).clone())
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Start one server call on its own thread. The result is applied only if the project is unchanged.
    fn start(&self, ctx: &egui::Context, job: Job) {
        let (client, project, epoch) = {
            let mut inner = self.lock();
            let (Some(client), Some(project)) = (inner.client.clone(), inner.project.clone()) else { return };
            match &job {
                Job::Summary => inner.summary_busy = true,
                // What changes while this is read is read once more.
                Job::Detail(_) => (inner.busy, inner.reload) = (true, false),
                Job::Post(_) | Job::Owner(_) => inner.busy = true,
                Job::Mark(_) => {}
            }
            (client, project, inner.epoch)
        };
        let hub = self.clone();
        // The repaint after the job is the job layer's own (it was `ctx.request_repaint` at the end of the thread).
        let _ = crate::jobs::spawn("sam-discussions", ctx, crate::jobs::job!(move {
            let outcome = match job {
                Job::Summary => Outcome::Summary(wait!(client.discussion_summary(&project))),
                Job::Detail(key) => {
                    let result = wait!(client
.read_discussion(&project, &key.activity, FILTERS[key.filter].0, SORTS[key.sort].0))
.map_err(|e| e.to_string());
                    Outcome::Detail(key, result)
                }
                Job::Post(post) => Outcome::Posted(wait!(client.post_comment(&project, &post)).map_err(|e| e.to_string())),
                Job::Mark(mark) => Outcome::Marked(wait!(client.mark_discussion_read(&project, &mark)).map_err(|e| e.to_string())),
                Job::Owner(request) => Outcome::Owner(wait!(client.set_activity_owner(&project, &request)).map_err(|e| e.to_string())),
            };
            let mut inner = hub.lock();
            if inner.epoch == epoch {
                inner.apply(outcome);
            }
            drop(inner);
        }));
    }
}

impl Inner {
    fn fresh(epoch: u64) -> Self {
        Self { epoch, ..Self::default() }
    }

    fn notice(&mut self, error: bool, text: impl Into<String>) {
        self.notice = Some((error, text.into()));
    }

    fn apply(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Summary(Ok(summary)) => {
                self.summary = summary;
                (self.summary_busy, self.refused) = (false, false);
            }
            Outcome::Summary(Err(error)) => {
                self.summary_busy = false;
                self.refused = error.status == Some(403);
                self.notice(true, format!("The Owner and Unread Comments cells could not be read: {error}"));
            }
            Outcome::Detail(key, Ok(view)) => {
                self.busy = false;
                self.failed = None;
                if self.loaded.as_ref().map(|l| &l.key.activity) != Some(&key.activity) {
                    self.owner_draft = view.owner.clone().unwrap_or_default();
                }
                if view.latest_seq > view.last_read_seq {
                    self.pending_mark = Some((key.activity.clone(), view.latest_seq));
                }
                let seen_before = view.last_read_seq;
                self.loaded = Some(Loaded { key, view, seen_before });
            }
            Outcome::Detail(key, Err(error)) => {
                self.busy = false;
                self.failed = Some((key, error));
            }
            Outcome::Posted(Ok(post)) => {
                self.busy = false;
                self.me = Some(post.author);
                self.draft.clear();
                self.reload = true;
                self.summary_stale = true;
                self.notice(false, "Comment posted.");
            }
            Outcome::Posted(Err(error)) => {
                self.busy = false;
                self.notice(true, error);
            }
            Outcome::Marked(Ok(position)) => {
                self.summary_stale = true;
                if let Some(loaded) = self.loaded.as_mut().filter(|l| l.key.activity == position.activity_id) {
                    loaded.view.last_read_seq = position.last_read_seq;
                    if position.last_read_seq >= loaded.view.latest_seq {
                        loaded.view.unread = 0;
                    }
                }
            }
            Outcome::Marked(Err(error)) => self.notice(true, format!("The read position was not saved: {error}")),
            Outcome::Owner(Ok(receipt)) => {
                self.busy = false;
                self.reload = true;
                self.summary_stale = true;
                match receipt.owner {
                    Some(owner) => self.notice(false, format!("Owner of {} is now {owner}.", receipt.activity_id)),
                    None => self.notice(false, format!("Owner of {} cleared.", receipt.activity_id)),
                }
            }
            Outcome::Owner(Err(error)) => {
                // Show the refusal as the server worded it, then read the real owner again.
                self.busy = false;
                self.reload = true;
                self.summary_stale = true;
                self.notice(true, error);
            }
        }
    }
}

/// Whether the open shared project has comments for this person, so that a tab for them is worth its place.
pub(crate) fn readable(app: &App, ctx: &egui::Context) -> bool { app.lan.discussion_target().is_some() && !app.visiting() && !Hub::of(ctx).lock().refused }

/// Somebody commented on this activity or changed its owner, or on any while this app was not told: it is read again.
pub(crate) fn read_again(ctx: &egui::Context, activity: Option<&str>) {
    let hub = Hub::of(ctx);
    let mut inner = hub.lock();
    inner.summary_stale = true;
    if activity.is_none_or(|activity| inner.loaded.as_ref().is_some_and(|loaded| loaded.key.activity == activity)) { inner.reload = true; }
    if activity.is_none_or(|activity| inner.failed.as_ref().is_some_and(|(key, _)| key.activity == activity)) { inner.failed = None; }
}

/// Runs every frame: follows the open shared project and keeps the two column values (owner and unread count) current.
pub(crate) fn poll(app: &App, ctx: &egui::Context) {
    let hub = Hub::of(ctx);
    let target = app.lan.discussion_target();
    let start_summary = {
        let mut inner = hub.lock();
        match target {
            None => {
                if inner.project.is_some() {
                    *inner = Inner::fresh(inner.epoch + 1);
                }
                false
            }
            Some((client, project, editor)) => {
                if inner.project.as_deref() != Some(project.as_str()) {
                    *inner = Inner::fresh(inner.epoch + 1);
                    inner.project = Some(project);
                    inner.summary_stale = true;
                }
                inner.client = Some(client);
                inner.editor = editor;
                let start = inner.summary_stale && !inner.summary_busy;
                if start {
                    inner.summary_stale = false;
                }
                start
            }
        }
    };
    if start_summary {
        hub.start(ctx, Job::Summary);
    }
}

/// The text of the Owner or Unread Comments cell of one activity. Blank without a shared project, for an activity with
/// no owner, and for an activity with nothing unread.
pub(crate) fn column_text(ctx: &egui::Context, column: ActivityColumn, activity: &str) -> String {
    let hub = Hub::of(ctx);
    let inner = hub.lock();
    if inner.project.is_none() {
        return String::new();
    }
    match column {
        ActivityColumn::Owner => inner.summary.owners.get(activity).cloned().unwrap_or_default(),
        ActivityColumn::UnreadComments => inner
.summary
.unread
.get(activity)
.filter(|count| **count > 0)
.map(i64::to_string)
.unwrap_or_default(),
        _ => String::new(),
    }
}

enum Action {
    Load(Key),
    Post(NewPost),
    Owner(OwnerRequest),
    Mark(MarkRead),
    Summary,
}

impl App {
    /// The Discussion detail tab of the selected activity (shared projects only).
    pub fn discussion_details(&self, ui: &mut egui::Ui, activity_id: &str) {
        let Some((_, _, editor)) = self.lan.discussion_target() else {
            ui.label(tr("Discussion is available on a shared SAM server only. A standalone workspace has no accounts, so it keeps no comments and no owner."));
            return;
        };
        let ctx = ui.ctx().clone();
        let hub = Hub::of(&ctx);
        let actions = {
            let mut inner = hub.lock();
            draw(&mut inner, ui, activity_id, editor)
        };
        for action in actions {
            match action {
                Action::Load(key) => hub.start(&ctx, Job::Detail(key)),
                Action::Post(post) => hub.start(&ctx, Job::Post(post)),
                Action::Owner(request) => hub.start(&ctx, Job::Owner(request)),
                Action::Mark(mark) => hub.start(&ctx, Job::Mark(mark)),
                Action::Summary => hub.start(&ctx, Job::Summary),
            }
        }
    }
}

fn draw(inner: &mut Inner, ui: &mut egui::Ui, activity: &str, editor: bool) -> Vec<Action> {
    let mut actions = Vec::new();
    let key = Key { activity: activity.to_owned(), filter: inner.filter, sort: inner.sort };
    let current = inner.loaded.as_ref().is_some_and(|l| l.key == key);
    let failed = inner.failed.as_ref().is_some_and(|(failed, _)| *failed == key);
    if (!current || inner.reload) && !inner.busy && !failed {
        actions.push(Action::Load(key.clone()));
    }
    if let Some((pending, through)) = inner.pending_mark.take() {
        if pending == activity {
            actions.push(Action::Mark(MarkRead { activity_id: pending, through_seq: through }));
        }
    }
    if inner.summary_stale && !inner.summary_busy {
        inner.summary_stale = false;
        actions.push(Action::Summary);
    }

    ui.horizontal_wrapped(|ui| {
        crate::theme::strong(ui, trs(format!("Discussion · {activity}")));
        ui.add_space(crate::layout::SP_SM);
        ui.label(tr("Show"));
        for (i, (_, label)) in FILTERS.iter().enumerate() {
            if ui.add(egui::Button::selectable(inner.filter == i, told(*label))).clicked() {
                inner.filter = i;
            }
        }
        ui.label(tr("Sort"));
        for (i, (_, label)) in SORTS.iter().enumerate() {
            if ui.add(egui::Button::selectable(inner.sort == i, told(*label))).clicked() {
                inner.sort = i;
            }
        }
        if ui.add_enabled(!inner.busy, crate::kit::cmd("Refresh")).clicked() {
            inner.reload = true;
            inner.failed = None;
            inner.summary_stale = true;
        }
    });
    if let Some((error, text)) = &inner.notice {
        if *error {
            ui.colored_label(crate::theme::CRITICAL, told(text));
        } else {
            ui.small(told(text));
        }
    }
    if let Some((_, error)) = inner.failed.as_ref().filter(|(failed, _)| *failed == key) {
        ui.colored_label(crate::theme::CRITICAL, trs(format!("The discussion could not be read: {error}")));
    }

    match inner.loaded.as_ref().filter(|l| l.key.activity == activity) {
        None => {
            if !failed {
                ui.label(tr("Reading the discussion…"));
            }
        }
        Some(loaded) => {
            if loaded.view.can_post {
                let post = NewPost { activity_id: activity.to_owned(), body: inner.draft.clone() }.clean();
                crate::kit::row(ui, |ui| {
                    let rows = inner.draft.lines().count().clamp(1, 4);
                    let wide = (ui.available_width() - 180.).clamp(120., 640.);
                    ui.add(egui::TextEdit::multiline(&mut inner.draft).hint_text(tr("Write a comment")).desired_rows(rows).desired_width(crate::kit::within(ui, wide)));
                    if ui.add_enabled(!inner.busy && post.is_ok(), crate::kit::cmd("Post comment")).clicked() {
                        if let Ok(post) = &post {
                            actions.push(Action::Post(post.clone()));
                        }
                    }
                    let chars = inner.draft.chars().count();
                    if chars > 0 { ui.small(format!("{chars}/{}", discussions::MAX_BODY_CHARS)); }
                });
            } else {
                ui.small(tr("Your profile does not include posting comments (post_comments)."));
            }
            let me = inner.me.as_deref();
            if loaded.view.posts.is_empty() {
                ui.label(if loaded.view.total == 0 { tr("No comments yet.") } else { tr("No comments match this filter.") });
            }
            egui::ScrollArea::vertical().id_salt("discussion-posts").max_height(260.).auto_shrink([false, true]).show(ui, |ui| {
                for post in &loaded.view.posts {
                    crate::kit::row(ui, |ui| {
                        crate::theme::strong(ui, &post.author);
                        ui.small(crate::rate_display::moment(&post.posted_at));
                        if post.seq > loaded.seen_before && me != Some(post.author.as_str()) {
                            ui.colored_label(crate::theme::COPPER_TEXT, tr("New"));
                        }
                    });
                    ui.label(&post.body);
                    crate::kit::rule(ui);
                }
            });
        }
    }

    ui.add_space(crate::layout::SP_SM);
    let view = inner.loaded.as_ref().filter(|l| l.key.activity == activity);
    let owner = view.and_then(|l| l.view.owner.clone());
    let read = view.is_some();
    let mut request = None;
    ui.horizontal_wrapped(|ui| {
        crate::theme::strong(ui, tr("Owner"));
        ui.label(owner.as_deref().unwrap_or(if read { tr("No owner") } else { "…" }));
        if !editor { return; }
        ui.add(egui::TextEdit::singleline(&mut inner.owner_draft).hint_text(tr("Account ID")).desired_width(crate::kit::within(ui, crate::layout::W_MEDIUM)));
        let wanted = inner.owner_draft.trim().to_owned();
        let can_assign = !inner.busy && read && !wanted.is_empty() && owner.as_deref() != Some(wanted.as_str());
        if ui.add_enabled(can_assign, crate::kit::cmd("Assign owner")).clicked() {
            request = Some(OwnerRequest { activity_id: activity.to_owned(), owner: Some(wanted), expected_owner: owner.clone() });
        }
        if ui.add_enabled(!inner.busy && owner.is_some(), crate::kit::cmd("Clear owner")).clicked() {
            request = Some(OwnerRequest { activity_id: activity.to_owned(), owner: None, expected_owner: owner.clone() });
        }
    });
    if !editor { ui.small(tr("Only an Editor account assigns or changes an owner.")); }
    if let Some(request) = request {
        match request.clean() {
            Ok(request) => actions.push(Action::Owner(request)),
            Err(error) => inner.notice(true, error),
        }
    }
    ui.small(tr("Comments and the owner are kept on the shared SAM server. A comment cannot be edited or deleted once posted."));
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(activity: &str, owner: Option<&str>, last_read: i64, latest: i64, unread: i64) -> DiscussionView {
        DiscussionView {
            activity_id: activity.into(),
            posts: vec![],
            total: latest,
            unread,
            last_read_seq: last_read,
            latest_seq: latest,
            owner: owner.map(str::to_owned),
            can_post: true,
        }
    }

    fn key(activity: &str) -> Key {
        Key { activity: activity.into(), filter: 0, sort: 0 }
    }

    #[test]
    fn cells_are_blank_without_a_shared_project_and_show_the_server_summary_with_one() {
        let ctx = egui::Context::default();
        assert_eq!(column_text(&ctx, ActivityColumn::Owner, "A1000"), "");
        let hub = Hub::of(&ctx);
        {
            let mut inner = hub.lock();
            inner.project = Some("p".into());
            inner.summary.owners.insert("A1000".into(), "pat".into());
            inner.summary.unread.insert("A1000".into(), 3);
            inner.summary.unread.insert("A1010".into(), 0);
        }
        assert_eq!(column_text(&ctx, ActivityColumn::Owner, "A1000"), "pat");
        assert_eq!(column_text(&ctx, ActivityColumn::Owner, "A1010"), "");
        assert_eq!(column_text(&ctx, ActivityColumn::UnreadComments, "A1000"), "3");
        assert_eq!(column_text(&ctx, ActivityColumn::UnreadComments, "A1010"), "");
        assert_eq!(column_text(&ctx, ActivityColumn::Status, "A1000"), "");
        hub.lock().project = None;
        assert_eq!(column_text(&ctx, ActivityColumn::Owner, "A1000"), "");
    }

    #[test]
    fn opening_a_discussion_with_unread_comments_asks_to_mark_them_read_and_a_later_post_is_new() {
        let mut inner = Inner::fresh(1);
        inner.busy = true;
        inner.apply(Outcome::Detail(key("A1000"), Ok(view("A1000", Some("pat"), 2, 5, 3))));
        assert!(!inner.busy);
        assert_eq!(inner.pending_mark, Some(("A1000".to_owned(), 5)));
        assert_eq!(inner.owner_draft, "pat");
        assert_eq!(inner.loaded.as_ref().map(|l| l.seen_before), Some(2));
        inner.apply(Outcome::Marked(Ok(ReadPosition { activity_id: "A1000".into(), last_read_seq: 5 })));
        let loaded = inner.loaded.as_ref().unwrap();
        assert_eq!((loaded.view.last_read_seq, loaded.view.unread, loaded.seen_before), (5, 0, 2));
        assert!(inner.summary_stale);
    }

    #[test]
    fn a_posted_comment_clears_the_draft_and_reloads_and_a_refused_owner_change_shows_the_server_wording_and_reloads() {
        let mut inner = Inner::fresh(1);
        inner.draft = "Hello".into();
        inner.busy = true;
        let post = Post { seq: 7, activity_id: "A1000".into(), author: "sam".into(), body: "Hello".into(), posted_at: "2026-11-19T10:00:00Z".into() };
        inner.apply(Outcome::Posted(Ok(post)));
        assert!(inner.draft.is_empty() && inner.reload && !inner.busy);
        assert_eq!(inner.me.as_deref(), Some("sam"));
        inner.reload = false;
        inner.busy = true;
        inner.apply(Outcome::Owner(Err("The owner changed; read it again.".into())));
        assert_eq!(inner.notice, Some((true, "The owner changed; read it again.".to_owned())));
        assert!(inner.reload && inner.summary_stale && !inner.busy);
        inner.apply(Outcome::Owner(Ok(OwnerReceipt { activity_id: "A1000".into(), owner: None })));
        assert_eq!(inner.notice, Some((false, "Owner of A1000 cleared.".to_owned())));
    }

    #[test]
    fn a_comment_of_somebody_else_reads_only_what_it_changed_again() {
        let ctx = egui::Context::default();
        let hub = Hub::of(&ctx);
        hub.lock().apply(Outcome::Detail(key("A1000"), Ok(view("A1000", None, 2, 2, 0))));
        read_again(&ctx, Some("A1010"));
        assert!(!hub.lock().reload && hub.lock().summary_stale, "another activity: the Unread Comments cells only");
        read_again(&ctx, Some("A1000"));
        assert!(hub.lock().reload);
        // One more arrives while the first is being read: the answer on its way may not have it.
        hub.lock().apply(Outcome::Detail(key("A1000"), Ok(view("A1000", None, 2, 3, 1))));
        assert!(hub.lock().reload);
        hub.lock().reload = false;
        hub.lock().apply(Outcome::Detail(key("A1000"), Err("no connection".into())));
        read_again(&ctx, None);
        assert!(hub.lock().reload && hub.lock().failed.is_none(), "back after a lost connection: everything");
    }

    #[test]
    fn a_failed_read_is_remembered_for_that_view_only() {
        let mut inner = Inner::fresh(1);
        inner.apply(Outcome::Detail(key("A1000"), Err("403 forbidden".into())));
        assert_eq!(inner.failed.as_ref().map(|(k, _)| k.activity.as_str()), Some("A1000"));
        inner.apply(Outcome::Detail(key("A1000"), Ok(view("A1000", None, 0, 0, 0))));
        assert!(inner.failed.is_none());
        assert_eq!(inner.owner_draft, "");
    }
}
