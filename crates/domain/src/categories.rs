//! Admin Categories: the workspace-wide dictionaries behind Admin > Admin Categories. Baseline Types, Expense
//! Categories, WBS Category values, Document Categories, Document Status, Risk Categories and Notebook Topics.
//! (Units of Measure live in the currency dictionary.) One revisioned record per workspace; revision 0 is the
//! built-in set taken from the 22.12 release's defaults's own screens and is never stored. Row order is kept (Shift up and
//! Shift down), names are unique ignoring case, and a change that removes or renames a value still in use is
//! refused with the reason in plain words (the guard).
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const MAX_ROWS: usize = 1000;
pub const MAX_NAME_BYTES: usize = 256;

/// A Notebook Topic and the four levels it may be used at (EPS, Project, WBS, Activity check boxes).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct NotebookTopic {
    pub name: String,
    pub eps: bool,
    pub project: bool,
    pub wbs: bool,
    pub activity: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dictionary {
    pub baseline_types: Vec<String>,
    pub expense_categories: Vec<String>,
    /// The WBS category's own name (the edit beside the tab heading) and its values.
    pub wbs_category: String,
    pub wbs_values: Vec<String>,
    pub document_categories: Vec<String>,
    pub document_status: Vec<String>,
    pub risk_categories: Vec<String>,
    pub notebook_topics: Vec<NotebookTopic>,
}

fn strings(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|s| s.to_string()).collect()
}

fn topic(name: &str, flags: &str) -> NotebookTopic {
    let on = |i: usize| flags.as_bytes()[i] == b'Y';
    NotebookTopic { name: name.into(), eps: on(0), project: on(1), wbs: on(2), activity: on(3) }
}

impl Default for Dictionary {
    /// The values the 22.12 release shows. The Resolution and Review Comments level flags were
    /// read from small screenshots and are the least certain rows.
    fn default() -> Self {
        Self {
            baseline_types: strings(&["Customer Sign-Off", "Initial Plan", "Last Performance Update", "Management Sign-Off", "Mid-Project Status", "What-if Project Plan"]),
            expense_categories: strings(&["Administration", "Consulting", "Facilities", "Hardware", "Legal & Professional", "Manufacturing", "Materials", "Shipping", "Software", "Training", "Travel"]),
            wbs_category: "WBS Categories".into(),
            wbs_values: strings(&["Close-Out", "Commissioning / Delivery", "Design and Engineering", "Installation and Testing", "Implementation / Deployment", "Manufacturing / Production", "Needs Analysis / Requirements", "Procurement", "Project Management", "Project Planning", "Prototyping", "Quality Assurance", "Regulatory / Compliance", "Scope Definition", "Shutdown", "Startup"]),
            document_categories: strings(&["Bid Document", "Change Orders", "Contracts", "Cost/Benefit Analysis", "Detailed Design Specifications", "Drawings", "General Documents", "High-Level Design Specifications", "Insurance Forms", "Job Photos", "Letters", "Project Charter", "Project Scope", "Purchase Orders", "Regulatory/Compliance", "Requirements Specifications", "Specifications", "Spreadsheets", "Test Plans"]),
            document_status: strings(&["Approved", "Completed", "In Progress", "Not Started", "On Hold", "Rejected", "Under Review"]),
            risk_categories: strings(&["Financial", "Government/Regulatory Compliance", "New Requirements", "Project Facilities", "Requirement Changes", "Schedule", "Staffing", "Supplier", "Support & Funding", "System Performance", "Technology Integration", "Weather/Environmental Hazards"]),
            notebook_topics: vec![
                topic("Anticipated Problems", "YYYY"), topic("Core Requirements", "YYYY"), topic("Corrective Actions", "YYYY"),
                topic("Current Status", "YYYY"), topic("Customer Problem", "---Y"), topic("Description", "YY--"),
                topic("Entry Criteria", "YYYY"), topic("Estimation", "-YYY"), topic("Exit Criteria", "YYYY"),
                topic("Justification", "YY--"), topic("Lessons Learned", "YYYY"), topic("Metrics", "YYYY"),
                topic("Objectives", "YYYY"), topic("P3 Activity Log Info", "-Y-Y"), topic("Problems Encountered", "YYYY"),
                topic("Project Manager's Name", "YYY-"), topic("Project Objectives", "Y---"), topic("Project Rationale", "Y---"),
                topic("Purpose", "-YYY"), topic("Rationale", "YYYY"), topic("Recent Highlights", "YYYY"),
                topic("Recommendations", "YYYY"), topic("Resolution", "--YY"), topic("Review Comments", "--YY"),
                topic("Scope", "YYYY"), topic("Status Report", "YYYY"), topic("Tools / Techniques", "YYYY"),
                topic("Vendor Issues", "YYYY"), topic("Verification / Validation", "YYYY"), topic("WBS Description", "-YY-"),
            ],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Saved {
    pub revision: i64,
    pub dictionary: Dictionary,
}

impl Default for Saved {
    fn default() -> Self {
        Self { revision: 0, dictionary: Dictionary::default() }
    }
}

/// The complete new dictionary, saved only if the saved revision is still `expected_revision`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub dictionary: Dictionary,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plan {
    pub after: Saved,
    pub lines: Vec<String>,
}

/// Values that stored work still uses, supplied by the caller from the projects of the workspace. A value in
/// use cannot be removed or renamed; a notebook topic in use by activities cannot lose its Activity level.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Usage {
    #[serde(default)]
    pub baseline_types: BTreeSet<String>,
    #[serde(default)]
    pub expense_categories: BTreeSet<String>,
    #[serde(default)]
    pub wbs_values: BTreeSet<String>,
    #[serde(default)]
    pub document_categories: BTreeSet<String>,
    #[serde(default)]
    pub document_status: BTreeSet<String>,
    #[serde(default)]
    pub risk_categories: BTreeSet<String>,
    /// Topic names used by notes (at the Activity level).
    #[serde(default)]
    pub notebook_topics: BTreeSet<String>,
}

/// The rule every category name and value follows: 1 to `MAX_NAME_BYTES` bytes, no outer spaces, no control
/// characters. Also the rule for a WBS element's WBS category value (`wbs::validate_categories`).
pub fn valid_name(label: &str, name: &str) -> Result<(), String> {
    if name.is_empty() || name.trim() != name || name.len() > MAX_NAME_BYTES || name.chars().any(char::is_control) {
        return Err(format!(
            "{label} \"{name}\" needs 1 to {MAX_NAME_BYTES} bytes, no outer spaces and no control characters."
));
    }
    Ok(())
}

fn check_list<'a>(label: &str, names: impl Iterator<Item = &'a String>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for name in names {
        valid_name(label, name)?;
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("{label} \"{name}\" is listed twice (ignoring case)."));
        }
        count += 1;
        if count > MAX_ROWS {
            return Err(format!("{label} lists more than {MAX_ROWS} rows."));
        }
    }
    Ok(())
}

