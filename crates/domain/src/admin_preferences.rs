//! Administrative preferences: the database-wide settings the standard behaviour keeps under Admin > Admin Preferences
//! (General, Data Limits, ID Lengths, Time Periods, Earned Value, Reports, Options, Rate Types,
//! Industry, Exception Site List). One revisioned record per workspace; revision 0 is the built-in
//! defaults and is never stored. Labels and defaults come from the release 22 capture
//! unless a limit is marked "SAM bound" in
//! the project documentation.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Weekday { Sunday, Monday, Tuesday, Wednesday, Thursday, Friday, Saturday }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PercentCompleteTechnique { ActivityPercentComplete, WbsMilestones, ZeroHundred, FiftyFifty, Custom }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EtcTechnique { RemainingCost, PfOne, PfOneOverCpi, PfOneOverCpiSpi, PfFixed }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BaselineEarnedValue { BudgetedPlannedDates, BudgetedCurrentDates }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SummaryInterval { Day, Week, Month, Quarter, Year }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CostSpread { Linear, Unit }

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Industry {
    EngineeringAndConstruction, Government, AerospaceAndDefense, HighTechnology,
    ManufacturingAndOthers, Utilities, OilAndGas,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct General {
    pub code_separator: String,
    pub first_day_of_week: Weekday,
    pub finish_date_filters_use_start_of_period: bool,
    pub default_duration_days: u32,
    pub password_policy_enabled: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub project_checker_enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DataLimits {
    pub eps_wbs_levels: u32,
    pub obs_levels: u32,
    pub resource_levels: u32,
    pub role_levels: u32,
    pub cost_account_levels: u32,
    pub activity_code_levels: u32,
    pub resource_code_levels: u32,
    pub project_code_levels: u32,
    pub role_code_levels: u32,
    pub assignment_code_levels: u32,
    pub activity_codes_per_project: u32,
    pub baselines_per_project: u32,
    pub baselines_copied_with_project: u32,
    pub financial_period_calendars: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct IdLengths {
    pub project: u32,
    pub wbs_code: u32,
    pub resource: u32,
    pub activity: u32,
    pub cost_account: u32,
    pub role: u32,
}

/// The IDs the ID Lengths tab limits (the 25.12 release help, "ID Lengths tab - Admin Preferences dialog box").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdKind { Project, Wbs, Resource, Activity, CostAccount, Role }

impl IdKind {
    fn words(self) -> (&'static str, &'static str) {
        match self {
            IdKind::Project => ("Project ID", "Project ID"),
            IdKind::Wbs => ("WBS code", "WBS Code"),
            IdKind::Resource => ("Resource ID", "Resource ID"),
            IdKind::Activity => ("Activity ID", "Activity ID"),
            IdKind::CostAccount => ("Cost account ID", "Cost Account ID"),
            IdKind::Role => ("Role ID", "Role ID"),
        }
    }
}

impl Default for IdLengths {
    /// The standard defaults: 20 characters for each.
    fn default() -> Self {
        Self { project: 20, wbs_code: 20, resource: 20, activity: 20, cost_account: 20, role: 20 }
    }
}

impl IdLengths {
    pub fn max(&self, kind: IdKind) -> u32 {
        match kind {
            IdKind::Project => self.project,
            IdKind::Wbs => self.wbs_code,
            IdKind::Resource => self.resource,
            IdKind::Activity => self.activity,
            IdKind::CostAccount => self.cost_account,
            IdKind::Role => self.role,
        }
    }

    /// An ID typed for a new record or a changed ID. The 25.12 release help, "Define maximum ID lengths": "If you
    /// change the maximum number of characters in a code length, your change only applies when you add new codes or
    /// edit existing codes", so IDs already stored are never checked.
    pub fn check(&self, kind: IdKind, id: &str) -> Result<(), String> {
        let (max, count) = (self.max(kind) as usize, id.chars().count());
        if matches!(kind, IdKind::Project) && (count == 0 || id.trim() != id) {
            if let Some(problem) = crate::workspace::new_id_character_problem("Project ID", id) {
                return Err(problem);
            }
            return Err(format!("Enter a Project ID of 1 to {max} characters without outer spaces, as set in Admin Preferences, ID Lengths. Nothing was saved."));
        }
        if count > max {
            let (subject, setting) = kind.words();
            return Err(format!(
                "{subject} {id:?} has {count} characters; Admin Preferences, ID Lengths allows {max} ({setting} maximum characters). Nothing was saved."
));
        }
        Ok(())
    }

    /// Every ID `after` holds that `before` did not (each added record and each changed ID; every ID of a new
    /// project), checked by kind.
    pub fn check_new_ids(&self, before: Option<&crate::workspace::ProjectDocument>, after: &crate::workspace::ProjectDocument) -> Result<(), String> {
        for kind in KINDS {
            let had = before.map(|doc| ids(doc, kind)).unwrap_or_default();
            for id in ids(after, kind).difference(&had) {
                self.check(kind, id)?;
            }
        }
        Ok(())
    }

    /// Whether every ID of the document fits, so that nothing has to be compared with what was saved before.
    pub fn fit(&self, doc: &crate::workspace::ProjectDocument) -> bool {
        KINDS.into_iter().all(|kind| ids(doc, kind).into_iter().all(|id| self.check(kind, id).is_ok()))
    }

    /// `check_new_ids` against the document of a saved revision, read as JSON (the shared server's head).
    pub fn check_new_ids_saved(&self, before: &serde_json::Value, after: &crate::workspace::ProjectDocument) -> Result<(), String> {
        for kind in KINDS {
            let had = saved_ids(before, kind);
            for id in ids(after, kind) {
                if !had.contains(id) {
                    self.check(kind, id)?;
                }
            }
        }
        Ok(())
    }
}

const KINDS: [IdKind; 6] = [IdKind::Project, IdKind::Wbs, IdKind::Activity, IdKind::Resource, IdKind::CostAccount, IdKind::Role];

/// `ids` of a saved document's JSON.
fn saved_ids(doc: &serde_json::Value, kind: IdKind) -> BTreeSet<&str> {
    use serde_json::Value;
    fn rows<'a>(doc: &'a Value, pointer: &str) -> &'a [Value] {
        doc.pointer(pointer).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
    }
    match kind {
        IdKind::Project => doc.pointer("/input/project/id").and_then(Value::as_str).into_iter().collect(),
        IdKind::Wbs => rows(doc, "/input/wbs").iter().filter(|w| w.get("parent").is_some_and(|p| !p.is_null())).filter_map(|w| w.get("id").and_then(Value::as_str)).collect(),
        IdKind::Activity => rows(doc, "/input/activities").iter().filter_map(|a| a.get("id").and_then(Value::as_str)).collect(),
        IdKind::Resource => rows(doc, "/resource_directory").iter().filter_map(|r| r.get("id").and_then(Value::as_str)).collect(),
        IdKind::CostAccount => tagged_ids(rows(doc, "/cost_accounts"), "sam_cost_account_v1"),
        IdKind::Role => tagged_ids(rows(doc, "/resource_details"), "sam_resource_role_v1"),
    }
}

/// The document's IDs of one kind.
fn ids(doc: &crate::workspace::ProjectDocument, kind: IdKind) -> BTreeSet<&str> {
    match kind {
        IdKind::Project => BTreeSet::from([doc.input.project.id.as_str()]),
        // The project's own WBS node is the project (codes it with the Project ID), not a WBS code.
        IdKind::Wbs => doc.input.wbs.iter().filter(|w| w.parent.is_some()).map(|w| w.id.as_str()).collect(),
        IdKind::Activity => doc.input.activities.iter().map(|a| a.id.as_str()).collect(),
        IdKind::Resource => doc.resource_directory.iter().map(|r| r.id.as_str()).collect(),
        IdKind::CostAccount => tagged_ids(&doc.cost_accounts, "sam_cost_account_v1"),
        IdKind::Role => tagged_ids(&doc.resource_details, "sam_resource_role_v1"),
    }
}

fn tagged_ids<'a>(rows: &'a [serde_json::Value], tag: &str) -> BTreeSet<&'a str> {
    rows.iter()
