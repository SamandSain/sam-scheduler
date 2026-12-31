//! A project that comes once more from its file, a newer copy of the same Microsoft Project plan say, in place of the one SAM
//! keeps (File > Import, on this computer and on a server). What only SAM has stays with it, as a replacement from an XER keeps it
//! (`obs_import::stage`): its layouts and reports, the baselines captured here, who is
//! responsible and the project's own notes. The version before stays in
//! Revision History.
use crate::{Result, Session};
use sam_domain::workspace::ProjectState;

impl Session {
    /// `file` is the project as it was just read, with the baselines and the dates of its file. It becomes the next version of this
    /// one, a change like any other: not saved yet, and Undo takes it back.
    pub fn take_newer_file(&mut self, file: &ProjectState) -> Result<()> {
        let kept = &self.state;
        let id = &kept.document.input.project.id;
        if file.document.input.project.id != *id {
            return Err(format!("The file is project {}, not {id}.", file.document.input.project.id));
        }
        let mut next = file.clone();
        next.activity_layouts.clone_from(&kept.activity_layouts);
        if let Some(record) = &kept.document.project_record {
            let there = |subject: &str| subject == "project" || subject.strip_prefix("wbs:").is_some_and(|id| file.document.input.wbs.iter().any(|wbs| wbs.id == id));
            let mut merged = next.document.project_record.clone().unwrap_or_default();
            for (subject, manager) in record.responsible_managers.iter().filter(|(subject, _)| there(subject)) {
                merged.responsible_managers.entry(subject.clone()).or_insert_with(|| manager.clone());
            }
            // The project's own notes, but for those that came with the file and are read from it again.
            for note in &record.options.notebook {
                if note.topic != sam_exchange::msp_xml::MSP_NOTES_TOPIC && !merged.options.notebook.iter().any(|new| new.topic == note.topic) {
                    merged.options.notebook.push(note.clone());
                }
            }
            if merged != next.document.project_record.clone().unwrap_or_default() { next.document.project_record = Some(merged); }
        }
        // A baseline of the file takes the place of the one with its name, which came with the file the last time.
        let named: std::collections::BTreeMap<String, String> = file.baselines.iter().filter_map(|(id, baseline)| Some((baseline.raw_name()?, id.clone()))).collect();
        let instead = |id: &String| kept.baselines.get(id).and_then(|baseline| baseline.raw_name()).and_then(|name| named.get(&name)).unwrap_or(id).clone();
        for (id, baseline) in &kept.baselines {
            if instead(id) == *id { next.baselines.insert(id.clone(), baseline.clone()); }
        }
        // Which baseline the project is compared with was chosen here.
        for (slot, id) in &kept.baseline_assignments { next.baseline_assignments.insert(slot.clone(), instead(id)); }
        crate::baselines::validate_saved(&next)?;
        if crate::json(&next)?.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("With its baselines the project would be larger than SAM keeps. Delete a baseline first, or add the file as a copy.".into());
        }
        self.replace(next);
        Ok(())
    }
}
