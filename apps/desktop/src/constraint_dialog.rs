//! Constraints box commits through Draft::command).
use sam_commands::Command;
use sam_domain::schedule::Activity;

#[cfg(test)]
pub const MANDATORY_FINISH_RULE: &str = "Sets the early and late finish under the Mandatory Finish rules. Schedule reports supported relationship conflicts in Status.";

#[cfg(test)]
pub const MANDATORY_START_RULE: &str = "Sets the early and late start under the Mandatory Start rules. Schedule reports supported relationship conflicts in Status.";

#[cfg(test)]
pub const ALAP_RULE: &str = "Moves early dates later only with positive total float, without delaying successors. Adjacent ALAP tasks move successor first; late dates stay fixed. No date required.";

#[cfg(test)]
/// The rules read a nonworking Start On or Before date as the next working start; the notice
/// above the rule shows the date for the one entered.
#[cfg(test)]
pub const START_BEFORE_RULE: &str = "Late start upper bound; a nonworking date is read as the next working start. Early dates stay fixed.";
#[cfg(test)]
pub const FINISH_AFTER_RULE: &str = "Early finish lower bound; a nonworking date is read as the previous working finish (a finish milestone: the next time that can end work).";
#[cfg(test)]
pub const START_ON_RULE: &str =
    "Early start at/after and late start at/before the Constraint Date; relationships still apply.";
#[cfg(test)]
pub const FINISH_ON_RULE: &str = "Early finish at/after and late finish at/before the Constraint Date; relationships still apply.";

#[derive(Debug)]
pub struct Draft {
    pub activity: Activity,
    pub kind: Option<sam_engine::PrimaryKind>,
    pub date: String,
    pub secondary_kind: Option<sam_engine::PrimaryKind>,
    pub secondary_date: String,
    /// N19 (the 26.10 release, built from the standard release notes, unconfirmed): each slot's description as edited, the
    /// saved one, and who last changed the saved one and when.
    pub description: String,
    pub secondary_description: String,
    pub saved_descriptions: [String; 2],
    pub audit: [Option<String>; 2],
}


/// The dialog's last note: which activities take constraints (E3 replaced the earlier "independent calculation" and
/// "unstarted tasks only" notes).
#[cfg(test)]
pub const WHO_TAKES_CONSTRAINTS: &str = "Tasks and milestones, started or not (a start milestone takes start constraints, a finish milestone finish constraints). Completed activities take none.";
#[cfg(test)]
pub const SECONDARY_RULE: &str = "A secondary constraint is an on-or-after or on-or-before bound on the other of start and finish, and only a primary of that kind takes one. Start constraints do not move an activity that has started.";

/// Whether the Status panel's Edit constraint button is enabled, and why not.
pub fn edit_support(a: &Activity) -> Result<(), String> {
    sam_engine::constraint_pair(a)?;
    let alap = sam_engine::ConstraintSpec {
        kind: sam_engine::PrimaryKind::AsLateAsPossible,
        date: None,
    };
    sam_engine::validate_compat_constraint_edit(a, Some(&alap), None)
.or_else(|error| if a.constraints.is_empty() { Err(error) } else { Ok(()) })
}

/// The constraint cells of the Activities table: the kind and the date of the primary and of the secondary constraint. Microsoft
/// Project's Deadline is a Finish On or Before typed here.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cell { Primary, Secondary, PrimaryDate, SecondaryDate }

