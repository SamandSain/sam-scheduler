//! Apply for Add Activity and Activity Details: The standard General tab values (Activity Type, Duration
//! Type, % Complete Type, Activity Calendar, WBS) and Original Duration in the standard time units. Each value that
//! changed goes through SAM's own command for it, so SAM's rules decide exactly as they do elsewhere. Choices a
//! rule would refuse are checked before anything is applied, so a refused choice never leaves a half-made
//! activity; a Duration Type change on an activity is listed for review last, as SAM's work-type rule asks.
use crate::app::App;
use crate::compat_fields::DurationEdit;
use sam_commands::Command;

/// What the form holds when Apply is pressed.
pub(crate) struct Form {
    pub old: Option<String>,
    pub id: String,
    pub name: String,
    pub wbs: String,
    pub duration: DurationEdit,
    pub activity_type: String,
    pub duration_type: String,
    pub percent_complete_type: String,
    pub calendar: String,
}

/// The values the activity has before Apply: its own (Activity Details) or what a new one is given.
type Before = (String, String, String, String);

impl App {
    /// The dialog for an existing activity (Activity Details) or a new one (Add Activity), with its values.
    pub(crate) fn activity_form_dialog(&self, existing: Option<&str>, id: String, wbs: String) -> Option<crate::dialogs::Dialog> {
        let s = self.session.as_ref()?;
        let doc = s.document();
        Some(match existing {
            Some(old) => {
                let a = doc.input.activities.iter().find(|a| a.id == old)?;
                crate::dialogs::Dialog::Activity {
                    old: Some(a.id.clone()),
                    id: a.id.clone(),
                    name: doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
                    wbs: a.wbs.clone(),
                    duration: DurationEdit::hours(a.duration_hours, doc.input.calendar_by_id(&a.calendar)),
                    activity_type: a.activity_type.clone(),
                    duration_type: a.duration_type.clone(),
                    percent_complete_type: a.percent_complete_type.clone(),
                    calendar: a.calendar.clone(),
                }
            }
            None => {
                // STRUCTURE-017: a new activity starts from the project's Defaults tab.
                let d = sam_domain::project_record::effective(doc).defaults;
                let calendar = sam_domain::project_record::default_activity_calendar(doc).to_owned();
                crate::dialogs::Dialog::Activity {
                    old: None,
                    id,
                    name: String::new(),
                    wbs,
                    duration: DurationEdit::hours(
                        sam_domain::work_time::Hours::from_whole(d.duration_hours),
                        doc.input.calendar_by_id(&calendar),
),
                    activity_type: d.activity_type,
                    duration_type: d.duration_type,
                    percent_complete_type: d.percent_complete_type,
                    calendar,
                }
            }
        })
    }

