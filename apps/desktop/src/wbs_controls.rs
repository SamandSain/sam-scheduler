//! The WBS Earned Value window (STRUCTURE-003, item 4): the percent-complete technique of the
//! selected WBS (Manual, 0/100, 50/50, Custom start percent, WBS Milestones) and, for the
//! milestone technique, the WBS's weighted milestones. Every change is one
//! `Command::EditFinance` sent through `App::apply`, so a standalone project uses the Review
//! Changes step and one Undo, and a shared project goes through the finance route's own Preview.
//! The technique only derives the saved performance inputs at the next "save performance"
//! review; nothing is recalculated silently.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, dialogs::footer};
use eframe::egui;
use sam_commands::Command;
use sam_domain::finance::{self, Edit, EtcPolicy, MAX_MILESTONE_WEIGHT, Record, Technique};

/// The choices in the technique list, in display order.
pub(crate) const CHOICES: [(&str, &str); 6] = [
    ("manual", "Manual (enter percentages per activity)"),
    ("resource_curves", "Activity percent complete using resource curves"),
    ("zero_hundred", "0/100 (done only when completed)"),
    ("fifty_fifty", "50/50 (half when started)"),
    ("custom_start", "Custom percent when started"),
    ("wbs_milestones", "WBS Milestones (weighted)"),
];
const ETC_CHOICES: [(EtcPolicy, &str); 5] = [
    (EtcPolicy::Remaining, "Use remaining cost and units"),
    (EtcPolicy::BudgetRate, "Budget rate"),
    (EtcPolicy::InverseCpi, "Use cost performance (1 / CPI)"),
    (EtcPolicy::InverseCpiSpi, "Use cost and schedule performance (1 / (CPI × SPI))"),
    (EtcPolicy::Fixed { hundredths: 100 }, "Fixed performance factor"),
];

/// The window's state: the WBS it edits, the technique draft and the new-milestone fields.
#[derive(Clone, Debug, Default)]
pub(crate) struct WbsEv {
    pub wbs: String,
    pub choice: String,
    pub percent: String,
    pub etc: EtcPolicy,
    pub factor: String,
    pub id: String,
    pub name: String,
    pub weight: String,
    pub activity: String,
}

pub(crate) fn choice_of(technique: &Technique) -> (&'static str, String) {
    match technique {
        Technique::Manual => ("manual", String::new()),
        Technique::ResourceCurves => ("resource_curves", String::new()),
        Technique::ZeroHundred => ("zero_hundred", String::new()),
        Technique::FiftyFifty => ("fifty_fifty", String::new()),
        Technique::CustomStart { percent } => ("custom_start", percent.clone()),
        Technique::WbsMilestones => ("wbs_milestones", String::new()),
    }
}

pub(crate) fn technique_of(choice: &str, percent: &str) -> Result<Technique, String> {
    Ok(match choice {
        "manual" => Technique::Manual,
        "resource_curves" => Technique::ResourceCurves,
        "zero_hundred" => Technique::ZeroHundred,
        "fifty_fifty" => Technique::FiftyFifty,
        "custom_start" => {
            sam_domain::earned_value::validate_percentage(percent.trim())?;
            Technique::CustomStart { percent: percent.trim().to_string() }
        }
        "wbs_milestones" => Technique::WbsMilestones,
        _ => return Err("Choose a technique".into()),
    })
}

/// The edit that saves `choice` as the WBS's technique (a replace when one is already saved).
pub(crate) fn technique_edit(wbs: &str, choice: &str, percent: &str, etc: EtcPolicy, saved: bool) -> Result<Edit, String> {
    Ok(Edit::Save {
        record: Record::WbsTechnique { wbs_id: wbs.to_string(), technique: technique_of(choice, percent)?, etc: Some(etc) },
        replace: saved,
    })
}

pub(crate) fn completion_policy(policy: EtcPolicy, factor: &str) -> Result<EtcPolicy, String> {
    if !matches!(policy, EtcPolicy::Fixed { .. }) {
        return Ok(policy);
    }
    let (digits, scale) = sam_domain::costs::decimal(factor.trim())?;
    let hundredths = 2u32.checked_sub(scale)
.and_then(|shift| digits.checked_mul(10u128.pow(shift)))
.filter(|value| (1..=10_000).contains(value))
.ok_or("Enter a factor from 0.01 to 100 with at most two decimal places")?;
    Ok(EtcPolicy::Fixed { hundredths: hundredths as u32 })
}