.filter(|row| row.get("kind").and_then(serde_json::Value::as_str) == Some(tag))
.filter_map(|row| row.get("id").and_then(serde_json::Value::as_str))
.collect()
}

/// Hours are kept in tenths of an hour so the values stay exact (8.0 is 80).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TimePeriods {
    pub hours_per_day_tenths: u32,
    pub hours_per_week_tenths: u32,
    pub hours_per_month_tenths: u32,
    pub hours_per_year_tenths: u32,
    pub use_assigned_calendar: bool,
    pub minutes_abbreviation: String,
    pub hours_abbreviation: String,
    pub days_abbreviation: String,
    pub weeks_abbreviation: String,
    pub months_abbreviation: String,
    pub years_abbreviation: String,
}

/// The performance factor is kept in hundredths (0.88 is 88).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct EarnedValue {
    pub percent_complete: PercentCompleteTechnique,
    pub custom_percent: u32,
    pub etc: EtcTechnique,
    pub performance_factor_hundredths: u32,
    pub baseline_calculation: BaselineEarnedValue,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ReportSet {
    pub header: String,
    pub footer: String,
    pub custom: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Options {
    pub summarize_by_calendar: bool,
    pub wbs_level_interval: SummaryInterval,
    pub assignment_level_interval: SummaryInterval,
    pub summarize_by_financial_period: bool,
    pub online_help_url: String,
    pub always_launch_online_help: bool,
    pub security_warning_extensions: String,
    pub cost_spread: CostSpread,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub site: String,
    pub enabled: bool,
}

/// One database an administrator marked as a test database: a name for people and the
/// fingerprint SAM reads from the database (`sam_commands::compat_database::database_fingerprint`).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TestDatabase {
    pub name: String,
    pub fingerprint: String,
}

