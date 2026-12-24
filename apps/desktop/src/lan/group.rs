use super::{App, Checkpoint, Client, Lan, RequestError, session_for};
use eframe::egui;
use sam_commands::{
    Session,
    lan::{GroupLevelingReview, GroupProject, PreviewCommit, preview_identity},
    leveling_group::OptionsRequest,
    project_group::{self, ExpectedProject, Request, SavedOptions, SavedProject, SharedOptionsRequest},
};
use sam_domain::leveling::GroupLevelingRequest;
use std::collections::BTreeMap;

pub(super) struct Group {
    origin: String,
    ids: Vec<String>,
    client: Client,
    saved: Vec<GroupProject>,
    preview: Option<PreviewCommit<Request>>,
    refresh_required: bool,
}

pub(super) enum Reply {
    Open {
        original: Checkpoint,
        result: Result<Group, String>,
    },
    Refresh(Result<Vec<GroupProject>, RequestError>),
    Commit(Result<(Vec<SavedProject>, Result<Vec<GroupProject>, RequestError>), RequestError>),
    Options {
        choice: SavedOptions,
        expected: Vec<ExpectedProject>,
        result: Result<(Vec<SavedProject>, Result<Vec<GroupProject>, RequestError>), RequestError>,
    },
    LevelPreview(Result<GroupLevelingReview, RequestError>),
    LevelWrite {
        accepted: bool,
        expected: Vec<ExpectedProject>,
        result: Result<(Vec<ExpectedProject>, Result<Vec<GroupProject>, RequestError>), RequestError>,
    },
}

impl Group {
    fn editable(&self) -> bool {
        !self.refresh_required && self.saved.iter().all(|member| member.editable)
    }

    pub(super) fn baseline_target(&self, id: &str) -> Option<(&Client, i64, &[String])> {
        if self.refresh_required || self.preview.is_some() {
            return None;
        }
        let member = self.saved.iter().find(|member| {
            member.editable && member.project.state.document.input.project.id == id
        })?;
        Some((&self.client, member.project.revision, &self.ids))
    }

    fn sessions(ids: &[String], saved: &[GroupProject]) -> Result<BTreeMap<String, Session>, String> {
        if ids.len() != saved.len() {
            return Err("The server returned a different project group than expected.".into());
        }
        ids.iter().zip(saved).map(|(id, member)| {
            // The server checked each project's dates before it sent them, and does not say here whether this person sees
            // everything in them. Without that the check cannot be made again.
            Ok((id.clone(), session_for(id, &member.project, true).or_else(|_| session_for(id, &member.project, false))?))
        }).collect()
    }
}

impl Lan {
    pub(crate) fn baseline_match_mode(&self) -> Option<sam_domain::baselines::MatchMode> {
        self.remote.as_ref().map(|remote| remote.baseline_match)
.or_else(|| self.group.as_ref().and_then(|group| group.saved.first()).map(|member| member.baseline_match))
    }

    pub(crate) fn set_baseline_match_mode(&mut self, mode: sam_domain::baselines::MatchMode) {
        if let Some(remote) = &mut self.remote { remote.baseline_match = mode; }
        if let Some(group) = &mut self.group {
            for member in &mut group.saved { member.baseline_match = mode; }
        }
    }

    pub(crate) fn group_active(&self) -> bool {
        self.group.is_some()
    }

    pub(crate) fn group_editable(&self) -> bool {
        !self.busy() && self.group.as_ref().is_some_and(Group::editable)
    }

    pub(crate) fn group_dirty(&self) -> bool {
        self.group.as_ref().is_some_and(|group| group.preview.is_some())
    }

    pub(super) fn group_target(&self) -> Option<(String, String)> {
        self.group.as_ref().map(|group| (group.origin.clone(), group.ids.join("\n")))
    }

    pub(crate) fn group_settings(&self, id: &str) -> Option<&sam_domain::schedule::ScheduleSettings> {
        let group = self.group.as_ref()?;
        let index = group.ids.iter().position(|member| member == id)?;
        Some(&group.saved[index].project.state.document.settings)
    }

    pub(super) fn group_description(&self) -> String {
        let group = self.group.as_ref().expect("shared group open");
        let access = if group.refresh_required { "Refresh required" }
            else if group.editable() { "Editor" } else { "Read-only" };
        format!("Shared project group · {access} · {} projects", group.ids.len())
    }

    pub(super) fn invalidate_group_preview(&mut self) {
        if let Some(group) = &mut self.group {
            group.refresh_required = true;
        }
    }
}

