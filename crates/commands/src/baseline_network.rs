//! Reviewed immutable-baseline maintenance. No comparison or Restore calculations.
use crate::{Session, baseline_update::{UpdatePreview, differences}, lan::{PreviewCommit, ProjectRevision}};
use sam_domain::baselines::BaselineSlot;
use serde::{Serialize,Deserialize};
pub const MAX_CHANGES: usize = 32;
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request { pub expected_revision:i64, pub changes:Vec<Change> }
impl Request {
    pub fn uses_activity_options(&self) -> bool {
        self.changes.iter().any(|change| matches!(change, Change::Update { options: Some(_), .. }))
    }
    pub fn updates_baseline(&self) -> bool {
        self.changes.iter().any(|change| matches!(change, Change::Update { .. }))
    }

    pub fn set_match_mode(&mut self, mode: sam_domain::baselines::MatchMode) {
        for change in &mut self.changes {
            if let Change::Update { options: Some(options), .. } = change {
                options.match_mode = mode;
            }
        }
    }
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="command",rename_all="snake_case",deny_unknown_fields)]
pub enum Change {
 Capture {name:String},
 Assign {slot:BaselineSlot,selection:Selection},
 Remove {id:String},
 Copy {source_id:String,#[serde(default,skip_serializing_if="Option::is_none")]name:Option<String>},
 Update {id:String,#[serde(default,skip_serializing_if="Option::is_none")] options:Option<crate::baseline_update::Options>},
 Rename {id:String,name:String},
 /// B30 follow-up (k): the baselines the imported file carried for this project.
 ImportFromSource,
 /// UI-05 Baselines to Import: only the named baselines of the retained source.
 ImportSelected {names:Vec<String>},
 /// captured, copied, updated or renamed), replacing its details as a whole. The time comes with the request, so
 /// the Preview and the Commit stage the same bytes.
 Details {target:Selection,#[serde(default)] meta:sam_domain::baselines::BaselineMeta},
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(tag="source",rename_all="snake_case",deny_unknown_fields)]
pub enum Selection { Current, Snapshot{id:String}, Captured, Copied, Replaced }
#[derive(Debug,Serialize,Deserialize)]
pub struct Report {
 pub baselines:Vec<serde_json::Value>,
 pub slots:std::collections::BTreeMap<BaselineSlot,Option<String>>,
 pub captured_id:Option<String>, pub removed_ids:Vec<String>,
 #[serde(default,skip_serializing_if="Vec::is_empty")] pub copied_ids:Vec<String>,
 /// Each Update or Rename: the snapshot it replaced and the new snapshot that took its slots.
 #[serde(default,skip_serializing_if="Vec::is_empty")] pub replaced:Vec<Replacement>,
 #[serde(default,skip_serializing_if="Vec::is_empty")] pub imported_ids:Vec<String>,
 #[serde(default,skip_serializing_if="Option::is_none")] pub update:Option<UpdatePreview>,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
pub struct Replacement { pub from:String, pub to:String }
#[derive(Serialize,Deserialize)]
pub struct Preview { pub project:ProjectRevision, pub baseline_report:Report, pub preview_sha256:String }
pub fn stage(current:ProjectRevision,r:&Request)->Result<(Session,Report),String>{
 if current.revision!=r.expected_revision{return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.",current.revision));}
 if r.changes.is_empty()||r.changes.len()>MAX_CHANGES{return Err("Baseline maintenance requires 1..32 changes; no partial batch accepted".into());}
 let mut s=Session::from_persisted_state(current.state,current.revision)?;
 if s.dirty(){return Err("Save current project state before changing baselines".into());}
 let mut captured=None;let mut removed=vec![];let mut copied:Vec<String>=vec![];let mut replaced:Vec<Replacement>=vec![];let mut imported:Vec<String>=vec![];
 let mut update = None;
 // The baseline an Update left in place when it changed nothing (Details' Replaced then names it).
 let mut updated:Option<String> = None;
 for (i,c) in r.changes.iter().enumerate(){match c {
  Change::Capture{name}=>{if i!=0{return Err("Capture must be the first and only capture in a baseline batch".into());}captured=Some(s.capture_baseline(name)?);},
  Change::Assign{slot,selection}=>{let id=match selection{Selection::Current=>None,Selection::Snapshot{id}=>Some(id.as_str()),Selection::Captured=>Some(captured.as_deref().ok_or("Capture a baseline first before selecting captured")?),Selection::Copied=>Some(copied.last().map(String::as_str).ok_or("Copy a baseline first before selecting copied")?),Selection::Replaced=>Some(replaced.last().map(|r|r.to.as_str()).ok_or("Update or rename a baseline first before selecting replaced")?)};s.assign_baseline(*slot,id)?;},
  Change::Remove{id}=>{s.remove_baseline(id)?;removed.push(id.clone());},
  Change::Copy{source_id,name}=>{copied.push(s.copy_baseline(source_id,name.as_deref())?);},
  Change::Update{id,options}=>{
   if i!=0{return Err("Update must be the first change in a baseline batch".into());}
   if let Some(options) = options { s.set_baseline_match_mode(options.match_mode); }
   let before = s.updatable(id)?;
   let slots = s.state().baseline_assignments.iter().filter_map(|(slot, assigned)| (assigned == id).then_some(*slot)).collect();
   let (to, selection) = s.update_baseline_with(id, options.as_ref())?;
   updated = Some(to.clone());
   let did_replace = to != *id;
   let mut diff = differences(id, &before, &s.baseline(&to)?, if did_replace { slots } else { Vec::new() })?;
   diff.selection = selection;
   update = Some(diff);
   if did_replace {
    replaced.push(Replacement{from:id.clone(),to});
   }
  },
  Change::Rename{id,name}=>{replaced.push(Replacement{from:id.clone(),to:s.rename_baseline(id,name)?});},
  Change::ImportFromSource=>{if i!=0{return Err("Import from source must be the first change in a baseline batch".into());}imported=s.import_baselines_from_source()?;},
  Change::ImportSelected{names}=>{if i!=0{return Err("Import from source must be the first change in a baseline batch".into());}imported=s.import_baselines_from_source_named(Some(names))?;},
  Change::Details{target,meta}=>{
   let id=match target{
    Selection::Current=>return Err("Baseline details belong to a saved baseline, not the current project".into()),
    Selection::Snapshot{id}=>id.clone(),
    Selection::Captured=>captured.clone().ok_or("Capture a baseline first before setting its details")?,
    Selection::Copied=>copied.last().cloned().ok_or("Copy a baseline first before setting its details")?,
    Selection::Replaced=>replaced.last().map(|r|r.to.clone()).or_else(||updated.clone()).ok_or("Update or rename a baseline first before setting its details")?,
   };
   s.set_baseline_meta(&id,meta.clone())?;
  },
 }}
 if serde_json::to_vec(s.state()).map_err(|e|e.to_string())?.len()>crate::MAX_FILE_BYTES as usize{return Err("Baseline maintenance exceeds the 16 MiB workspace payload safety bound; no changes staged".into());}
 let mut slots=std::collections::BTreeMap::new();for slot in [BaselineSlot::Project,BaselineSlot::Primary,BaselineSlot::Secondary,BaselineSlot::Tertiary]{slots.insert(slot,s.state().baseline_assignments.get(&slot).cloned());}
 let baselines=s.list_baselines().iter().map(serde_json::to_value).collect::<Result<_,_>>().map_err(|e|e.to_string())?;
 Ok((s,Report{baselines,slots,captured_id:captured,removed_ids:removed,copied_ids:copied,replaced,imported_ids:imported,update}))
}
pub fn preview(current:ProjectRevision,r:&Request)->Result<(Preview,bool),String>{
 let (s,report)=stage(current,r)?;let changed=s.dirty();
 let sha=identity(r,s.state(),&report)?;
 Ok((Preview{project:ProjectRevision{revision:s.revision(),state:s.state().clone()},baseline_report:report,preview_sha256:sha},changed))
}
pub fn legacy(r:&crate::lan::BaselineEditRequest)->Request{
 use crate::lan::BaselineEdit;
 let c=match &r.operation{BaselineEdit::Capture{name}=>Change::Capture{name:name.clone()},BaselineEdit::ImportFromSource=>Change::ImportFromSource,BaselineEdit::ImportSelected{names}=>Change::ImportSelected{names:names.clone()},BaselineEdit::Copy{source_id,name}=>Change::Copy{source_id:source_id.clone(),name:name.clone()},BaselineEdit::Update{id}=>Change::Update{id:id.clone(),options:None},BaselineEdit::Rename{id,name}=>Change::Rename{id:id.clone(),name:name.clone()},BaselineEdit::Assign{slot,baseline_id}=>Change::Assign{slot:*slot,selection:baseline_id.as_ref().map_or(Selection::Current,|id|Selection::Snapshot{id:id.clone()})}};
 Request{expected_revision:r.expected_revision,changes:vec![c]}
}

pub fn identity(r:&Request,state:&sam_domain::workspace::ProjectState,report:&Report)->Result<String,String>{
 Ok(sam_domain::sha256(&serde_json::to_vec(&("sam_baseline_maintenance_v1",r,state,report)).map_err(|e|e.to_string())?))
}

#[cfg(feature = "local-store")]
pub fn preview_workspace(
    workspace: &sam_storage::Workspace, id: &str, request: &Request,
) -> Result<Preview, String> {
    let session = Session::open(workspace, id)?;
    let mut request = request.clone();
    request.set_match_mode(session.baseline_match_mode());
    preview(ProjectRevision { revision: session.revision(), state: session.state().clone() }, &request)
.map(|(review, _)| review)
}

#[cfg(feature = "local-store")]
pub fn commit_workspace(
    workspace: &mut sam_storage::Workspace, id: &str, approval: &PreviewCommit<Request>,
) -> Result<ProjectRevision, String> {
    let session = Session::open(workspace, id)?;
    let mut request = approval.request.clone();
    request.set_match_mode(session.baseline_match_mode());
    let (review, changed) = preview(
        ProjectRevision { revision: session.revision(), state: session.state().clone() },
        &request,
)?;
    if approval.preview_sha256 != review.preview_sha256 {
        return Err("Baseline maintenance preview mismatch. Run Preview again before committing.".into());
    }
    let ProjectRevision { revision, state } = review.project;
    let revision = workspace.save_project_group([(revision, &state, changed)])?[0];
    Ok(ProjectRevision { revision, state })
}