/// databases: every rule of these writes is unverified until a capture on a disposable database.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CompatCoreWrites {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_databases: Vec<TestDatabase>,
}

/// The most test databases one workspace or server lists.
pub const MAX_TEST_DATABASES: usize = 20;

impl CompatCoreWrites {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.test_databases.len() > MAX_TEST_DATABASES {
            return Err(format!("List at most {MAX_TEST_DATABASES} source test databases."));
        }
        let mut seen = std::collections::BTreeSet::new();
        for db in &self.test_databases {
            if db.name.trim().is_empty() || db.name.chars().count() > 100 || db.name.chars().any(char::is_control) {
                return Err("Name each source test database (1 to 100 characters).".into());
            }
            if db.fingerprint.len() != 64 || !db.fingerprint.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) {
                return Err(format!("The fingerprint of {} is not one SAM gave (64 lowercase hexadecimal characters).", db.name));
            }
            if !seen.insert(db.fingerprint.as_str()) {
                return Err(format!("{} is listed twice.", db.name));
            }
        }
        Ok(())
    }
    /// True when core writes are on and this database fingerprint is marked as a test database.
    pub fn allows(&self, fingerprint: &str) -> bool {
        self.enabled && self.test_databases.iter().any(|db| db.fingerprint == fingerprint)
    }
}

///, decision 1: "committing asks a person every time; an admin switch can allow agent commits on chosen
/// projects"). OFF by default: the list is empty and every agent Commit asks a person. Only Admin Preferences change
/// it (the shared server needs Edit Admin Preferences), and agents never reach administration.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct AgentCommits {
    /// Project IDs, exactly as the projects are named.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<String>,
}

/// The most projects one workspace or server lets agents commit on without asking.
pub const MAX_AGENT_COMMIT_PROJECTS: usize = 200;

impl AgentCommits {
    pub fn is_default(&self) -> bool {
        self.projects.is_empty()
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.projects.len() > MAX_AGENT_COMMIT_PROJECTS {
            return Err(format!("List at most {MAX_AGENT_COMMIT_PROJECTS} projects agents may commit on without asking."));
        }
        let mut seen = BTreeSet::new();
        for id in &self.projects {
            if id.is_empty() || id.trim() != id || id.chars().count() > 40 || id.chars().any(char::is_control) {
                return Err(format!("\"{id}\" is not a Project ID (1 to 40 characters, not padded) for agents to commit on without asking."));
            }
            if !seen.insert(id.as_str()) {
                return Err(format!("Project {id} is listed twice for agents to commit on without asking."));
            }
        }
        Ok(())
    }
    /// True when an administrator listed this project: an agent may commit on it without asking a person.
    pub fn allows(&self, project: &str) -> bool {
        self.projects.iter().any(|id| id == project)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub general: General,
    pub data_limits: DataLimits,
    pub id_lengths: IdLengths,
    pub time_periods: TimePeriods,
    pub earned_value: EarnedValue,
    /// First, second and third set.
    pub reports: [ReportSet; 3],
    pub options: Options,
    /// The five user-defined titles of cost_per_qty.. cost_per_qty5, in that order.
    pub rate_types: [String; 5],
    pub industry: Industry,
    pub exception_sites: Vec<Site>,
    #[serde(default, skip_serializing_if = "crate::obs::ImportPolicy::is_default")]
    pub xer_responsible_manager: crate::obs::ImportPolicy,
    /// D2 core-table writes into databases: OFF by default; older rows omit it.
    #[serde(default, skip_serializing_if = "CompatCoreWrites::is_default", rename = "enterprise_core_writes")]
    pub compat_core_writes: CompatCoreWrites,
    /// Projects agents may commit on without asking a person: OFF by
    /// default (empty); older rows omit it.
    #[serde(default, skip_serializing_if = "AgentCommits::is_default")]
    pub agent_commits: AgentCommits,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub revision: i64,
    pub settings: Settings,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub expected_revision: i64,
    pub settings: Settings,
}

/// The default titles of the five rate types, as the standard grid shows them.
pub const RATE_TYPE_DEFAULT_TITLES: [&str; 5] =
    ["cost_per_qty", "cost_per_qty2", "cost_per_qty3", "cost_per_qty4", "cost_per_qty5"];

impl Default for Settings {
    fn default() -> Self {
        let set = |n: u8| ReportSet {
            header: format!("Header {n}"), footer: format!("Footer {n}"), custom: format!("User Variable {n}"),
        };
        Settings {
            xer_responsible_manager: Default::default(),
            compat_core_writes: Default::default(),
            agent_commits: Default::default(),
            general: General {
                code_separator: ".".into(),
                first_day_of_week: Weekday::Sunday,
                finish_date_filters_use_start_of_period: false,
                default_duration_days: 5,
                password_policy_enabled: false,
                project_checker_enabled: false,
            },
            data_limits: DataLimits {
                eps_wbs_levels: 10, obs_levels: 10, resource_levels: 10, role_levels: 20,
                cost_account_levels: 10, activity_code_levels: 10, resource_code_levels: 20,
                project_code_levels: 10, role_code_levels: 20, assignment_code_levels: 20,
                activity_codes_per_project: 10, baselines_per_project: 10,
                baselines_copied_with_project: 3, financial_period_calendars: 10,
            },
            id_lengths: IdLengths::default(),
            time_periods: TimePeriods {
                hours_per_day_tenths: 80, hours_per_week_tenths: 400,
                hours_per_month_tenths: 1720, hours_per_year_tenths: 20000,
                use_assigned_calendar: true,
                minutes_abbreviation: "n".into(), hours_abbreviation: "h".into(), days_abbreviation: "d".into(),
                weeks_abbreviation: "w".into(), months_abbreviation: "m".into(), years_abbreviation: "y".into(),
            },
            earned_value: EarnedValue {
                percent_complete: PercentCompleteTechnique::ActivityPercentComplete,
                custom_percent: 6,
                etc: EtcTechnique::RemainingCost,
                performance_factor_hundredths: 88,
                baseline_calculation: BaselineEarnedValue::BudgetedPlannedDates,
            },
            reports: [set(1), set(2), set(3)],
            options: Options {
                summarize_by_calendar: true,
                wbs_level_interval: SummaryInterval::Week,
                assignment_level_interval: SummaryInterval::Week,
                summarize_by_financial_period: false,
                online_help_url: "https://github.com/SamandSain/sam-scheduler/blob/main/docs/getting-started.md".into(),
                always_launch_online_help: true,
                security_warning_extensions: ".exe,.com,.bat,.cmd,.vbs,.js,.msi".into(),
                cost_spread: CostSpread::Linear,
            },
            rate_types: ["Price / Unit", "Price / Unit2", "Price / Unit3", "Price / Unit4", "Price / Unit5"].map(String::from),
            industry: Industry::EngineeringAndConstruction,
            exception_sites: Vec::new(),
        }
    }
}

impl Default for Preferences {
    fn default() -> Self { Preferences { revision: 0, settings: Settings::default() } }
}

fn text(label: &str, value: &str, max: usize) -> Result<(), String> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err(format!("{label} must not be empty, padded or contain control characters."));
    }
    if value.chars().count() > max {
        return Err(format!("{label} must be at most {max} characters."));
    }
    Ok(())
}

