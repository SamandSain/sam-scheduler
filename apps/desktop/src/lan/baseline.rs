use super::{App, Client, Lan, OpenedVisibleProject, RequestError, group};
use crate::dialogs::Dialog;
use eframe::egui;
use sam_commands::{baseline_conversion as conversion, baseline_network, lan::{BaselineEdit, BaselineEditRequest, BaselineRestoreRequest, GroupProject, PreviewCommit, ProjectRead}};

pub(crate) enum Operation {
    Edit(BaselineEdit),
    Reviewed(PreviewCommit<baseline_network::Request>),
    Convert(PreviewCommit<conversion::Request>),
    Restore { baseline_id: String, destination_id: String },
}

pub(super) enum ConversionReply {
    Catalog(Result<Vec<(String, String, i64)>, RequestError>),
    Preview(conversion::Request, Result<conversion::Preview, RequestError>),
}

pub(super) struct Reply {
    id: String,
    mutation: Result<Option<(i64, String)>, RequestError>,
    reopened: Option<Reopened>,
}

enum Reopened {
    Single(Result<OpenedVisibleProject, RequestError>),
    Group(Result<Vec<GroupProject>, RequestError>),
}

impl Reopened {
    fn observed_revision(&self, id: &str) -> Option<i64> {
        match self {
            Self::Single(Ok(opened)) => match &opened.read {
                ProjectRead::Full(project) => Some(project.revision),
                ProjectRead::Scoped(project) => Some(project.revision),
            },
            Self::Group(Ok(members)) => members.iter()
.find(|member| member.project.state.document.input.project.id == id)
.map(|member| member.project.revision),
            _ => None,
        }
    }
}

impl Operation {
    #[cfg_attr(not(target_arch = "wasm32"), maybe_async::must_be_sync)]
    #[cfg_attr(target_arch = "wasm32", maybe_async::must_be_async)]
    async fn save(self, client: &Client, id: &str, expected: i64) -> Result<Option<(i64, String)>, RequestError> {
        let next = expected.checked_add(1);
        match self {
            Self::Convert(approval) => {
                let saved = client.commit_baseline_conversion(id, &approval).await?;
                let count = approval.request.sources.len();
                Ok((next == Some(saved.revision)).then(|| (
                    saved.revision, format!("Converted {count} shared projects to baselines."),
)))
            }
            Self::Reviewed(approval) => {
                if approval.request.expected_revision != expected {
                    return Err(RequestError::new(Some(409), Some(expected), "Shared project changed. Review the baseline changes again."));
                }
                let saved = client.commit_baselines(id, &approval).await?;
                Ok((next == Some(saved.revision) || saved.revision == expected).then(|| (
                    saved.revision, "Saved the shared baseline changes.".to_string(),
)))
            }
            Self::Edit(operation) => {
                let request = BaselineEditRequest { expected_revision: expected, operation };
                let receipt = client.edit_baselines(id, &request).await?;
                let (valid, label) = match request.operation {
                    BaselineEdit::Capture { .. } => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Captured shared baseline",
),
                    BaselineEdit::ImportFromSource => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Imported shared baselines from the source schedule",
),
                    BaselineEdit::Copy { .. } => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Copied shared baseline",
),
                    BaselineEdit::Update { .. } => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Updated shared baseline",
),
                    BaselineEdit::ImportSelected { .. } => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Imported the chosen shared baselines from the source schedule",
),
                    BaselineEdit::Rename { .. } => (
                        next == Some(receipt.revision) && receipt.baseline_id.is_some(),
                        "Renamed shared baseline",
),
                    BaselineEdit::Assign { baseline_id, .. } => (
                        (receipt.revision == expected || next == Some(receipt.revision))
                            && receipt.baseline_id == baseline_id,
                        "Shared baseline assignment saved",
),
                };
                Ok(valid.then(|| (receipt.revision, format!("{label} at revision {}.", receipt.revision))))
            }
            Self::Restore { baseline_id, destination_id } => {
                let request = BaselineRestoreRequest { expected_revision: expected, baseline_id, destination_id };
                let receipt = client.restore_baseline(id, &request).await?;
                let valid = next == Some(receipt.owner_revision)
                    && receipt.restored_revision == 1
                    && receipt.restored_project_id == request.destination_id;
                Ok(valid.then(|| (receipt.owner_revision, format!(
                    "Restored {}. Open it with Open Shared Project.", receipt.restored_project_id
))))
            }
        }
    }
}

impl Lan {
    fn baseline_target(&self, id: &str) -> Option<(&Client, i64, Option<&[String]>)> {
        if self.busy() || self.dirty() {
            return None;
        }
        if let Some(group) = &self.group {
            return group.baseline_target(id).map(|(client, revision, ids)| (client, revision, Some(ids)));
        }
        let remote = self.remote.as_ref()?;
        if remote.id != id || !self.can_edit() {
            return None;
        }
        Some((&remote.client, remote.full().ok()?.revision, None))
    }
}