fn list_lines(label: &str, before: &[String], after: &[String], lines: &mut Vec<String>) {
    let lower = |rows: &[String]| rows.iter().map(|r| r.to_lowercase()).collect::<Vec<_>>();
    let (b, a) = (lower(before), lower(after));
    for (name, key) in after.iter().zip(&a) {
        if !b.contains(key) {
            lines.push(format!("{label}: add \"{name}\"."));
        }
    }
    for (name, key) in before.iter().zip(&b) {
        if !a.contains(key) {
            lines.push(format!("{label}: remove \"{name}\"."));
        }
    }
    for (name, key) in after.iter().zip(&a) {
        if let Some(i) = b.iter().position(|x| x == key)
            && before[i] != *name
        {
            lines.push(format!("{label}: change the spelling of \"{}\" to \"{name}\".", before[i]));
        }
    }
    let kept_before: Vec<&String> = b.iter().filter(|k| a.contains(k)).collect();
    let kept_after: Vec<&String> = a.iter().filter(|k| b.contains(k)).collect();
    if kept_before != kept_after {
        lines.push(format!("{label}: change the order of the rows."));
    }
}

fn levels(t: &NotebookTopic) -> String {
    let mut on = Vec::new();
    for (flag, level) in [(t.eps, "EPS"), (t.project, "Project"), (t.wbs, "WBS"), (t.activity, "Activity")] {
        if flag {
            on.push(level);
        }
    }
    if on.is_empty() { "no level".into() } else { on.join(", ") }
}

impl Dictionary {
    pub fn validate(&self) -> Result<(), String> {
        check_list("Baseline type", self.baseline_types.iter())?;
        check_list("Expense category", self.expense_categories.iter())?;
        valid_name("WBS category name", &self.wbs_category)?;
        check_list("WBS category value", self.wbs_values.iter())?;
        check_list("Document category", self.document_categories.iter())?;
        check_list("Document status", self.document_status.iter())?;
        check_list("Risk category", self.risk_categories.iter())?;
        check_list("Notebook topic", self.notebook_topics.iter().map(|t| &t.name))?;
        Ok(())
    }