fn range(label: &str, value: u32, low: u32, high: u32) -> Result<(), String> {
    if (low..=high).contains(&value) { Ok(()) } else { Err(format!("{label} must be between {low} and {high}.")) }
}

/// Plain-words reason a password does not meet the policy, or Ok. The rule is the one states on
/// the General tab: at least 8 characters, at least one number and one letter.
pub fn password_meets_policy(password: &str) -> Result<(), String> {
    if password.chars().count() < 8 {
        return Err("The password policy requires at least 8 characters.".into());
    }
    if !password.chars().any(|c| c.is_alphabetic()) || !password.chars().any(|c| c.is_ascii_digit()) {
        return Err("The password policy requires at least one letter and one number.".into());
    }
    Ok(())
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        self.compat_core_writes.validate()?;
        self.agent_commits.validate()?;
        let g = &self.general;
        if g.code_separator.chars().count() != 1 || g.code_separator.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err("Code Separator must be exactly one visible character.".into());
        }
        range("Default Duration", g.default_duration_days, 1, 999)?;
        let d = &self.data_limits;
        for (label, v) in [
            ("EPS/WBS tree maximum levels", d.eps_wbs_levels), ("OBS tree maximum levels", d.obs_levels),
            ("Resources tree maximum levels", d.resource_levels), ("Role tree maximum levels", d.role_levels),
            ("Cost Account tree maximum levels", d.cost_account_levels),
            ("Activity Code tree maximum levels", d.activity_code_levels),
            ("Resource Code tree maximum levels", d.resource_code_levels),
            ("Project Code tree maximum levels", d.project_code_levels),
            ("Role Code tree maximum levels", d.role_code_levels),
            ("Assignment Code tree maximum levels", d.assignment_code_levels),
        ] { range(label, v, 1, 25)?; }
        range("Maximum activity codes per project", d.activity_codes_per_project, 1, 500)?;
        range("Maximum baselines per project", d.baselines_per_project, 1, 99)?;
        range("Maximum baselines copied with project", d.baselines_copied_with_project, 0, 99)?;
        if d.baselines_copied_with_project > d.baselines_per_project {
            return Err("Maximum baselines copied with project cannot exceed the maximum baselines per project.".into());
        }
        range("Maximum Financial Period Calendars", d.financial_period_calendars, 1, 99)?;
        let i = &self.id_lengths;
        for (label, v) in [
            ("Project ID maximum characters", i.project), ("WBS Code maximum characters", i.wbs_code),
            ("Resource ID maximum characters", i.resource), ("Activity ID maximum characters", i.activity),
            ("Cost Account ID maximum characters", i.cost_account), ("Role ID maximum characters", i.role),
        ] { range(label, v, 1, 40)?; }
        let t = &self.time_periods;
        range("Hours/Day", t.hours_per_day_tenths, 1, 240)?;
        range("Hours/Week", t.hours_per_week_tenths, 1, 1680)?;
        range("Hours/Month", t.hours_per_month_tenths, 1, 7440)?;
        range("Hours/Year", t.hours_per_year_tenths, 1, 87840)?;
        if !(t.hours_per_day_tenths <= t.hours_per_week_tenths
            && t.hours_per_week_tenths <= t.hours_per_month_tenths
            && t.hours_per_month_tenths <= t.hours_per_year_tenths)
        {
            return Err("Hours per day, week, month and year must not shrink from one period to the next.".into());
        }
        let abbreviations = [
            ("Minutes", &t.minutes_abbreviation), ("Hours", &t.hours_abbreviation), ("Days", &t.days_abbreviation),
            ("Weeks", &t.weeks_abbreviation), ("Months", &t.months_abbreviation), ("Years", &t.years_abbreviation),
        ];
        let mut seen = BTreeSet::new();
        for (label, v) in abbreviations {
            text(&format!("{label} abbreviation"), v, 3)?;
            if !seen.insert(v.to_lowercase()) {
                return Err(format!("{label} abbreviation \"{v}\" is already used by another time period."));
            }
        }
        let e = &self.earned_value;
        range("Custom % Complete", e.custom_percent, 0, 100)?;
        range("PF", e.performance_factor_hundredths, 1, 10000)?;
        for (n, set) in self.reports.iter().enumerate() {
            let n = n + 1;
            text(&format!("Header Label {n}"), &set.header, 60)?;
            text(&format!("Footer Label {n}"), &set.footer, 60)?;
            text(&format!("Custom Label {n}"), &set.custom, 60)?;
        }
        let o = &self.options;
        if !o.summarize_by_calendar && !o.summarize_by_financial_period {
            return Err("Select at least one summarization period: by calendar or by financial period.".into());
        }
        text("Online Help URL", &o.online_help_url, 512)?;
        if !(o.online_help_url.starts_with("https://") || o.online_help_url.starts_with("http://")) {
            return Err("The online help URL must start with http:// or https://.".into());
        }
        if !o.security_warning_extensions.is_empty() {
            text("Document security file types", &o.security_warning_extensions, 512)?;
            for ext in o.security_warning_extensions.split(',') {
                if ext.len() < 2 || !ext.starts_with('.') || ext.chars().any(|c| c.is_whitespace()) {
                    return Err(format!("Document security file type \"{ext}\" must look like .ext."));
                }
            }
        }
        let mut titles = BTreeSet::new();
        for (n, title) in self.rate_types.iter().enumerate() {
            text(&format!("Rate type {} title", RATE_TYPE_DEFAULT_TITLES[n]), title, 40)?;
            if !titles.insert(title.to_lowercase()) {
                return Err(format!("Rate type title \"{title}\" is used twice."));
            }
        }
        if self.exception_sites.len() > 500 {
            return Err("The Exception Site List holds at most 500 sites.".into());
        }
        let mut sites = BTreeSet::new();
        for s in &self.exception_sites {
            text("Exception site", &s.site, 255)?;
            if !sites.insert(s.site.to_lowercase()) {
                return Err(format!("Exception site \"{}\" is listed twice.", s.site));
            }
        }
        Ok(())
    }

    /// Every setting as a (label, value) row, in the order of the Admin Preferences tabs.
    pub fn rows(&self) -> Vec<(String, String)> {
        fn yes(b: bool) -> String { if b { "on".into() } else { "off".into() } }
        fn tenths(v: u32) -> String { format!("{}.{}", v / 10, v % 10) }
        let mut r: Vec<(String, String)> = Vec::new();
        let mut put = |k: &str, v: String| r.push((k.to_string(), v));
        put("XER Import: Responsible Manager", self.xer_responsible_manager.label().into());
        put("Enterprise databases: Write activities, relationships, assignments, WBS, resources and roles", yes(self.compat_core_writes.enabled));
        put(
            "Enterprise databases: Marked test databases",
            if self.compat_core_writes.test_databases.is_empty() {
                "none".into()
            } else {
                self.compat_core_writes.test_databases.iter().map(|db| format!("{} ({})", db.name, &db.fingerprint[..db.fingerprint.len().min(12)])).collect::<Vec<_>>().join(", ")
            },
);
        put(
            "Agents: Projects agents may commit on without asking a person",
            if self.agent_commits.projects.is_empty() { "none".into() } else { self.agent_commits.projects.join(", ") },
);
        let g = &self.general;
        put("General: Code Separator", g.code_separator.clone());
        put("General: First day of week", format!("{:?}", g.first_day_of_week));
        put("General: Finish date filters use start of Current Date, Week, and Month", yes(g.finish_date_filters_use_start_of_period));
        put("General: Default Duration", format!("{} days", g.default_duration_days));
        put("General: Enable password policy", yes(g.password_policy_enabled));
        put("General: Enable Project Checker", yes(g.project_checker_enabled));
        let d = &self.data_limits;
        for (k, v) in [
            ("EPS/WBS tree maximum levels", d.eps_wbs_levels), ("OBS tree maximum levels", d.obs_levels),
            ("Resources tree maximum levels", d.resource_levels), ("Role tree maximum levels", d.role_levels),
            ("Cost Account tree maximum levels", d.cost_account_levels),
            ("Activity Code tree maximum levels", d.activity_code_levels),
            ("Resource Code tree maximum levels", d.resource_code_levels),
            ("Project Code tree maximum levels", d.project_code_levels),
            ("Role Code tree maximum levels", d.role_code_levels),
            ("Assignment Code tree maximum levels", d.assignment_code_levels),
            ("Maximum activity codes per project", d.activity_codes_per_project),
            ("Maximum baselines per project", d.baselines_per_project),
            ("Maximum baselines copied with project", d.baselines_copied_with_project),
            ("Maximum Financial Period Calendars", d.financial_period_calendars),
        ] { put(&format!("Data Limits: {k}"), v.to_string()); }
        let i = &self.id_lengths;
        for (k, v) in [
            ("Project ID maximum characters", i.project), ("WBS Code maximum characters", i.wbs_code),
            ("Resource ID maximum characters", i.resource), ("Activity ID maximum characters", i.activity),
            ("Cost Account ID maximum characters", i.cost_account), ("Role ID maximum characters", i.role),
        ] { put(&format!("ID Lengths: {k}"), v.to_string()); }
        let t = &self.time_periods;
        put("Time Periods: Hours/Day", tenths(t.hours_per_day_tenths));
        put("Time Periods: Hours/Week", tenths(t.hours_per_week_tenths));
        put("Time Periods: Hours/Month", tenths(t.hours_per_month_tenths));
        put("Time Periods: Hours/Year", tenths(t.hours_per_year_tenths));
        put("Time Periods: Use assigned calendar to specify the number of work hours for each time period", yes(t.use_assigned_calendar));
        for (k, v) in [
            ("Minutes", &t.minutes_abbreviation), ("Hours", &t.hours_abbreviation), ("Days", &t.days_abbreviation),
            ("Weeks", &t.weeks_abbreviation), ("Months", &t.months_abbreviation), ("Years", &t.years_abbreviation),
        ] { put(&format!("Time Periods: {k} abbreviation"), v.clone()); }
        let e = &self.earned_value;
        put("Earned Value: Technique for computing performance percent complete", format!("{:?}", e.percent_complete));
        put("Earned Value: Custom % Complete", e.custom_percent.to_string());
        put("Earned Value: Technique for computing Estimate to Complete (ETC)", format!("{:?}", e.etc));
        put("Earned Value: PF", format!("{}.{:02}", e.performance_factor_hundredths / 100, e.performance_factor_hundredths % 100));
        put("Earned Value: When calculating earned value from a baseline use", format!("{:?}", e.baseline_calculation));
        for (n, set) in self.reports.iter().enumerate() {
            let n = n + 1;
            put(&format!("Reports: Header Label {n}"), set.header.clone());
            put(&format!("Reports: Footer Label {n}"), set.footer.clone());
            put(&format!("Reports: Custom Label {n}"), set.custom.clone());
        }
        let o = &self.options;
        put("Options: Summarize by calendar", yes(o.summarize_by_calendar));
        put("Options: WBS Level", format!("{:?}", o.wbs_level_interval));
        put("Options: Resource/Role Assignment Level", format!("{:?}", o.assignment_level_interval));
        put("Options: Summarize by financial period", yes(o.summarize_by_financial_period));
        put("Options: Online Help URL", o.online_help_url.clone());
        put("Options: Always launch Online Help for the F1 shortcut key and context-sensitive help", yes(o.always_launch_online_help));
        put("Options: Document Security file types", o.security_warning_extensions.clone());
        put("Options: Spread cost based on", format!("{:?}", o.cost_spread));
        for (n, title) in self.rate_types.iter().enumerate() {
            put(&format!("Rate Types: {}", RATE_TYPE_DEFAULT_TITLES[n]), title.clone());
        }
        put("Industry", format!("{:?}", self.industry));
        for s in &self.exception_sites {
            put(&format!("Exception Site List: {}", s.site), format!("enabled {}", yes(s.enabled)));
        }
        r
    }
}