impl App {
    /// Shared options-only save: publishes the source's options (or the defaults) to every member
    /// together, calculates nothing and leaves every result as it was.
    pub(crate) fn preview_shared_group_options(
        &self, source: &str, choice: SavedOptions,
) -> Result<project_group::OptionsPreview, String> {
        self.level_group_client()?;
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let mut sessions = Group::sessions(&group.ids, &group.saved)?;
        project_group::preview_options(&sessions.values_mut().collect::<Vec<_>>(), source, choice)
    }

    pub(crate) fn start_group_options(
        &mut self, ctx: &egui::Context, source: &str, choice: SavedOptions, preview_sha256: String,
) -> Result<(), String> {
        let (client, ids) = self.level_group_client()?;
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let expected: Vec<_> = group.ids.iter().zip(&group.saved).map(|(id, member)| ExpectedProject {
            id: id.clone(), revision: member.project.revision,
        }).collect();
        let request = SharedOptionsRequest { projects: expected.clone(), options_from: source.into(), choice };
        self.open_projects.options_from = source.into();
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::Options {
            choice,
            expected,
            result: match crate::jobs::wait!(client.save_group_options(&PreviewCommit { request, preview_sha256 })) {
                Ok(saved) => Ok((saved, crate::jobs::wait!(client.open_group(ids)))),
                Err(error) => Err(error),
            },
        }) }))
    }

    pub(crate) fn start_group_level_options(&mut self, ctx: &egui::Context, request: OptionsRequest) -> Result<(), String> {
        let (client, ids) = self.level_group_client()?;
        let expected = request.projects.clone();
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::LevelWrite {
            accepted: false,
            expected,
            result: match crate::jobs::wait!(client.save_group_leveling_options(&request)) {
                Ok(saved) => Ok((saved.projects, crate::jobs::wait!(client.open_group(ids)))),
                Err(error) => Err(error),
            },
        }) }))
    }

    pub(crate) fn start_group_level_preview(&mut self, ctx: &egui::Context, request: GroupLevelingRequest) -> Result<(), String> {
        let (client, _) = self.level_group_client()?;
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::LevelPreview(
            crate::jobs::wait!(client.preview_group_leveling(&request)),
)) }))
    }

    pub(crate) fn start_group_level_accept(
        &mut self, ctx: &egui::Context, request: PreviewCommit<GroupLevelingRequest>,
) -> Result<(), String> {
        let (client, ids) = self.level_group_client()?;
        let expected = request.request.projects.iter().map(|member| ExpectedProject {
            id: member.project_id.clone(),
            revision: member.revision,
        }).collect();
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::LevelWrite {
            accepted: true,
            expected,
            result: match crate::jobs::wait!(client.accept_group_leveling(&request)) {
                Ok(saved) => {
                    let receipt = saved.into_iter().map(|member| ExpectedProject { id: member.id, revision: member.revision }).collect();
                    Ok((receipt, crate::jobs::wait!(client.open_group(ids))))
                }
                Err(error) => Err(error),
            },
        }) }))
    }

    fn level_group_client(&self) -> Result<(Client, Vec<String>), String> {
        if !self.lan.group_editable() || self.lan.group_dirty() {
            return Err("Refresh the group and check saved Editor access before leveling.".into());
        }
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        Ok((group.client.clone(), group.ids.clone()))
    }

    fn level_group_error(&mut self, error: RequestError) -> String {
        let message = if error.status == Some(422) { error.to_string() } else { self.group_error(error) };
        if let Some(crate::dialogs::Dialog::GroupLevel(draft)) = &mut self.dialog {
            draft.discard_preview();
            draft.finish_settings_save(false);
            self.dialog_error = Some(message.clone());
        }
        message
    }

    pub(crate) fn shared_group_options_conflict(&self, source: &str) -> Result<bool, String> {
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let sessions = Group::sessions(&group.ids, &group.saved)?;
        project_group::options_conflict(&sessions.values().collect::<Vec<_>>(), source)
    }

    pub(crate) fn start_shared_group_open(
        &mut self, origin: String, ids: Vec<String>, ctx: &egui::Context,
) -> Result<(), String> {
        if ids.len() < 2 || ids.iter().any(String::is_empty)
            || ids.iter().collect::<std::collections::BTreeSet<_>>().len() != ids.len()
        {
            return Err("Enter at least two distinct project IDs.".into());
        }
        let original = self.open_checkpoint()?;
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::Open {
            original,
            result: crate::jobs::attempt!({
                let client = Client::from_env(&origin)?;
                let saved = crate::sign_in_ui::server_reply(&origin, crate::jobs::wait!(client.open_group(ids.clone())))?;
                Ok(Group { origin, ids, client, saved, preview: None, refresh_required: false })
            }),
        }) }))?;
        self.report(Ok("Opening shared projects…".into()));
        Ok(())
    }

    pub(crate) fn start_group_refresh(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let (client, ids) = (group.client.clone(), group.ids.clone());
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::Refresh(crate::jobs::wait!(client.open_group(ids)))) }))?;
        self.report(Ok("Reading the current shared group…".into()));
        Ok(())
    }

    pub(crate) fn preview_group_schedule(&mut self, source: &str, date: Option<&str>) -> Result<String, String> {
        if !self.lan.group_editable() {
            return Err("Refresh the shared group and check editor access before scheduling.".into());
        }
        let group = self.lan.group.as_mut().ok_or("No shared group is open.")?;
        let mut sessions = Group::sessions(&group.ids, &group.saved)?;
        let request = Request {
            projects: sessions.iter().map(|(id, session)| ExpectedProject {
                id: id.clone(), revision: session.revision(),
            }).collect(),
            options_from: source.into(),
            data_date: date.map(str::to_owned),
        };
        let mut members: Vec<_> = sessions.values_mut().collect();
        project_group::schedule_reviewed(&mut members, source, date)?;
        let preview_sha256 = preview_identity(sessions.values().map(|session| (session.revision(), session.state())))?;
        group.preview = Some(PreviewCommit { request, preview_sha256 });
        let leveled = sessions.values().filter(|s| s.state().accepted_leveling.as_ref().is_some_and(|l| l.proposal.open_group.is_some())).count();
        self.open_projects.options_from = source.into();
        self.show_group_sessions(sessions, None)?;
        Ok(if leveled > 0 {
            format!("Schedule preview ready. Level resources during scheduling placed the group together: {leveled} projects hold the group leveling scenario. F10 commits exactly this previewed result to the shared group.")
        } else {
            "Schedule preview ready. F10 commits the shared group together.".into()
        })
    }

    pub(super) fn start_group_commit(&mut self, ctx: &egui::Context) -> Result<String, String> {
        if !self.lan.group_editable() {
            return Err("Refresh the shared group and check editor access before committing.".into());
        }
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let request = group.preview.clone().ok_or("Run Schedule (F9) before committing the shared group.")?;
        let (client, ids) = (group.client.clone(), group.ids.clone());
        self.lan.start(ctx, crate::jobs::job!(move { super::Reply::Group(Reply::Commit(
            match crate::jobs::wait!(client.commit_group(&request)) {
                Ok(saved) => Ok((saved, crate::jobs::wait!(client.open_group(ids)))),
                Err(error) => Err(error),
            },
)) }))?;
        Ok("Committing the shared project group…".into())
    }

    pub(super) fn discard_group_preview(&mut self) -> Result<(), String> {
        let group = self.lan.group.as_mut().ok_or("No shared group is open.")?;
        let sessions = Group::sessions(&group.ids, &group.saved)?;
        group.preview = None;
        self.show_group_sessions(sessions, None)
    }

    fn show_group_sessions(
        &mut self, mut sessions: BTreeMap<String, Session>, preferred: Option<&str>,
) -> Result<(), String> {
        let group = self.lan.group.as_ref().ok_or("No shared group is open.")?;
        let active = preferred.unwrap_or(&self.selected_project);
        let session = sessions.remove(active)
.or_else(|| group.ids.first().and_then(|first| sessions.remove(first)))
.ok_or("The active shared project is unavailable.")?;
        self.open_projects.other = sessions;
        self.show_local_session(session);
        self.refresh_projects()
    }

    fn group_error(&mut self, error: RequestError) -> String {
        if matches!(error.status, Some(401 | 404)) {
            self.close_denied_project();
            format!("{error} Reopen the group to check access.")
        } else {
            self.lan.invalidate_group_preview();
            format!("{error} Refresh the group before trying again.")
        }
    }

    fn install_group_refresh(&mut self, saved: Vec<GroupProject>) -> Result<(), String> {
        let group = self.lan.group.as_mut().ok_or("No shared group is open.")?;
        let sessions = Group::sessions(&group.ids, &saved)?;
        group.saved = saved;
        group.preview = None;
        group.refresh_required = false;
        self.show_group_sessions(sessions, None)
    }

    pub(super) fn handle_group_reply(&mut self, reply: Reply, ctx: &egui::Context) -> Result<String, String> {
        match reply {
            Reply::Open { original, result } => {
                let group = result?;
                self.check_open_checkpoint(original)?;
                let sessions = Group::sessions(&group.ids, &group.saved)?;
                let first = group.ids[0].clone();
                self.lan.remote = None;
                self.lan.group = Some(group);
                self.open_projects.options_from = first.clone();
                self.show_group_sessions(sessions, Some(&first))?;
                Ok("Shared project group opened.".into())
            }
            Reply::Refresh(result) => {
                let had_preview = self.lan.group_dirty();
                let saved = result.map_err(|error| self.group_error(error))?;
                self.lan.invalidate_group_preview();
                self.install_group_refresh(saved)?;
                if let Some(crate::dialogs::Dialog::GroupLevel(draft)) = &mut self.dialog {
                    draft.discard_preview();
                    self.dialog_error = None;
                }
                Ok(if had_preview {
                    "Shared group refreshed. Run Schedule again to review a new preview."
                } else {
                    "Shared project group refreshed."
                }.into())
            }
            Reply::Commit(result) => {
                let pending = self.pending.take();
                let (receipt, reopened) = result.map_err(|error| self.group_error(error))?;
                self.lan.invalidate_group_preview();
                let preview = self.lan.group.as_mut().and_then(|group| group.preview.take())
.ok_or("The saved group preview is not available. Refresh the group.")?;
                let saved = reopened.map_err(|error| format!("Shared group committed. {}", self.group_error(error)))?;
                let count = receipt.len();
                let revisions: BTreeMap<_, _> = receipt.into_iter().map(|member| (member.id, member.revision)).collect();
                if count != preview.request.projects.len() || revisions.len() != count
                    || preview.request.projects.iter().any(|member| {
                        revisions.get(&member.id).is_none_or(|revision| {
                            *revision != member.revision && Some(*revision) != member.revision.checked_add(1)
                        })
                    })
                    || saved.iter().any(|member| {
                        let id = &member.project.state.document.input.project.id;
                        revisions.get(id).is_none_or(|revision| member.project.revision < *revision)
                    })
                {
                    return Err("The shared group commit receipt could not be confirmed. Refresh before continuing.".into());
                }
                self.install_group_refresh(saved)?;
                if let Some(action) = pending
                    && let Err(error) = self.perform(action, ctx)
                {
                    return Ok(format!("Shared group committed. The next action failed: {error}"));
                }
                Ok("Shared group committed and reopened.".into())
            }
            Reply::Options { choice, expected, result } => {
                let (receipt, reopened) = result.map_err(|error| self.group_error(error))?;
                self.lan.invalidate_group_preview();
                let saved = reopened.map_err(|error| format!("Shared group options saved. {}", self.group_error(error)))?;
                let count = receipt.len();
                let revisions: BTreeMap<_, _> = receipt.into_iter().map(|member| (member.id, member.revision)).collect();
                // A member whose options already agreed keeps its revision; the others move up by one.
                if count != expected.len() || revisions.len() != count
                    || expected.iter().any(|member| {
                        revisions.get(&member.id).is_none_or(|&revision| {
                            revision != member.revision && Some(revision) != member.revision.checked_add(1)
                        })
                    })
                    || saved.iter().any(|member| {
                        let id = &member.project.state.document.input.project.id;
                        revisions.get(id).is_none_or(|revision| member.project.revision < *revision)
                    })
                {
                    return Err("The shared options receipt could not be confirmed. Refresh before continuing.".into());
                }
                self.install_group_refresh(saved)?;
                if let Some(crate::dialogs::Dialog::GroupSchedule(draft)) = &mut self.dialog {
                    draft.options_saved(choice == SavedOptions::Default);
                }
                Ok("Schedule options saved for the shared group. Activity results are unchanged.".into())
            }
            Reply::LevelPreview(result) => {
                let review = result.map_err(|error| self.level_group_error(error))?;
                if let Some(crate::dialogs::Dialog::GroupLevel(draft)) = &mut self.dialog {
                    draft.receive_preview(review);
                    self.dialog_error = None;
                }
                Ok("Shared group Level preview ready.".into())
            }
            Reply::LevelWrite { accepted, expected, result } => {
                let (receipt, reopened) = result.map_err(|error| self.level_group_error(error))?;
                self.lan.invalidate_group_preview();
                let saved = reopened.map_err(|error| format!("Shared group saved. {}", self.level_group_error(error)))?;
                let count = receipt.len();
                let revisions: BTreeMap<_, _> = receipt.into_iter().map(|member| (member.id, member.revision)).collect();
                if count != expected.len() || revisions.len() != count
                    || expected.iter().any(|member| {
                        revisions.get(&member.id).is_none_or(|&revision| {
                            Some(revision) != member.revision.checked_add(1)
                                && (accepted || revision != member.revision)
                        })
                    })
                    || saved.iter().any(|member| {
                        let id = &member.project.state.document.input.project.id;
                        revisions.get(id).is_none_or(|revision| member.project.revision < *revision)
                    })
                {
                    return Err("The shared Level receipt could not be confirmed. Refresh before continuing.".into());
                }
                self.install_group_refresh(saved)?;
                self.dialog_error = None;
                let close = if !accepted {
                    match &mut self.dialog {
                        Some(crate::dialogs::Dialog::GroupLevel(draft)) => draft.finish_settings_save(true),
                        _ => false,
                    }
                } else {
                    false
                };
                if close {
                    self.dialog = None;
                }
                Ok(if accepted { "Shared group Level accepted and reopened." } else { "Shared Level settings saved." }.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Action, dialogs::Dialog, menus::Cmd};
    use std::{env, path::PathBuf};

    #[test]
    #[ignore = "requires a disposable linked TLS/PostgreSQL fixture"]
    fn desktop_shared_group_lifecycle() {
        let origin = env::var("SAM_TEST_GROUP_SERVER").unwrap();
        let path = PathBuf::from(env::var_os("SAM_TEST_GROUP_DB").unwrap());
        let mode = env::var("SAM_TEST_GROUP_MODE").unwrap();
        let ids = vec!["DDPB".to_string(), "DDPA".to_string()];
        let open = Action::OpenSharedGroup { origin: origin.clone(), ids: ids.clone() };
        let client = Client::from_env(&origin).unwrap();
        let mut app = App::new(path);
        let ctx = egui::Context::default();
        let finish = super::super::tests::finish;
        app.request(open.clone(), &ctx);
        finish(&mut app, &ctx);
        if mode == "limited" {
            assert!(app.failure && !app.lan.active() && app.session.is_none());
            assert!(app.message.contains("404"), "{}", app.message);
            return;
        }
        assert!(!app.failure && app.lan.group_active(), "{}", app.message);
        assert_eq!(app.open_group_ids(), ids);
        assert_eq!(app.projects.items.iter().filter(|row| !row.group).count(), 2);
        app.request(Action::Open("DDPA".into()), &ctx);
        assert_eq!(app.session.as_ref().unwrap().document().input.project.id, "DDPA");
        assert_eq!(app.open_projects.other.len(), 1);
        app.run(Cmd::Schedule, &ctx);
        if mode == "viewer" {
            assert!(app.failure && app.dialog.is_none() && !app.lan.group_editable());
            assert!(app.start_shared_commit(&ctx).is_err());
            for member in client.open_group(ids).unwrap() {
                assert_eq!(member.project.revision, 3);
                assert_eq!(member.project.state.document.input.project.data_date, "2025-01-24 08:00");
            }
            return;
        }
        assert!(matches!(app.dialog.take(), Some(Dialog::GroupSchedule(_))));
        app.preview_group_schedule("DDPA", Some("2025-01-22 08:00")).unwrap();
        assert!(app.lan.group_dirty());
        assert!(client.open_group(ids.clone()).unwrap().iter().all(|member| member.project.revision == 1));
        let competing = Request {
            projects: ids.iter().map(|id| ExpectedProject { id: id.clone(), revision: 1 }).collect(),
            options_from: "DDPA".into(),
            data_date: Some("2025-01-23 08:00".into()),
        };
        client.schedule_group(&competing).unwrap();
        app.run(Cmd::Commit, &ctx);
        finish(&mut app, &ctx);
        assert!(app.failure && app.message.contains("409") && app.lan.group_dirty());
        assert!(!app.lan.group_editable());
        app.request(Action::Refresh, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && !app.lan.group_dirty() && app.lan.group_editable());
        assert_eq!(app.session.as_ref().unwrap().revision(), 2);
        assert_eq!(app.session.as_ref().unwrap().document().input.project.data_date, "2025-01-23 08:00");
        assert!(app.start_shared_commit(&ctx).is_err());
        app.preview_group_schedule("DDPA", Some("2025-01-24 08:00")).unwrap();
        app.run(Cmd::Commit, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && !app.lan.group_dirty(), "{}", app.message);
        assert!(app.session.iter().chain(app.open_projects.other.values())
.all(|session| session.revision() == 3
                && session.document().input.project.data_date == "2025-01-24 08:00"));
        app.request(Action::Close, &ctx);
        assert!(!app.lan.active() && app.session.is_none() && app.open_projects.other.is_empty());
        app.request(open, &ctx);
        finish(&mut app, &ctx);
        assert!(!app.failure && app.lan.group_active());
        assert_eq!(app.session.as_ref().unwrap().revision(), 3);
    }
}
