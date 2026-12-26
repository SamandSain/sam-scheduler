//! One set of calendars for a company: the calendars of the same name in all projects somebody may open, where they say the same and
//! where not, and putting the right one in the place of the others. Nothing of its own is kept, so no project can fall behind a
//! standard unseen. A change is made like any other: looked at first, with what it does to the finish, then saved as the project's
//! next version by whoever may change that project.
use crate::{api, authz::{self, Privilege}, command_privileges, company_home::{BEGUN, LONG_ENOUGH}, error::Failure, pool, store::{Account, ProjectAccess, Store}};
use sam_commands::{calendars::{Change, Request}, standards::{self, Kept}};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, time::Instant};

#[derive(Debug, Serialize)]
pub(crate) struct Standards { calendars: Vec<Named>, more: bool }

/// All calendars of one name.
#[derive(Debug, Serialize)]
struct Named { name: String, kinds: Vec<Kind> }

/// What some of them say, and in which projects.
#[derive(Debug, Serialize)]
struct Kind { week: [u32; 7], off: Vec<String>, other: Vec<String>, projects: Vec<In> }

#[derive(Debug, Serialize)]
struct In {
    id: String,
    name: String,
    revision: i64,
    used: usize,
    default: bool,
    /// Whoever asks may put another in its place.
    may: bool,
}

/// Puts the calendar `calendar` of the project `from` into this one. Without `commit` it only says what that does.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Use { calendar: String, from: String, revision: i64, #[serde(default)] commit: Option<String> }

#[derive(Debug, Serialize)]
pub(crate) struct Does {
    preview: String,
    saved: bool,
    revision: i64,
    /// The finish before and after, "YYYY-MM-DD"; none where the project was not scheduled.
    #[serde(skip_serializing_if = "Option::is_none")]
    was: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    is: Option<String>,
}

impl Store {
    pub(crate) async fn standards(&self, account: &Account) -> Result<Standards, Failure> {
        let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
        let catalog = self.project_catalog(account).await?;
        let (client, began) = (self.pool().get().await?, Instant::now());
        let (mut more, mut all) = (false, BTreeMap::<String, Vec<(Kept, Kind)>>::new());
        for p in catalog.projects {
            let Some(found) = pool::kept::<Kept>(&client, &p.id, p.revision, "calendars", standards::FORMAT, began.elapsed() <= LONG_ENOUGH, |state| Ok(standards::calendars(state))).await? else { more = true; continue };
            for one in found {
                let kinds = all.entry(one.calendar.id.clone()).or_default();
                let place = In { id: p.id.clone(), name: p.name.clone(), revision: p.revision, used: one.used, default: one.default, may: p.editor_grant && one.plain };
                match kinds.iter_mut().find(|(known, _)| standards::same(known, &one)) {
                    Some((_, kind)) => kind.projects.push(place),
                    None => { let kind = Kind { week: one.week, off: one.off.clone(), other: one.other.clone(), projects: vec![place] }; kinds.push((one, kind)); }
                }
            }
        }
        let calendars = all.into_iter().map(|(name, kinds)| {
            let mut kinds: Vec<Kind> = kinds.into_iter().map(|(_, kind)| kind).collect();
            // What most projects say first.
            kinds.sort_by_key(|kind| std::cmp::Reverse(kind.projects.len()));
            Named { name, kinds }
        }).collect();
        Ok(Standards { calendars, more })
    }

    pub(crate) async fn use_calendar(&self, account: &Account, project: &str, wanted: Use) -> Result<Does, Failure> {
        let source = {
            let _begun = BEGUN.acquire().await.map_err(Failure::internal)?;
            let mut client = self.pool().get().await?;
            let tx = client.build_transaction().read_only(true).start().await?;
            authz::authorize_project(&tx, account, &wanted.from, Privilege::View, false).await?;
            let revision: i64 = tx.query_one("SELECT head_revision FROM sam_projects WHERE project_id = $1", &[&wanted.from]).await?.get(0);
            tx.commit().await?;
            pool::kept::<Kept>(&client, &wanted.from, revision, "calendars", standards::FORMAT, true, |state| Ok(standards::calendars(state))).await?.unwrap_or_default()
.into_iter().find(|c| c.calendar.id == wanted.calendar).ok_or_else(|| Failure::Invalid("That project has no calendar of this name any more.".into()))?
        };
        let current = self.load(project, account, ProjectAccess::Write).await?.project;
        let target = standards::calendars(&current.state).into_iter().find(|c| c.calendar.id == wanted.calendar).ok_or_else(|| Failure::Invalid("This project has no calendar of this name any more.".into()))?;
        if !target.plain { return Err(Failure::Invalid("This project's calendar has rules that came with its file. Change it in SAM.".into())); }
        let scheduled = current.state.calculation.is_some();
        let was = current.state.calculation.as_ref().and_then(sam_commands::project_facts::finish);
        // A schedule that had dates gets new ones in the same step; one that had none is not calculated behind somebody's back.
        let request = Request { expected_revision: wanted.revision, changes: vec![Change::CalendarUpdate { calendar: standards::in_place_of(&source.calendar, &target.calendar) }], schedule: scheduled };
        let account = account.clone().requiring(&command_privileges::calendar_request(&request));
        let (preview, changed) = api::stage_calendars_request(self, &account, project, request).await?;
        let is = preview.project.state.calculation.as_ref().and_then(sam_commands::project_facts::finish);
        let Some(approved) = wanted.commit else { return Ok(Does { preview: preview.preview_sha256, saved: false, revision: wanted.revision, was, is }) };
        if approved != preview.preview_sha256 { return Err(Failure::PreviewMismatch); }
        let saved = self.save_checked(project, &account, preview.project.revision, preview.project.state, changed).await?;
        Ok(Does { preview: preview.preview_sha256, saved: true, revision: saved.revision, was, is })
    }
}