/// A reviewed change: the preferences it would produce and its plain-words lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub after: Preferences,
    pub lines: Vec<String>,
}

impl Preferences {
    pub fn validate(&self) -> Result<(), String> {
        if self.revision < 0 { return Err("Invalid Admin Preferences revision.".into()); }
        if self.revision == 0 && self.settings != Settings::default() {
            return Err("Admin Preferences revision 0 must be the built-in defaults.".into());
        }
        self.settings.validate()
    }

    /// Review a change without saving it: the result, or the plain-words reason it is refused.
    pub fn plan(&self, change: &Change) -> Result<Plan, String> {
        if change.expected_revision != self.revision {
            return Err(format!("Admin Preferences revision conflict: currently {}.", self.revision));
        }
        change.settings.validate().map_err(|e| format!("{e} Nothing was saved."))?;
        if change.settings == self.settings {
            return Err("This change would leave the Admin Preferences exactly as they are.".into());
        }
        let after = Preferences {
            revision: self.revision.checked_add(1).ok_or("Admin Preferences revisions exhausted.")?,
            settings: change.settings.clone(),
        };
        let (old, new) = (self.settings.rows(), after.settings.rows());
        let old_of = |k: &str| old.iter().find(|(l, _)| l == k).map(|(_, v)| v.clone());
        let mut lines = Vec::new();
        for (k, v) in &new {
            match old_of(k) {
                Some(was) if &was == v => {}
                Some(was) => lines.push(format!("{k}: \"{was}\" becomes \"{v}\".")),
                None => lines.push(format!("{k}: added as \"{v}\".")),
            }
        }
        for (k, v) in &old {
            if !new.iter().any(|(l, _)| l == k) {
                lines.push(format!("{k}: \"{v}\" is removed."));
            }
        }
        lines.push(format!("Admin Preferences revision {} becomes {}.", self.revision, after.revision));
        Ok(Plan { after, lines })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(f: impl FnOnce(&mut Settings)) -> Change {
        let mut settings = Settings::default();
        f(&mut settings);
        Change { expected_revision: 0, settings }
    }

    #[test]
    fn defaults_are_valid_and_match_the_compat_capture() {
        let p = Preferences::default();
        p.validate().unwrap();
        let s = &p.settings;
        assert_eq!(s.general.code_separator, ".");
        assert_eq!(s.time_periods.hours_per_month_tenths, 1720);
        assert_eq!(s.data_limits.role_levels, 20);
        assert_eq!(s.reports[2].custom, "User Variable 3");
        assert_eq!(s.rate_types[4], "Price / Unit5");
    }

    #[test]
    fn an_empty_project_id_uses_the_configured_maximum() {
        let mut lengths = Preferences::default().settings.id_lengths;
        lengths.project = 17;
        for id in ["", "  ", "123456789012345678"] {
            let error = lengths.check(IdKind::Project, id).unwrap_err();
            assert!(error.contains("17") && !error.contains("40"), "{error}");
        }
    }

    #[test]
    fn plan_lists_each_changed_setting_and_bumps_the_revision() {
        let p = Preferences::default();
        let plan = p.plan(&change(|s| {
            s.general.first_day_of_week = Weekday::Monday;
            s.time_periods.hours_per_day_tenths = 75;
            s.exception_sites.push(Site { site: "intranet.example".into(), enabled: true });
        })).unwrap();
        assert_eq!(plan.after.revision, 1);
        assert!(plan.lines.iter().any(|l| l.starts_with("General: First day of week: \"Sunday\" becomes \"Monday\"")));
        assert!(plan.lines.iter().any(|l| l.contains("Hours/Day: \"8.0\" becomes \"7.5\"")));
        assert!(plan.lines.iter().any(|l| l.contains("Exception Site List: intranet.example: added")));
        assert_eq!(plan.lines.len(), 4);
    }

    #[test]
    fn refuses_each_unsafe_change_in_plain_words() {
        let p = Preferences::default();
        let refused = |c: Change| p.plan(&c).unwrap_err();
        assert!(refused(change(|_| {})).contains("exactly as they are"));
        let mut stale = change(|s| s.general.default_duration_days = 6);
        stale.expected_revision = 3;
        assert!(refused(stale).contains("revision conflict"));
        assert!(refused(change(|s| s.general.code_separator = "..".into())).contains("one visible character"));
        assert!(refused(change(|s| s.data_limits.baselines_copied_with_project = 11)).contains("cannot exceed"));
        assert!(refused(change(|s| s.time_periods.hours_per_week_tenths = 50)).contains("must not shrink"));
        assert!(refused(change(|s| s.time_periods.days_abbreviation = "H".into())).contains("already used"));
        assert!(refused(change(|s| { s.options.summarize_by_calendar = false; })).contains("at least one summarization"));
        assert!(refused(change(|s| s.options.online_help_url = "ftp://x".into())).contains("http"));
        assert!(refused(change(|s| s.options.security_warning_extensions = ".exe,com".into())).contains("look like .ext"));
        assert!(refused(change(|s| s.rate_types[1] = "price / unit".into())).contains("used twice"));
        assert!(refused(change(|s| s.reports[0].header = " Padded".into())).contains("padded"));
        assert!(refused(change(|s| s.exception_sites = vec![
            Site { site: "A.example".into(), enabled: true }, Site { site: "a.EXAMPLE".into(), enabled: false }])).contains("listed twice"));
        assert!(refused(change(|s| s.id_lengths.activity = 41)).contains("between 1 and 40"));
    }

    #[test]
    fn password_policy_states_reference_rule() {
        assert!(password_meets_policy("abcdefg1").is_ok());
        assert!(password_meets_policy("abc1").unwrap_err().contains("8 characters"));
        assert!(password_meets_policy("abcdefgh").unwrap_err().contains("letter and one number"));
        assert!(password_meets_policy("12345678").unwrap_err().contains("letter and one number"));
    }

    #[test]
    fn unknown_fields_are_refused() {
        let mut v = serde_json::to_value(Settings::default()).unwrap();
        v["general"]["surprise"] = true.into();
        assert!(serde_json::from_value::<Settings>(v).is_err());
    }
}

#[cfg(test)]
mod compat_core_writes_tests {
    use super::*;

