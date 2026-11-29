//! Threshold editor state. Commands are checked against the current document; the window never
//! writes a threshold itself. Every parameter SAM's thresholds admit is listed here, with the
//! detail to monitor (Activity or WBS).
use sam_commands::Command;
use sam_domain::{
    project_issues::IssuePriority,
    thresholds::{self as th, Detail, Parameter, Record, Status, Threshold, Unit, Window},
    workspace::ProjectDocument,
};

/// Every parameter a SAM threshold admits, in the order the window lists them: the four hour
/// forms, their four day forms, Duration % of Original, then the cost, schedule-cost and index forms.
pub const PARAMETERS: [Parameter; 18] = [
    Parameter::TotalFloatHours, Parameter::FreeFloatHours, Parameter::StartVarianceHours, Parameter::FinishVarianceHours,
    Parameter::TotalFloatDays, Parameter::FreeFloatDays, Parameter::StartVarianceDays, Parameter::FinishVarianceDays,
    Parameter::DurationPercentOfOriginal,
    Parameter::AccountingVariance, Parameter::CostVariance, Parameter::ScheduleVariance, Parameter::VarianceAtCompletion,
    Parameter::CostPercentOfPlanned, Parameter::CostPerformanceIndex, Parameter::CostVarianceIndex,
    Parameter::SchedulePerformanceIndex, Parameter::ScheduleVarianceIndex,
];

/// "Total float (hours)", "Cost performance index (ratio)".
pub fn parameter_words(parameter: Parameter) -> String {
    format!("{} ({})", parameter.label(), parameter.unit().name())
}

/// A bound or a stored value in the words the window shows: the unit with its places.
pub fn unit_words(unit: Unit) -> &'static str {
    match unit {
        Unit::Hours => "h",
        Unit::Days => "d",
        Unit::Money => "money",
        Unit::Percent => "%",
        Unit::Ratio => "ratio",
    }
}

#[derive(Debug, Clone)]
pub struct ThresholdDraft {
    pub id: String,
    pub parameter: Parameter,
    pub lower: String,
    pub upper: String,
    pub wbs_id: String,
    /// Detail to Monitor: false is Activity, true is WBS (one issue per WBS element).
    pub wbs_detail: bool,
    pub enabled: bool,
    pub priority: IssuePriority,
    /// The resource that owns the generated issues; empty is none.
    pub owner_resource_id: String,
    pub window_from: String,
    pub window_to: String,
    /// A saved Tracking layout; empty is none.
    pub tracking_layout: String,
    pub responsible_user: String,
    original: Option<Threshold>,
}

fn some(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() { None } else { Some(text.to_owned()) }
}

impl ThresholdDraft {
    pub fn new(original: Option<Threshold>, default_wbs: &str) -> Self {
        match original {
            Some(t) => Self {
                id: t.id.clone(),
                parameter: Parameter::parse(&t.parameter).unwrap_or(Parameter::TotalFloatHours),
                lower: t.lower.clone().unwrap_or_default(),
                upper: t.upper.clone().unwrap_or_default(),
                wbs_id: t.wbs_id.clone(),
                wbs_detail: t.detail == Detail::Wbs,
                enabled: t.status == Status::Enabled,
                priority: t.priority,
                owner_resource_id: t.owner_resource_id.clone().unwrap_or_default(),
                window_from: t.window.as_ref().and_then(|w| w.from.clone()).unwrap_or_default(),
                window_to: t.window.as_ref().and_then(|w| w.to.clone()).unwrap_or_default(),
                tracking_layout: t.tracking_layout.clone().unwrap_or_default(),
                responsible_user: t.responsible_user.clone().unwrap_or_default(),
                original: Some(t),
            },
            None => Self {
                id: String::new(),
                parameter: Parameter::TotalFloatHours,
                lower: String::new(),
                upper: String::new(),
                wbs_id: default_wbs.to_owned(),
                wbs_detail: false,
                enabled: true,
                priority: IssuePriority::Normal,
                owner_resource_id: String::new(),
                window_from: String::new(),
                window_to: String::new(),
                tracking_layout: String::new(),
                responsible_user: String::new(),
                original: None,
            },
        }
    }

    /// The threshold the fields describe.
    pub fn threshold(&self) -> Threshold {
        let window = (!self.window_from.trim().is_empty() || !self.window_to.trim().is_empty())
.then(|| Window { from: some(&self.window_from), to: some(&self.window_to) });
        Threshold {
            id: self.id.trim().to_owned(),
            parameter: self.parameter.name().to_owned(),
            lower: some(&self.lower),
            upper: some(&self.upper),
            detail: if self.wbs_detail { Detail::Wbs } else { Detail::Activity },
            wbs_id: self.wbs_id.clone(),
            status: if self.enabled { Status::Enabled } else { Status::Disabled },
            priority: self.priority,
            owner_resource_id: some(&self.owner_resource_id),
            window,
            tracking_layout: some(&self.tracking_layout),
            responsible_user: some(&self.responsible_user),
        }
    }