    pub fn has_notebook_topic(&self, name: &str, activity_level: bool) -> bool {
        self.notebook_topics.iter().any(|t| t.name.eq_ignore_ascii_case(name) && (!activity_level || t.activity))
    }

    /// Plain-words lines naming every difference from `before` (empty when identical).
    pub fn differences(&self, before: &Dictionary) -> Vec<String> {
        let mut lines = Vec::new();
        list_lines("Baseline types", &before.baseline_types, &self.baseline_types, &mut lines);
        list_lines("Expense categories", &before.expense_categories, &self.expense_categories, &mut lines);
        if before.wbs_category != self.wbs_category {
            lines.push(format!("WBS category: rename \"{}\" to \"{}\".", before.wbs_category, self.wbs_category));
        }
        list_lines("WBS category values", &before.wbs_values, &self.wbs_values, &mut lines);
        list_lines("Document categories", &before.document_categories, &self.document_categories, &mut lines);
        list_lines("Document status", &before.document_status, &self.document_status, &mut lines);
        list_lines("Risk categories", &before.risk_categories, &self.risk_categories, &mut lines);
        let names = |d: &Dictionary| d.notebook_topics.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
        list_lines("Notebook topics", &names(before), &names(self), &mut lines);
        for t in &self.notebook_topics {
            if let Some(old) = before.notebook_topics.iter().find(|o| o.name.eq_ignore_ascii_case(&t.name))
                && (old.eps, old.project, old.wbs, old.activity) != (t.eps, t.project, t.wbs, t.activity)
            {
                lines.push(format!("Notebook topic \"{}\": levels change from {} to {}.", t.name, levels(old), levels(t)));
            }
        }
        lines
    }

    /// Reasons `self` (the new dictionary) cannot replace `before` while `usage` still holds. Empty means free.
    /// Only a value `before` holds and `self` drops (a removal or a rename) is refused: a value stored work uses
    /// that the dictionary never held (for example a WBS category read from an XER's PHASE table) does not block
    /// an unrelated change (UI-02).
    pub fn refusals(&self, before: &Dictionary, usage: &Usage) -> Vec<String> {
        let mut lines = Vec::new();
        let mut guard = |label: &str, held: &[String], kept: &[String], used: &BTreeSet<String>| {
            for name in used {
                let has = |list: &[String]| list.iter().any(|k| k.eq_ignore_ascii_case(name));
                if has(held) && !has(kept) {
                    lines.push(format!("{label} \"{name}\" is still assigned, so it cannot be removed or renamed."));
                }
            }
        };
        guard("Baseline type", &before.baseline_types, &self.baseline_types, &usage.baseline_types);
        guard("Expense category", &before.expense_categories, &self.expense_categories, &usage.expense_categories);
        guard("WBS category value", &before.wbs_values, &self.wbs_values, &usage.wbs_values);
        guard("Document category", &before.document_categories, &self.document_categories, &usage.document_categories);
        guard("Document status", &before.document_status, &self.document_status, &usage.document_status);
        guard("Risk category", &before.risk_categories, &self.risk_categories, &usage.risk_categories);
        // The same rule for notebook topics: a topic `before` holds that `self` drops, or that loses its Activity level,
        // is refused; a topic activity notes use that the dictionary never held (a file's own topic, or one saved
        // with a note) blocks nothing.
        for name in &usage.notebook_topics {
            let dropped = before.has_notebook_topic(name, false) && !self.has_notebook_topic(name, false);
            let lost_activity = before.has_notebook_topic(name, true) && !self.has_notebook_topic(name, true);
            if dropped || lost_activity {
                lines.push(format!("Notebook topic \"{name}\" is still used by activity notes, so it cannot be removed, renamed or lose its Activity level."));
            }
        }
        lines
    }
}