    #[test]
    fn core_writes_are_off_by_default_and_need_a_marked_database() {
        let settings = Settings::default();
        assert!(!settings.compat_core_writes.enabled);
        let fingerprint = "a".repeat(64);
        assert!(!settings.compat_core_writes.allows(&fingerprint));
        let on = CompatCoreWrites { enabled: true, test_databases: vec![TestDatabase { name: "Disposable 25.12".into(), fingerprint: fingerprint.clone() }] };
        assert!(on.validate().is_ok());
        assert!(on.allows(&fingerprint));
        assert!(!on.allows(&"b".repeat(64)));
        let off = CompatCoreWrites { enabled: false, ..on.clone() };
        assert!(!off.allows(&fingerprint));
    }

    #[test]
    fn a_marked_database_needs_a_name_and_a_sam_fingerprint() {
        let bad = |name: &str, fingerprint: &str| CompatCoreWrites {
            enabled: true, test_databases: vec![TestDatabase { name: name.into(), fingerprint: fingerprint.into() }],
        }.validate().is_err();
        assert!(bad("", &"a".repeat(64)));
        assert!(bad("Test", "abc"));
        assert!(bad("Test", &"A".repeat(64)));
        let twice = CompatCoreWrites { enabled: true, test_databases: vec![
            TestDatabase { name: "One".into(), fingerprint: "c".repeat(64) },
            TestDatabase { name: "Two".into(), fingerprint: "c".repeat(64) },
        ] };
        assert!(twice.validate().is_err());
    }