/// The edit that adds a weighted milestone to the WBS; `activity` blank means none yet.
pub(crate) fn milestone_edit(
    wbs: &str,
    id: &str,
    name: &str,
    weight: &str,
    activity: &str,
) -> Result<Edit, String> {
    let weight: u32 = weight
.trim()
.parse()
.ok()
.filter(|w| (1..=MAX_MILESTONE_WEIGHT).contains(w))
.ok_or_else(|| format!("The weight is a whole number from 1 to {MAX_MILESTONE_WEIGHT}"))?;
    let activity = activity.trim();
    Ok(Edit::Save {
        record: Record::WbsMilestone {
            id: id.trim().to_string(),
            wbs_id: wbs.to_string(),
            name: name.trim().to_string(),
            weight,
            activity_id: if activity.is_empty() { None } else { Some(activity.to_string()) },
        },
        replace: false,
    })
}

impl App {
    /// Open the window for the selected WBS node (Projects/WBS window, "WBS Earned Value...").
    pub fn open_wbs_earned_value(&mut self) {
        let opened = (|| {
            if self.view != crate::app::View::Wbs {
                return Err("Open the WBS window and select a WBS node".to_string());
            }
            let session = self.session.as_ref().ok_or("No project is open")?;
            let doc = session.document();
            if !doc.input.wbs.iter().any(|w| w.id == self.selected_wbs) {
                return Err("Select the WBS node first".to_string());
            }
            let rows = finance::read(doc)?;
            let saved = rows.iter().find_map(|r| match r {
                Record::WbsTechnique { wbs_id, technique, etc } if *wbs_id == self.selected_wbs => Some((choice_of(technique), etc.unwrap_or_default())),
                _ => None,
            });
            let ((choice, percent), etc) = saved.unwrap_or((("manual", String::new()), EtcPolicy::Remaining));
            let (etc, factor) = match etc {
                EtcPolicy::Fixed { hundredths } => (
                    EtcPolicy::Fixed { hundredths: 100 },
                    format!("{}.{:02}", hundredths / 100, hundredths % 100),
),
                other => (other, "1.00".into()),
            };
            Ok(WbsEv { wbs: self.selected_wbs.clone(), choice: choice.into(), percent, etc, factor, ..WbsEv::default() })
        })();
        match opened {
            Ok(state) => self.open_dialog(crate::dialogs::Dialog::WbsEarnedValue(Box::new(state))),
            Err(e) => self.report(Err(e)),
        }
    }
}