impl App {
    pub(crate) fn start_conversion_catalog(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let id = &self.session.as_ref().ok_or("No project is open")?.document().input.project.id;
        let client = self.lan.baseline_target(id).ok_or("Refresh the shared project before converting.")?.0.clone();
        self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.project_catalog()).map(|catalog| catalog.projects.into_iter()
.filter(|project| project.editor_grant)
.map(|project| (project.id, project.name, project.revision)).collect());
            super::Reply::BaselineConversion(Box::new(ConversionReply::Catalog(result)))
        }))
    }

    pub(crate) fn start_shared_conversion_preview(&mut self, ctx: &egui::Context, request: conversion::Request) -> Result<(), String> {
        let id = self.session.as_ref().ok_or("No project is open")?.document().input.project.id.clone();
        let (client, _, open_group) = self.lan.baseline_target(&id).ok_or("Refresh the shared project before converting.")?;
        if open_group.is_some_and(|group| group.iter().any(|id| request.sources.contains_key(id))) {
            return Err("Close the selected source projects before converting.".into());
        }
        let client = client.clone();
        self.lan.start(ctx, crate::jobs::job!(move {
            let result = crate::jobs::wait!(client.preview_baseline_conversion(&id, &request));
            super::Reply::BaselineConversion(Box::new(ConversionReply::Preview(request, result)))
        }))
    }

    pub(super) fn handle_conversion_reply(&mut self, reply: ConversionReply) -> Result<String, String> {
        let Some(Dialog::Baselines { draft }) = self.dialog.as_mut() else {
            return Ok("Closed baseline conversion.".into());
        };
        let Some(conversion) = draft.conversion.as_mut() else {
            return Ok("Closed baseline conversion.".into());
        };
        match reply {
            ConversionReply::Catalog(result) => {
                conversion.projects = result.map_err(|error| error.to_string())?;
                Ok("Loaded shared projects for baseline conversion.".into())
            }
            ConversionReply::Preview(request, result) => {
                conversion.preview = Some((request, result.map_err(|error| error.to_string())?));
                Ok("Review the projects selected for conversion.".into())
            }
        }
    }

    pub(crate) fn can_edit_shared_baseline(&self, session: &sam_commands::Session) -> bool {
        !session.dirty() && self.lan.baseline_target(&session.document().input.project.id)
.is_some_and(|(_, revision, _)| revision == session.revision())
    }

    pub(crate) fn start_shared_baseline(&mut self, ctx: &egui::Context, operation: Operation) -> Result<(), String> {
        self.require_modal_drafts_saved()?;
        let session = self.session.as_ref().ok_or("No shared project is open.")?;
        if session.dirty() || self.issue_draft_changed() || self.notebook_draft.has_changes() || self.step_draft.has_changes() {
            return Err("Save or discard unsaved project changes before changing baselines.".into());
        }
        let id = session.document().input.project.id.clone();
        let Some((client, expected, group)) = self.lan.baseline_target(&id)
.filter(|(_, revision, _)| *revision == session.revision()) else {
            return Err("Refresh and check saved Editor access before changing baselines.".into());
        };
        let client = client.clone();
        let group = group.map(<[String]>::to_vec);
        self.lan.start(ctx, crate::jobs::job!(move {
            let mutation = crate::jobs::wait!(operation.save(&client, &id, expected));
            let reopened = if !matches!(&mutation, Err(error) if error.status == Some(422)) {
                Some(match group {
                    Some(ids) => Reopened::Group(crate::jobs::wait!(client.open_group(ids))),
                    None => Reopened::Single(crate::jobs::wait!(client.open_visible(&id))),
                })
            } else {
                None
            };
            super::Reply::Baseline(Box::new(Reply { id, mutation, reopened }))
        }))?;
        self.report(Ok("Saving shared baselines…".into()));
        Ok(())
    }

    pub(super) fn handle_baseline_reply(&mut self, reply: Reply, ctx: &egui::Context) -> Result<String, String> {
        let Reply { id, mutation, reopened } = reply;
        let refreshed = reopened.map(|reopened| {
            if let Some(remote) = &mut self.lan.remote {
                remote.refresh_required = true;
            }
            self.lan.invalidate_group_preview();
            if let Ok(Some((revision, _))) = &mutation
                && reopened.observed_revision(&id).is_some_and(|observed| observed < *revision)
            {
                return Err("The server's copy is older than the change you just saved. Refresh and try again.".into());
            }
            match reopened {
                Reopened::Single(opened) => self.handle_shared_refresh(opened).map(|_| ()),
                Reopened::Group(opened) => self.handle_group_reply(group::Reply::Refresh(opened), ctx).map(|_| ()),
            }
        });
        match mutation {
            Ok(Some((_, message))) => {
                if matches!(self.dialog, Some(Dialog::Baselines { .. } | Dialog::AssignBaselines { .. })) {
                    self.dialog = None;
                }
                self.dialog_error = None;
                Ok(match refreshed {
                    Some(Err(error)) => format!("{message} Refresh before continuing. {error}"),
                    _ => message,
                })
            }
            outcome => {
                let conflict = matches!(&outcome, Err(error) if error.status == Some(409));
                let message = match outcome {
                    Ok(None) => "The shared baseline save receipt could not be confirmed.".to_owned(),
                    Err(error) => error.to_string(),
                    Ok(Some(_)) => unreachable!(),
                };
                let message = match refreshed {
                    Some(Ok(())) => {
                        self.refresh_open_baseline_dialog();
                        if conflict {
                            "The shared project changed (HTTP 409). Saved state refreshed. Review it before trying again.".into()
                        } else {
                            format!("{message} Saved state refreshed. Review it before trying again.")
                        }
                    }
                    Some(Err(error)) => format!("{message} Close this dialog and refresh before retrying. {error}"),
                    None => message,
                };
                if matches!(self.dialog, Some(Dialog::Baselines { .. } | Dialog::AssignBaselines { .. })) {
                    self.dialog_error = Some(message.clone());
                }
                Err(message)
            }
        }
    }
}