    #[test]
    fn preferences_saved_before_core_writes_read_with_them_off() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        assert!(value.get("enterprise_core_writes").is_none(), "the default is not written");
        value.as_object_mut().unwrap().remove("enterprise_core_writes");
        let read: Settings = serde_json::from_value(value).unwrap();
        assert!(read.compat_core_writes.is_default());
    }
}

#[cfg(test)]
mod agent_commits_tests {
    use super::*;

    #[test]
    fn agents_ask_a_person_by_default_and_skip_it_only_on_listed_projects() {
        let settings = Settings::default();
        assert!(settings.agent_commits.is_default());
        assert!(!settings.agent_commits.allows("P1000"), "off by default: every agent Commit asks a person");
        let value = serde_json::to_value(&settings).unwrap();
        assert!(value.get("agent_commits").is_none(), "the default is not written, so older rows read the same");
        let on = AgentCommits { projects: vec!["P1000".into(), "Night Updates".into()] };
        on.validate().unwrap();
        assert!(on.allows("P1000") && on.allows("Night Updates"));
        assert!(!on.allows("p1000") && !on.allows("P1001"), "exactly the listed Project IDs");
    }

    #[test]
    fn the_list_is_checked_and_changing_it_is_a_reviewed_admin_preferences_change() {
        let bad = |ids: &[&str]| AgentCommits { projects: ids.iter().map(|id| id.to_string()).collect() }.validate().is_err();
        assert!(bad(&[""]));
        assert!(bad(&[" P1"]));
        assert!(bad(&[&"X".repeat(41)]));
        assert!(bad(&["P1", "P1"]));
        assert!(bad(&(0..=MAX_AGENT_COMMIT_PROJECTS).map(|n| format!("P{n}")).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>()));
        let mut settings = Settings::default();
        settings.agent_commits.projects.push("P1000".into());
        let plan = Preferences::default().plan(&Change { expected_revision: 0, settings }).unwrap();
        assert!(plan.lines.iter().any(|l| l.starts_with("Agents: Projects agents may commit on without asking a person: \"none\" becomes \"P1000\"")));
    }
}