impl Saved {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 {
            return Err("A revision is not negative.".into());
        }
        self.dictionary.validate()
    }

    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        if change.expected_revision != self.revision {
            return Err(format!(
                "The Admin Categories are now at revision {}, not {}. Review them again.", self.revision, change.expected_revision
));
        }
        change.dictionary.validate()?;
        let lines = change.dictionary.differences(&self.dictionary);
        if lines.is_empty() {
            return Err("The Admin Categories already hold exactly these values.".into());
        }
        Ok(Plan { after: Saved { revision: self.revision + 1, dictionary: change.dictionary.clone() }, lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_set_is_the_captured_compat_set_and_valid() {
        let d = Dictionary::default();
        d.validate().unwrap();
        assert_eq!((d.baseline_types.len(), d.expense_categories.len(), d.wbs_values.len()), (6, 11, 16));
        assert_eq!((d.document_categories.len(), d.document_status.len(), d.risk_categories.len(), d.notebook_topics.len()), (19, 7, 12, 30));
        let customer = d.notebook_topics.iter().find(|t| t.name == "Customer Problem").unwrap();
        assert_eq!((customer.eps, customer.project, customer.wbs, customer.activity), (false, false, false, true));
    }

    #[test]
    fn names_are_unique_ignoring_case_and_trimmed() {
        let mut d = Dictionary::default();
        d.risk_categories.push("schedule".into());
        assert!(d.validate().is_err());
        d.risk_categories.pop();
        d.risk_categories.push(" Odd".into());
        assert!(d.validate().is_err());
        d.risk_categories.pop();
        d.document_status.push(String::new());
        assert!(d.validate().is_err());
    }

    #[test]
    fn plan_names_each_change_and_binds_the_revision() {
        let saved = Saved::default();
        let mut next = Dictionary::default();
        next.baseline_types.push("Final".into());
        next.document_status.swap(0, 1);
        next.notebook_topics[0].activity = false;
        let plan = saved.plan(&Change { expected_revision: 0, dictionary: next.clone() }).unwrap();
        assert_eq!(plan.after.revision, 1);
        assert!(plan.lines.iter().any(|l| l == "Baseline types: add \"Final\"."));
        assert!(plan.lines.iter().any(|l| l == "Document status: change the order of the rows."));
        assert!(plan.lines.iter().any(|l| l.contains("Anticipated Problems") && l.contains("EPS, Project, WBS, Activity to EPS, Project, WBS.")));
        assert!(saved.plan(&Change { expected_revision: 2, dictionary: next }).is_err());
        assert!(saved.plan(&Change { expected_revision: 0, dictionary: Dictionary::default() }).is_err(), "no change");
    }

    #[test]
    fn removing_or_renaming_a_value_in_use_is_refused() {
        let before = Dictionary::default();
        let mut after = before.clone();
        after.expense_categories.retain(|c| c != "Travel");
        after.notebook_topics[1].name = "Core Needs".into();
        let usage = Usage {
            expense_categories: ["Travel".to_string()].into(),
            notebook_topics: ["Core Requirements".to_string()].into(),
..Usage::default()
        };
        let lines = after.refusals(&before, &usage);
        assert_eq!(lines.len(), 2);
        assert!(after.refusals(&before, &Usage::default()).is_empty());
        let mut kept = before.clone();
        kept.notebook_topics[4].activity = false;
        let u = Usage { notebook_topics: ["Customer Problem".to_string()].into(), ..Usage::default() };
        assert_eq!(kept.refusals(&before, &u).len(), 1);
    }

    #[test]
    fn a_value_in_use_the_dictionary_never_held_does_not_block_a_change() {
        let before = Dictionary::default();
        let mut after = before.clone();
        after.baseline_types.push("Final".into());
        // "Environmental" came from an XER's PHASE table and was never an Admin Categories value.
        // "Site Diary" is a notebook topic a stored note uses that the Admin Categories never held.
        let usage = Usage { wbs_values: ["Environmental".to_string(), "Procurement".to_string()].into(),
            notebook_topics: ["Site Diary".to_string()].into(), ..Usage::default() };
        assert!(after.refusals(&before, &usage).is_empty());
        after.wbs_values.retain(|v| v != "Procurement");
        assert_eq!(after.refusals(&before, &usage), vec!["WBS category value \"Procurement\" is still assigned, so it cannot be removed or renamed.".to_string()]);
    }

    #[test]
    fn rows_are_kept_in_order_and_a_changed_spelling_is_named() {
        let before = Dictionary::default();
        let mut after = before.clone();
        after.risk_categories[0] = "FINANCIAL".into();
        let lines = after.differences(&before);
        assert_eq!(lines, vec!["Risk categories: change the spelling of \"Financial\" to \"FINANCIAL\".".to_string()]);
    }
}