impl WbsEv {
    /// Draw the window. Returns whether to close it and the outcome of an Apply, when one ran.
    pub(crate) fn show(&mut self, app: &mut App, ui: &mut egui::Ui) -> (bool, Option<Result<String, String>>) {
        let mut outcome = None;
        let mut close = false;
        let (rows, name, activities) = match app.session.as_ref() {
            Some(s) => {
                let doc = s.document();
                let rows = finance::read(doc).unwrap_or_default();
                let name = doc.wbs_names.get(&self.wbs).cloned().unwrap_or_default();
                let tasks: Vec<(String, String)> = doc
.input
.activities
.iter()
.filter(|a| a.wbs == self.wbs)
.map(|a| (a.id.clone(), doc.activity_names.get(&a.id).cloned().unwrap_or_default()))
.collect();
                (rows, name, tasks)
            }
            None => return (true, None),
        };
        let saved = rows.iter().any(|r| matches!(r, Record::WbsTechnique { wbs_id, .. } if *wbs_id == self.wbs));
        crate::theme::heading(ui, format!("WBS Earned Value: {} {}", self.wbs, name));
        crate::layout::form_grid("wbs-ev-form").show(ui, |ui| {
            ui.label(tr("Percent complete technique"));
            let shown = CHOICES.iter().find(|(k, _)| *k == self.choice).map_or("Choose\u{2026}", |(_, v)| *v);
            egui::ComboBox::from_id_salt("wbs-ev-technique").selected_text(word(shown)).width(crate::kit::within(ui, 310.)).show_ui(ui, |ui| {
                for (key, words) in CHOICES {
                    ui.selectable_value(&mut self.choice, key.to_string(), told(words));
                }
            }).response.accessible_name(tr("Percent complete technique"));
            ui.end_row();
            if self.choice == "custom_start" {
                ui.label(tr("Percent when started"));
                ui.add(egui::TextEdit::singleline(&mut self.percent).cell_width(100.));
                ui.end_row();
            }
            ui.label(tr("Estimate to complete technique"));
            let shown = ETC_CHOICES.iter().find(|(method, _)| *method == self.etc).map_or("", |(_, label)| *label);
            egui::ComboBox::from_id_salt("wbs-etc-technique").selected_text(word(shown)).width(crate::kit::within(ui, 310.)).show_ui(ui, |ui| {
                for (method, label) in ETC_CHOICES {
                    ui.selectable_value(&mut self.etc, method, told(label));
                }
            }).response.accessible_name(tr("Estimate to complete technique"));
            ui.end_row();
            if matches!(self.etc, EtcPolicy::Fixed { .. }) {
                ui.label(tr("Performance factor"));
                ui.add(egui::TextEdit::singleline(&mut self.factor).cell_width(100.));
                ui.end_row();
            }
        });
        ui.small(tr("The technique fills in the saved performance inputs of this WBS's activities the next time performance is saved; it does not recalculate on its own."));
        if self.choice == "wbs_milestones" {
            crate::kit::rule(ui);
            crate::theme::strong(ui, tr("Milestones and weights"));
            let mine: Vec<&Record> = rows
.iter()
.filter(|r| matches!(r, Record::WbsMilestone { wbs_id, .. } if *wbs_id == self.wbs))
.collect();
            let total: u64 = mine
.iter()
.map(|r| if let Record::WbsMilestone { weight, .. } = r { u64::from(weight.to_owned()) } else { 0 })
.sum();
            if mine.is_empty() {
                ui.label(tr("No milestones yet. Add at least one weighted milestone before saving performance."));
            }
            for record in &mine {
                let Record::WbsMilestone { id, name, weight, activity_id, .. } = record else { continue };
                crate::kit::row(ui, |ui| {
                    let share = if total == 0 { 0.0 } else { f64::from(weight.to_owned()) * 100.0 / total as f64 };
                    ui.label(trs(format!(
                        "{id}  {name}  weight {weight} ({share:.1}%)  activity {}",
                        activity_id.as_deref().unwrap_or("none")
)));
                    if ui.add(crate::kit::cmd("Remove")).clicked() {
                        let result = app
.apply(Command::EditFinance { edit: Edit::Remove { key: record.key() } })
.map(|()| "Milestone removed.".to_string());
                        outcome = Some(result);
                    }
                });
            }
            crate::kit::rule(ui);
            crate::layout::form_grid("wbs-ev-milestone").show(ui, |ui| {
                ui.label(tr("Milestone ID"));
                let first = ui.add(egui::TextEdit::singleline(&mut self.id).cell_width(150.));
                crate::kit::first_field(ui, &first);
                ui.end_row();
                ui.label(tr("Milestone name"));
                ui.add(egui::TextEdit::singleline(&mut self.name).cell_width(crate::kit::within(ui, 310.)));
                ui.end_row();
                ui.label(tr("Weight"));
                ui.add(egui::TextEdit::singleline(&mut self.weight).cell_width(100.));
                ui.end_row();
                ui.label(tr("Done when activity completes"));
                let shown = if self.activity.is_empty() { "None yet" } else { self.activity.as_str() };
                egui::ComboBox::from_id_salt("wbs-ev-activity").selected_text(word(shown)).width(crate::kit::within(ui, 310.)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.activity, String::new(), tr("None yet"));
                    for (id, name) in &activities {
                        ui.selectable_value(&mut self.activity, id.clone(), format!("{id}  {name}"));
                    }
                }).response.accessible_name(tr("Done when activity completes"));
                ui.end_row();
            });
            if ui.add(crate::kit::cmd("Add milestone")).clicked() {
                let result = milestone_edit(&self.wbs, &self.id, &self.name, &self.weight, &self.activity)
.and_then(|edit| app.apply(Command::EditFinance { edit }))
.map(|()| {
                        self.id.clear();
                        self.name.clear();
                        self.weight.clear();
                        self.activity.clear();
                        "Milestone added.".to_string()
                    });
                outcome = Some(result);
            }
        }
        let (ok, cancel) = footer(ui, "Save technique");
        close |= cancel;
        if ok {
            let result = completion_policy(self.etc, &self.factor)
.and_then(|etc| technique_edit(&self.wbs, &self.choice, &self.percent, etc, saved))
.and_then(|edit| app.apply(Command::EditFinance { edit }))
.map(|()| "WBS earned value technique saved.".to_string());
            close = result.is_ok();
            outcome = Some(result);
        }
        (close, outcome)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn technique_choices_round_trip() {
        for (key, _) in CHOICES {
            let percent = if key == "custom_start" { "25" } else { "" };
            let technique = technique_of(key, percent).unwrap();
            assert_eq!(choice_of(&technique).0, key);
        }
        assert_eq!(choice_of(&Technique::CustomStart { percent: "25".into() }).1, "25");
    }

    #[test]
    fn custom_percent_and_unknown_choice_refuse() {
        assert!(technique_of("custom_start", "101").is_err());
        assert!(technique_of("custom_start", "").is_err());
        assert!(technique_of("curve", "").is_err());
    }

    #[test]
    fn milestone_weight_is_a_whole_number_in_range() {
        for bad in ["", "0", "-1", "1.5", "abc", "100001"] {
            assert!(milestone_edit("W", "M1", "Design", bad, "").is_err(), "{bad}");
        }
        let Edit::Save { record: Record::WbsMilestone { id, weight, activity_id, .. }, replace } =
            milestone_edit("W", " M1 ", "Design", " 40 ", "A1").unwrap()
        else {
            panic!("a milestone save");
        };
        assert_eq!(id, "M1");
        assert_eq!((weight, activity_id.as_deref(), replace), (40, Some("A1"), false));
    }
}