impl Draft {
    /// What a cell offers: for a kind the activity's own list, with what is chosen now; for a date the date.
    pub(crate) fn offered(&self, cell: Cell) -> Result<(Vec<(String, String)>, String), String> {
        sam_engine::constraint_pair(&self.activity)?;
        if self.activity.status == "completed" { return Err("The activity is completed: a constraint no longer moves it.".into()); }
        edit_support(&self.activity)?;
        let name = |kind: Option<sam_engine::PrimaryKind>| kind.map_or("", |k| k.name()).to_owned();
        let list = |of: &[crate::compat_fields::Choice]| of.iter().map(|c| (c.key.to_owned(), c.label.to_owned())).collect();
        let first = "Choose the constraint itself first, in the column beside. A deadline is Finish On or Before.";
        match cell {
            Cell::Primary => Ok((list(&crate::compat_fields::primary_constraints_for(&self.activity.activity_type)), name(self.kind))),
            Cell::Secondary if !self.kind.is_some_and(|k| k.can_be_secondary()) => Err("A secondary constraint goes with a primary Start or Finish On or After, or On or Before.".into()),
            Cell::Secondary => Ok((list(&crate::compat_fields::SECONDARY_CONSTRAINTS), name(self.secondary_kind))),
            Cell::PrimaryDate if !self.kind.is_some_and(|k| k.takes_date()) => Err(first.into()),
            Cell::PrimaryDate => Ok((Vec::new(), self.date.clone())),
            Cell::SecondaryDate if self.secondary_kind.is_none() => Err(first.into()),
            Cell::SecondaryDate => Ok((Vec::new(), self.secondary_date.clone())),
        }
    }
    /// Takes what was typed. A new kind keeps the date there is, else takes the activity's start or finish (`dates`) as it is now, as
    /// the Status tab does.
    pub(crate) fn take(&mut self, cell: Cell, value: &str, dates: (&str, &str)) {
        let kind = sam_engine::PrimaryKind::from_name(value);
        let date_for = |now: &str| match kind {
            Some(k) if k.takes_date() && now.is_empty() => (if k.is_finish() { dates.1 } else { dates.0 }).to_owned(),
            _ => now.to_owned(),
        };
        match cell {
            Cell::Primary => { self.date = date_for(&self.date); self.kind = kind; }
            Cell::Secondary => { self.secondary_date = date_for(&self.secondary_date); self.secondary_kind = kind; }
            Cell::PrimaryDate => self.date = value.trim().to_owned(),
            Cell::SecondaryDate => self.secondary_date = value.trim().to_owned(),
        }
    }
    pub fn new(activity: &Activity) -> Self {
        let (primary, secondary) = sam_engine::constraint_pair(activity).ok().unwrap_or((None, None));
        Self {
            activity: activity.clone(),
            kind: primary.map(|(kind, _)| kind),
            date: primary.and_then(|(_, date)| date).unwrap_or("").into(),
            secondary_kind: secondary.map(|(kind, _)| kind),
            secondary_date: secondary.and_then(|(_, date)| date).unwrap_or("").into(),
            description: String::new(),
            secondary_description: String::new(),
            saved_descriptions: [String::new(), String::new()],
            audit: [None, None],
        }
    }
    /// The activity's saved constraint descriptions and their audit (N19). A project whose details SAM cannot
    /// read shows none; the edit then refuses as any detail edit does.
    pub fn with_descriptions(mut self, doc: &sam_domain::workspace::ProjectDocument) -> Self {
        if let Ok(slots) = sam_commands::constraint_descriptions::of_activity(doc, &self.activity.id) {
            for (i, slot) in slots.into_iter().enumerate() {
                if let Some((text, by, at)) = slot {
                    self.saved_descriptions[i] = text;
                    self.audit[i] = Some(format!("Changed by {by} at {}", crate::rate_display::moment(&at)));
                }
            }
        }
        self.description = self.saved_descriptions[0].clone();
        self.secondary_description = self.saved_descriptions[1].clone();
        self
    }
    /// The command the draft's constraints send (Activity Details > Status commits through it), or SAM's refusal.
    pub(crate) fn command(&self) -> Result<Command, String> {
        sam_engine::constraint_pair(&self.activity)?;
        let spec = |kind: Option<sam_engine::PrimaryKind>, date: &str| {
            kind.map(|kind| sam_engine::ConstraintSpec {
                kind,
                date: kind.takes_date().then(|| date.to_owned()),
            })
        };
        let primary = spec(self.kind, &self.date);
        // Choosing None for the primary clears the secondary with it.
        let secondary = if primary.is_some() { spec(self.secondary_kind, &self.secondary_date) } else { None };
        sam_engine::validate_compat_constraint_edit(&self.activity, primary.as_ref(), secondary.as_ref())?;
        // N19: a description is sent only when it was edited (an empty text clears it); otherwise the slot keeps it.
        let changed = |now: &str, saved: &str| (now != saved).then(|| now.to_owned());
        let input = |s: sam_engine::ConstraintSpec, description: Option<String>| sam_commands::ConstraintInput {
            kind: s.kind.name().into(),
            date: s.date,
            description,
        };
        Ok(Command::SetActivityConstraints {
            id: self.activity.id.clone(),
            primary: primary.map(|p| input(p, changed(&self.description, &self.saved_descriptions[0]))),
            secondary: secondary.map(|s| input(s, changed(&self.secondary_description, &self.saved_descriptions[1]))),
        })
    }
}
#[cfg(test)]
pub fn rounding_notice(
    calendar: &sam_domain::schedule::Calendar,
    value: &str,
    kind: sam_engine::PrimaryKind,
    activity: &Activity,
) -> Result<Option<String>, String> {
    Ok(sam_engine::compat::constraint_placement(calendar, value, kind, activity)?
.map(|notice| notice.format_with(|date| crate::gantt::display_date_time(date, false))))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The notice is the rules' reading (the one Schedule uses, crates/engine/src/compat/constraints.rs): a start
    /// bound takes the next working start, a task's finish bound the previous working finish, in display dates
    ///.
    #[test]
    fn every_constraint_rule_is_in_help_word_for_word() {
        let help = crate::dialog_help::topic("dlg-activity").body;
        for rule in [MANDATORY_FINISH_RULE, MANDATORY_START_RULE, ALAP_RULE, START_BEFORE_RULE, START_ON_RULE, FINISH_ON_RULE, SECONDARY_RULE, WHO_TAKES_CONSTRAINTS] {
            assert!(help.contains(rule), "{rule}");
        }
    }
    #[test]
    fn notices_read_nonworking_dates_by_the_compat_rules_in_display_dates() {
        use sam_engine::PrimaryKind::*;
        let mut s = sam_commands::Session::new(sam_commands::new_document("NOTICE", "Notice", "2026-11-09 08:00").unwrap()).unwrap();
        s.execute(Command::UpsertActivity { previous_id: None, id: "A".into(), name: "A".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        s.execute(serde_json::from_value(serde_json::json!({"command":"upsert_typed_activity","previous_id":null,"id":"M","name":"M","wbs":"ROOT","duration_hours":0,"activity_type":"start_milestone"})).unwrap()).unwrap();
        let input = &s.document().input;
        let task = input.activities.iter().find(|a| a.id == "A").unwrap();
        let milestone = input.activities.iter().find(|a| a.id == "M").unwrap();
        let read = |kind, target: &str, a| rounding_notice(&input.calendar, target, kind, a).unwrap();
        for (kind, target, expected) in [
            (StartOn, "2026-11-09 12:00", "not a working start. SAM reads it as 09-Nov-26 13:00."),
            (FinishOn, "2026-11-09 13:00", "not a working finish. SAM reads it as 09-Nov-26 12:00."),
            (MandatoryStart, "2026-11-09 12:00", "not a working start. SAM reads it as 09-Nov-26 13:00."),
            (MandatoryFinish, "2026-11-09 13:00", "not a working finish. SAM reads it as 09-Nov-26 12:00."),
            (StartOnOrBefore, "2026-11-06 17:00", "not a working start. SAM reads it as 09-Nov-26 08:00."),
            (FinishOnOrAfter, "2026-11-10 08:00", "not a working finish. SAM reads it as 09-Nov-26 17:00."),
        ] {
            let notice = read(kind, target, task).unwrap();
            assert!(notice.contains(expected), "{notice}");
            assert!(!notice.contains("2026-11") && !notice.contains("negative"), "{notice}");
        }
        // Working times are read as entered: no notice.
        assert!(read(StartOn, "2026-11-09 13:00", task).is_none());
        assert!(read(FinishOn, "2026-11-09 12:00", task).is_none());
        assert!(read(StartOnOrAfter, "2026-11-09 10:30", task).is_none());
        // A start milestone's Start On at noon keeps the date's working start on both sides (the engine's decision from the
        let notice = read(StartOn, "2026-11-09 12:00", milestone).unwrap();
        assert!(notice.contains("SAM reads it as 09-Nov-26 13:00.") && !notice.contains("late start"), "{notice}");
    }
    #[test]
    fn alap_needs_no_date_and_none_clears_both_constraints() {
        let mut s = sam_commands::Session::new(
            sam_commands::new_document("AUDIT", "Audit", "2026-11-09 08:00").unwrap(),
)
.unwrap();
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: "A".into(),
            name: "A".into(),
            wbs: "ROOT".into(),
            duration_hours: 2,
        })
.unwrap();
        let doc = s.document();
        let mut draft = Draft::new(&doc.input.activities[0]);
        draft.kind = Some(sam_engine::PrimaryKind::AsLateAsPossible);
        draft.date = "invalid unused draft date".into();
        assert!(matches!(
            draft.command().unwrap(),
            Command::SetActivityConstraints { primary: Some(sam_commands::ConstraintInput { date: None, .. }), secondary: None, .. }
));
        s.execute(draft.command().unwrap()).unwrap();
        let doc = s.document();
        let mut draft = Draft::new(&doc.input.activities[0]);
        draft.kind = None;
        assert!(matches!(
            draft.command().unwrap(),
            Command::SetActivityConstraints { primary: None, secondary: None, .. }
));
    }
    #[test]
    fn start_on_can_be_cleared() {
        let mut s = sam_commands::Session::new(
            sam_commands::new_document("AUDIT", "Audit", "2026-11-09 08:00").unwrap(),
)
.unwrap();
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: "A".into(),
            name: "A".into(),
            wbs: "ROOT".into(),
            duration_hours: 2,
        })
.unwrap();
        s.execute(Command::StartOn {
            id: "A".into(),
            date: Some("2026-11-09 12:00".into()),
        })
.unwrap();
        let doc = s.document();
        let mut draft = Draft::new(&doc.input.activities[0]);
        draft.kind = None;
        assert!(matches!(
            draft.command().unwrap(),
            Command::SetActivityConstraints { primary: None, secondary: None, .. }
));
    }
    #[test]
    fn finish_on_can_be_cleared() {
        let mut s = sam_commands::Session::new(
            sam_commands::new_document("AUDIT", "Audit", "2026-11-09 08:00").unwrap(),
)
.unwrap();
        s.execute(Command::UpsertActivity {
            previous_id: None,
            id: "A".into(),
            name: "A".into(),
            wbs: "ROOT".into(),
            duration_hours: 2,
        })
.unwrap();
        s.execute(Command::FinishOn {
            id: "A".into(),
            date: Some("2026-11-09 12:00".into()),
        })
.unwrap();
        let doc = s.document();
        let mut draft = Draft::new(&doc.input.activities[0]);
        draft.kind = None;
        assert!(matches!(
            draft.command().unwrap(),
            Command::SetActivityConstraints { primary: None, secondary: None, .. }
));
    }
}
