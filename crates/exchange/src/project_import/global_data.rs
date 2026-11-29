//! Global data a database already holds when an XER is imported into it.
//!
//! The standard behaviour imports a file into a database, not into an empty space. A global record the file carries that the
//! database already has (same key) is not created a second time: import wizard
//! ("Modify Import Configuration", and the Global Data tab of the import template) gives each global data type an
//! import action, Insert New, Keep Existing, Update Existing or Do Not Import. The capture runs of the
//! Construction) and the standard behaviour kept that database's own "Standard 5 Day Workweek" (clndr_id 597, last changed
//! 2000-04-26 14:11, Monday to Friday 08:00-12:00 and 13:00-17:00) in place of the file's calendar of that name,
//! while creating every other global calendar of the file (Hotel Project, Standard 5 Day Workweek at 07:00; the
//! other ten calendars were inserted with new IDs). So the default is Keep Existing, matched by calendar name
//! among Global (CA_Base) calendars.
//!
//! SAM keeps no global calendar inside a project, so the caller supplies the records its workspace already holds
//! (`GlobalData`). The import consults them through `with_global_data`, which scopes them to the current thread, so
//! every preview entry point (single project, packet, retained source) applies the same rule without new
//! parameters. With nothing supplied the import behaves as before.
use super::calendar;
use sam_domain::schedule::Calendar;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// The Import Action of one global data type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalAction {
    /// The file's record is copied into a new record next to the existing one, which stays unchanged (the database:
    /// "copied into a new record and added to the database"); a record the database lacks is added. The project
    /// uses the file's data.
    InsertNew,
    /// Keeps existing data, never overwritten by the file; adds records the database lacks. The wizard default
    #[default]
    KeepExisting,
    /// Overwrites the existing record with the file's data; adds records the database lacks.
    UpdateExisting,
    /// Imports nothing of this type; the database's records are used. A record the database lacks does not
    /// exist for the project either.
    DoNotImport,
}

impl GlobalAction {
    /// The standard captions in the Modify Import Configuration dialog (the standard help writes "Do not Import").
    pub fn label(self) -> &'static str {
        match self {
            GlobalAction::InsertNew => "Insert New",
            GlobalAction::KeepExisting => "Keep Existing",
            GlobalAction::UpdateExisting => "Update Existing",
            GlobalAction::DoNotImport => "Do not Import",
        }
    }
    /// The choices in the order of the standard table of actions.
    pub const ALL: [GlobalAction; 4] = [GlobalAction::DoNotImport, GlobalAction::InsertNew, GlobalAction::KeepExisting, GlobalAction::UpdateExisting];
}

/// A global calendar the database holds, found by its name.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExistingCalendar {
    pub name: String,
    pub calendar: Calendar,
}

/// A currency the database holds (a CURRTYPE record), found by its short name (curr_short_name); `fields` are the
/// record's other columns as expected.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ExistingCurrency {
    pub short_name: String,
    pub fields: std::collections::BTreeMap<String, String>,
}

/// The action chosen for each global data type (File > Import's Modify Import Configuration choices).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlobalActions {
    pub calendars: GlobalAction,
    pub resources: GlobalAction,
    pub roles: GlobalAction,
    pub currencies: GlobalAction,
}

/// What the database already holds, and what to do on a match.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GlobalData {
    #[serde(default)]
    pub calendars: Vec<ExistingCalendar>,
    /// Resource short names (RSRC.rsrc_short_name, the standard resource ID).
    #[serde(default)]
    pub resources: Vec<String>,
    /// Role short names (ROLES.role_short_name).
    #[serde(default)]
    pub roles: Vec<String>,
    /// Currencies the database holds. The standard behaviour exports its own record for a currency of the file it already has: the
    /// currency name is the database's ("Dollar" in a new 25.12 database, "US Dollar" in 22.12's), not the file's.
    #[serde(default)]
    pub currencies: Vec<ExistingCurrency>,
    #[serde(default)]
    pub currency_action: GlobalAction,
    #[serde(default)]
    pub calendar_action: GlobalAction,
    #[serde(default)]
    pub resource_action: GlobalAction,
    #[serde(default)]
    pub role_action: GlobalAction,
}

/// What the import did with one global record the file carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalUse {
    /// `calendar`, `resource` or `role`.
    pub kind: String,
    pub key: String,
    /// `reused existing`, `updated existing`, `inserted new` or `not imported`.
    pub outcome: String,
    /// True when the existing record's data differs from the file's (reusing it changed values).
    #[serde(default)]
    pub differs: bool,
}