    pub(crate) fn apply_activity_form(&mut self, form: Form, original: Option<Before>) -> Result<String, String> {
        let doc = self.session.as_ref().ok_or("No project is open")?.document();
        let calendar = doc.input.calendar_by_id(&form.calendar).cloned();
        let duration_hours = form.duration.to_hours(calendar.as_ref())?;
        let before: Before = match original {
            Some(values) => values,
            None => {
                let d = sam_domain::project_record::effective(doc).defaults;
                (d.activity_type, d.duration_type, d.percent_complete_type,
                 sam_domain::project_record::default_activity_calendar(doc).to_owned())
            }
        };
        let type_changed = form.activity_type != before.0;
        let duration_type_changed = form.duration_type != before.1;
        let percent_changed = form.percent_complete_type != before.2;
        let calendar_changed = form.calendar != before.3;
        // SAM's rules, checked before anything is applied.
        if duration_type_changed && !sam_commands::supported_work_type(&form.activity_type, &form.duration_type) {
            return Err(format!(
                "{} with {} cannot be calculated in this version. Nothing was changed.",
                crate::compat_fields::label_of(&crate::compat_fields::ACTIVITY_TYPES, &form.activity_type),
                crate::compat_fields::label_of(&crate::compat_fields::DURATION_TYPES, &form.duration_type)
));
        }
        if percent_changed {
            sam_domain::percent_complete::validate_type(&form.percent_complete_type)?;
        }
        let physical = form.old.as_ref().and_then(|old| doc.input.activities.iter().find(|a| &a.id == old))
.and_then(|a| a.physical_percent_complete.clone());
        // Each changed value through SAM's own command, in this order; Duration Type last. An existing activity whose
        // field at a time as expected).
        let existing = form.old.as_ref().and_then(|old| doc.input.activities.iter().find(|a| &a.id == old));
        let core_changed = existing.is_none_or(|a| {
            a.id != form.id
                || doc.activity_names.get(&a.id).map(String::as_str) != Some(form.name.as_str())
                || a.wbs != form.wbs
                || a.duration_hours != duration_hours
                || type_changed
        });
        let mut steps: Vec<(String, Command)> = Vec::new();
        if core_changed {
            steps.push(("The activity".into(), Command::UpsertActivityPrecise {
                previous_id: form.old.clone(),
                id: form.id.clone(),
                name: form.name.clone(),
                wbs: form.wbs.clone(),
                duration_hours,
                // A new duration alone may ask for another type: 0 for a milestone.
                activity_type: if type_changed { Some(form.activity_type.clone()) } else { existing.and_then(|a| sam_commands::type_for_duration(doc, a, duration_hours)) },
            }));
        }
        if calendar_changed {
            steps.push(("Activity Calendar".into(), Command::AssignActivityCalendar { activity_id: form.id.clone(), calendar_id: form.calendar.clone() }));
        }
        if percent_changed {
            steps.push(("% Complete Type".into(), Command::SetActivityPercentComplete {
                id: form.id.clone(),
                percent_complete_type: form.percent_complete_type.clone(),
                physical_percent_complete: physical,
            }));
        }
        if duration_type_changed {
            steps.push(("Duration Type".into(), Command::SetActivityWorkType {
                activity_id: form.id.clone(),
                activity_type: form.activity_type.clone(),
                duration_type: form.duration_type.clone(),
            }));
        }
        if steps.is_empty() {
            return Ok("No changes".into());
        }
        // The form's OK is one change (edit_rules.rs rule 2): every step in one Review Changes, or one direct step, and
        // one Undo step either way. A refusal of any step is the form's: nothing changes and the dialog stays open.
        // Before, each step was applied after the one before it was confirmed, each its own Preview and Undo step.
        let single = (steps.len() == 1).then(|| steps[0].0.clone());
        let commands: Vec<Command> = steps.into_iter().map(|(_, command)| command).collect();
        self.apply_all(commands).map_err(|error| match single.as_deref() {
            Some(what) if what != "The activity" => format!("{what}: {error}"),
            _ => error,
        })?;
        if let Some(staged) = self.review_staged.as_mut() {
            // The confirmed review then selects the activity.
            if staged.follow.is_none() {
                staged.follow = Some(crate::review::Follow::NewActivity { id: form.id, wbs: form.wbs });
            }
            return Ok("The change is listed for review.".into());
        }
        self.select_activity(form.id);
        self.selected_wbs = form.wbs;
        Ok("Activity updated".into())
    }

    /// After one applied step: when it was ready to review, the remaining steps wait for its Confirm (they ride on
    /// the staged review); otherwise they run now.
    fn carry_or_run(&mut self, id: String, wbs: String, steps: Vec<(String, Command)>) -> Result<String, String> {
        if let Some(staged) = self.review_staged.as_mut() {
            // The confirmed review then selects the activity and runs what is left.
            if staged.follow.is_none() {
                staged.follow = Some(crate::review::Follow::FormSteps { id, wbs, steps });
            }
            return Ok("The change is listed for review.".into());
        }
        self.select_activity(id.clone());
        self.selected_wbs = wbs.clone();
        self.run_form_steps(id, wbs, steps)
    }

    /// The form's remaining steps, one at a time; a step that is reviewed carries the rest to its Confirm.
    pub(crate) fn run_form_steps(&mut self, id: String, wbs: String, mut steps: Vec<(String, Command)>) -> Result<String, String> {
        if steps.is_empty() {
            return Ok("Activity updated".into());
        }
        let (what, command) = steps.remove(0);
        if let Err(error) = self.apply(command) {
            return Ok(format!("Activity updated; {what} was not changed: {error}"));
        }
        self.carry_or_run(id, wbs, steps)
    }

    /// The relationship dialog for one link (Edit relationship in the Relationships tab), or a new one.
    pub(crate) fn open_relationship_dialog(&mut self, predecessor: &str, successor: &str, existing: bool) {
        let Some(s) = self.session.as_ref() else { return };
        let link = s.document().input.relationships.iter().find(|r| r.predecessor == predecessor && r.successor == successor);
        let (lag, relationship_type) = match link.filter(|_| existing) {
            Some(r) => (r.lag_hours, r.relationship_type.clone()),
            None => (sam_domain::work_time::SignedHours::ZERO, sam_commands::default_relationship_type()),
        };
        self.open_dialog(crate::dialogs::Dialog::Link {
            pred: predecessor.to_owned(),
            succ: successor.to_owned(),
            lag: DurationEdit::lag(lag, None),
            relationship_type,
            existing,
        });
    }
}