    pub fn changed(&self) -> bool {
        match &self.original {
            Some(original) => *original != self.threshold(),
            None => {
                !self.id.is_empty() || !self.lower.is_empty() || !self.upper.is_empty()
                    || self.parameter != Parameter::TotalFloatHours || self.wbs_detail || !self.enabled
                    || self.priority != IssuePriority::Normal || !self.owner_resource_id.is_empty()
                    || !self.window_from.is_empty() || !self.window_to.is_empty()
                    || !self.tracking_layout.is_empty() || !self.responsible_user.is_empty()
            }
        }
    }

    pub fn command(&self, doc: &ProjectDocument) -> Result<Command, String> {
        let records = th::edit_document(doc)?;
        if let Some(original) = &self.original {
            let kept = records.iter().any(|r| matches!(r, Record::Threshold(t) if t == original));
            if !kept {
                return Err("The threshold changed since editing began. Discard and select it again.".into());
            }
            if self.id.trim() != original.id {
                return Err("An existing threshold ID cannot be changed.".into());
            }
        }
        let threshold = self.threshold();
        threshold.validate()?;
        Ok(Command::SaveThreshold { threshold, replace: self.original.is_some() })
    }

    /// A removal only for the exact record the user selected for confirmation.
    pub fn removal_command(original: &Threshold, doc: &ProjectDocument) -> Result<Command, String> {
        let records = th::edit_document(doc)?;
        if !records.iter().any(|r| matches!(r, Record::Threshold(t) if t == original)) {
            return Err("The threshold changed since removal was requested. Select it again.".into());
        }
        Ok(Command::RemoveThreshold { id: original.id.clone() })
    }
}

/// The monitor window the Check button applies to every threshold, from its two texts.
/// Both empty means each threshold keeps its own window.
pub fn monitor_window(from: &str, to: &str) -> Result<Option<Window>, String> {
    let (from, to) = (some(from), some(to));
    if from.is_none() && to.is_none() {
        return Ok(None);
    }
    let window = Window { from, to };
    window.validate()?;
    Ok(Some(window))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_commands::{new_document, Session};

    fn project() -> Session {
        let mut session = Session::new(new_document("THD", "Threshold draft", "2160-01-01 08:00").unwrap()).unwrap();
        session.execute(Command::UpsertActivity { previous_id: None, id: "A1".into(), name: "Work".into(), wbs: "ROOT".into(), duration_hours: 8 }).unwrap();
        session
    }

    #[test]
    fn every_admitted_parameter_is_listed() {
        for parameter in PARAMETERS {
            assert_eq!(Parameter::parse(parameter.name()).unwrap(), parameter);
        }
        let names: std::collections::BTreeSet<_> = PARAMETERS.iter().map(|p| p.name()).collect();
        assert_eq!(names.len(), 18);
        assert!(PARAMETERS.contains(&Parameter::DurationPercentOfOriginal));
    }

    #[test]
    fn draft_builds_each_field_and_detects_stale_records() {
        let mut session = project();
        let wbs = session.document().input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
        let mut draft = ThresholdDraft::new(None, &wbs);
        assert!(!draft.changed());
        draft.id = "T-1".into();
        draft.parameter = Parameter::FinishVarianceDays;
        draft.lower = "-1".into();
        draft.upper = "3".into();
        draft.responsible_user = "planner".into();
        draft.wbs_detail = true;
        draft.window_from = "2160-01-01 08:00".into();
        assert!(draft.changed());
        let built = draft.threshold();
        assert_eq!(built.parameter, "finish_variance_days");
        assert_eq!(built.detail, Detail::Wbs);
        assert_eq!(built.responsible_user.as_deref(), Some("planner"));
        assert_eq!(built.window.as_ref().unwrap().to, None);
        session.execute(draft.command(session.document()).unwrap()).unwrap();
        let saved = match th::edit_document(session.document()).unwrap().remove(0) { Record::Threshold(t) => t, _ => panic!() };
        let mut editor = ThresholdDraft::new(Some(saved.clone()), &wbs);
        assert!(!editor.changed());
        editor.upper = "4".into();
        let mut concurrent = saved;
        concurrent.lower = Some("-2".into());
        session.execute(Command::SaveThreshold { threshold: concurrent, replace: true }).unwrap();
        assert!(editor.command(session.document()).unwrap_err().contains("changed since"));
        assert_eq!(editor.upper, "4");
    }

    #[test]
    fn monitor_window_needs_one_valid_date() {
        assert!(monitor_window("", "").unwrap().is_none());
        assert!(monitor_window("2160-02-01 08:00", "2160-01-01 08:00").is_err());
        assert_eq!(monitor_window("", "2160-02-01 08:00").unwrap().unwrap().to.as_deref(), Some("2160-02-01 08:00"));
        assert!(monitor_window("tomorrow", "").is_err());
    }
}