impl GlobalData {
    /// the Engineering and Construction industry. Its one global calendar is "Standard 5 Day Workweek"
    /// (8/40/172/2000 hours, no exceptions); it holds no resources and no roles (every exported capture lists only
    /// the file's own resources and roles).
    pub fn compat_new_database() -> Self {
        let weekly = calendar::weekly(&super::loading::default_calendar_data()).expect("the built-in calendar reads");
        let hours = sam_domain::schedule::Hours::from_whole;
        // The base currency's name is the new database's own, by release.
        let usd_name = sam_domain::compat_version::Profile::standalone().seed.usd_currency_name;
        Self {
            calendars: vec![ExistingCalendar {
                name: super::loading::DEFAULT_CALENDAR_NAME.into(),
                calendar: Calendar {
                    id: String::new(),
                    working_weekdays: weekly.weekdays,
                    work_intervals: weekly.intervals,
                    weekday_intervals: weekly.weekday_intervals,
                    exceptions: weekly.exceptions,
                    mspdi_exceptions: vec![],
                    hours_per_day: hours(8),
                    hours_per_week: hours(40),
                    hours_per_month: hours(172),
                    hours_per_year: hours(2000),
                    calendar_type: None,
                    base_calendar_id: None,
                    personal: false,
                },
            }],
            // Every currency of a new 25.12 database, in the standard order and numbering (project_import/database_seed.rs), the
            // base currency under the release's own name.
            currencies: super::database_seed::currencies(&super::database_seed::NEW_DATABASE_25_12_CURRENCIES).into_iter().map(|mut c| {
                if c.short_name == "USD" {
                    c.fields.insert("curr_type".to_owned(), usd_name.to_owned());
                }
                c
            }).collect(),
..Self::default()
        }
    }

    /// The database's currencies as a workspace holds them in its currency dictionary (Admin > Currencies), as CURRTYPE
    /// records: the base currency first, then the others in the dictionary's order, each with the standard curr_id when it is one
    /// of a new database's 17 (database_seed.rs) and the next free number otherwise. The symbol placeholder of a format is
    /// "#" in an XER ("$1.1" is "#1.1").
    pub fn currencies_of_dictionary(dictionary: &sam_domain::currencies::Dictionary) -> Vec<ExistingCurrency> {
        let seeded = |short: &str| {
            super::database_seed::NEW_DATABASE_25_12_CURRENCIES.iter().find(|row| row[8] == short).map(|row| row[0].to_owned())
        };
        let mut next = super::database_seed::NEW_DATABASE_25_12_CURRENCIES.iter().filter_map(|row| row[0].parse::<u32>().ok()).max().unwrap_or(0);
        let mut ordered: Vec<&sam_domain::currencies::Currency> = dictionary.currencies.iter().filter(|c| c.id == dictionary.base).collect();
        ordered.extend(dictionary.currencies.iter().filter(|c| c.id != dictionary.base));
        ordered
.into_iter()
.map(|c| {
                let curr_id = seeded(&c.id).unwrap_or_else(|| {
                    next += 1;
                    next.to_string()
                });
                let fields = [
                    ("curr_id", curr_id),
                    ("decimal_digit_cnt", c.appearance.decimal_places.to_string()),
                    ("curr_symbol", c.symbol.clone()),
                    ("decimal_symbol", c.appearance.decimal_symbol.clone()),
                    ("digit_group_symbol", c.appearance.digit_grouping_symbol.clone()),
                    ("pos_curr_fmt_type", c.appearance.positive_format.replace('$', "#")),
                    ("neg_curr_fmt_type", c.appearance.negative_format.replace('$', "#")),
                    ("curr_type", c.name.clone()),
                    ("curr_short_name", c.id.clone()),
                    ("group_digit_cnt", "3".to_owned()),
                    ("base_exch_rate", c.exchange_rate.clone()),
                ];
                ExistingCurrency { short_name: c.id.clone(), fields: fields.into_iter().map(|(k, v)| (k.to_owned(), v)).collect() }
            })
.collect()
    }

    pub fn with_actions(mut self, a: GlobalActions) -> Self {
        self.calendar_action = a.calendars;
        self.resource_action = a.resources;
        self.role_action = a.roles;
        self.currency_action = a.currencies;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.calendars.is_empty() && self.resources.is_empty() && self.roles.is_empty() && self.currencies.is_empty()
    }
}

thread_local! {
    static CURRENT: RefCell<Option<GlobalData>> = const { RefCell::new(None) };
}

/// Runs `f` with `data` as the database the import goes into. Nested calls restore the outer value.
pub fn with_global_data<T>(data: &GlobalData, f: impl FnOnce() -> T) -> T {
    let _scope = enter_global_data(data);
    f()
}

/// Restores the previous database when dropped.
pub struct GlobalDataScope(Option<GlobalData>);
impl Drop for GlobalDataScope {
    fn drop(&mut self) {
        CURRENT.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// Makes `data` the database the import goes into until the returned scope is dropped.
pub fn enter_global_data(data: &GlobalData) -> GlobalDataScope {
    GlobalDataScope(CURRENT.with(|c| c.replace(Some(data.clone()))))
}

/// The database the current thread's import or export goes into, to carry it to a worker thread.
pub fn current() -> Option<GlobalData> {
    CURRENT.with(|c| c.borrow().clone()).filter(|g| !g.is_empty())
}

/// The standard outcome for a record the database has (`existing`) or lacks.
pub(super) enum Decision {
    /// Use the database's record.
    UseExisting,
    /// Use the file's record, replacing the database's.
    UseFile,
    /// The record is new to the database.
    Insert,
    /// Not imported and not in the database.
    Missing,
}

pub(super) fn decide(action: GlobalAction, existing: bool) -> Decision {
    match (action, existing) {
        (GlobalAction::UpdateExisting, true) => Decision::UseFile,
        (GlobalAction::InsertNew, true) => Decision::Insert,
        (_, true) => Decision::UseExisting,
        (GlobalAction::DoNotImport, false) => Decision::Missing,
        (_, false) => Decision::Insert,
    }
}

/// A calculated export is what the standard behaviour writes after Schedule, and the standard behaviour writes its database's own currencies: the whole
/// CURRTYPE table of the database (every currency it holds, its order and its curr_id), the database's record for a
/// currency the file shares with it. A currency of
/// the file that the database lacks is not written, and what used it gets the database's base currency. Every curr_id
/// the file's tables hold is renumbered to the database's (RSRC.curr_id in the standard files). Only with Keep Existing, the default; the other actions leave the file's
/// table as it is.
pub(crate) fn conform_currencies(overlay: &mut crate::xer_overlay::Overlay<'_>) {
    let Some(globals) = current() else { return };
    if globals.currencies.is_empty() || !matches!(decide(globals.currency_action, true), Decision::UseExisting) {
        return;
    }
    let file_rows = overlay.rows("CURRTYPE");
    let short_of: std::collections::BTreeMap<String, String> = file_rows
.iter()
.map(|r| (r.get("curr_id").cloned().unwrap_or_default(), r.get("curr_short_name").cloned().unwrap_or_default()))
.collect();
    // The database's currencies first, then the file's others.
    let mut rows: Vec<crate::xer_calculated::Cells> = Vec::new();
    let mut new_id_of: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for known in &globals.currencies {
        let mut row: crate::xer_calculated::Cells = file_rows
.iter()
.find(|r| r.get("curr_short_name") == Some(&known.short_name))
.cloned()
.unwrap_or_default();
        for (field, value) in &known.fields {
            row.insert(field.clone(), value.clone());
        }
        new_id_of.insert(known.short_name.clone(), known.fields.get("curr_id").cloned().unwrap_or_default());
        rows.push(row);
    }
    overlay.replace("CURRTYPE", rows);
    let base_id = globals.currencies.first().and_then(|c| c.fields.get("curr_id")).cloned();
    for table in overlay.table_names() {
        if table == "CURRTYPE" {
            continue;
        }
        let mut cells = overlay.rows(&table);
        let mut changed = false;
        for row in &mut cells {
            let Some(old) = row.get("curr_id").filter(|v| !v.is_empty()).cloned() else { continue };
            // A currency the database lacks is not imported: The standard behaviour gives what used it the database's base currency
            // (dd-mixed-currency-01 to -03: GBP, the standard behaviour holds U.K., POUNDCREW is exported with curr_id 1).
            let new = short_of.get(&old).and_then(|short| new_id_of.get(short)).or(base_id.as_ref());
            if let Some(new) = new {
                if *new != old {
                    row.insert("curr_id".into(), new.clone());
                    changed = true;
                }
            }
        }
        if changed {
            overlay.replace(&table, cells);
        }
    }
}
