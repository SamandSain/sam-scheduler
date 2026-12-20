//! settings (plan D4). A read-only projection of the standard admin preferences, saved user and
//! global settings and column labels. Anything SAM does not recognise stays visible as
//! unsupported and is retained as read. Nothing here writes to the standard behaviour.

#[cfg(feature = "local-store")]
use sam_storage::compat_admin::{Grid, TableSet};
use serde::Serialize;
use std::collections::BTreeMap;

pub const UNVERIFIED: &[&str] = &[
    "precedence: a user's SETTINGS/USERSET row overrides the global row (user_id null), as assumed",
    "PREFER is a single database-wide row; with several rows SAM uses the lowest prefer_id",
    "which SETTINGS and USERSET namespaces change display or calculation: none is recognised yet",
    "where the database stores the industry and its terminology: ADMIN_CONFIG names containing industry or terminology are shown",
    "unit of PREFER hour counts: hours",
    "whether USERSET.userset_blob is text or binary, and its layout",
];

/// PREFER columns that change calculations or stored values (not just display).
const DATA_AFFECTING: &[&str] = &[
    "day_hr_cnt", "week_hr_cnt", "month_hr_cnt", "year_hr_cnt", "def_target_drtn_hr_cnt",
    "week_start_day_num", "complete_task_hrs_flag", "notstart_task_hrs_flag", "prestart_task_hrs_flag",
    "postend_task_hrs_flag", "ev_fix_cost_flag", "ev_user_pct", "ev_etc_user_value", "ev_compute_type",
    "ev_etc_compute_type", "curr_id", "tasksum_period_type", "trsrcsum_period_type", "task_code_len",
    "name_sep_char",
];
/// PREFER columns that change only how values are shown or labelled.
const DISPLAY: &[&str] = &[
    "hr_decimal_cnt", "year_char", "month_char", "week_char", "day_char", "hour_char", "minute_char",
    "phase_label", "ts_daily_flag", "rpt_header_1", "rpt_header_2", "rpt_header_3", "rpt_footer_1",
    "rpt_footer_2", "rpt_footer_3",
];
/// Never shown as a value: license and server data.
const WITHHELD: &[&str] = &["license_data", "exp_root_url"];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Data,
    Display,
    /// Not recognised: kept and shown as unsupported.
    Unsupported,
}

#[derive(Clone, Debug, Serialize)]
pub struct Preference {
    pub name: String,
    pub value: Option<String>,
    pub effect: Effect,
}

#[derive(Clone, Debug, Serialize)]
pub struct Scoped {
    /// None is the global (database-wide) value.
    pub user_id: Option<i64>,
    pub namespace: String,
    pub name: String,
    pub value: Option<String>,
    /// Size in bytes of the stored blob when USERSET holds one. The blob itself is retained, not decoded.
    pub blob_hex_len: Option<usize>,
    pub effect: Effect,
}

#[derive(Clone, Debug, Serialize)]
pub struct Label {
    pub table: String,
    pub column: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Settings {
    pub admin: Vec<Preference>,
    pub scoped: Vec<Scoped>,
    pub labels: Vec<Label>,
    /// ADMIN_CONFIG rows whose name mentions the industry or terminology, shown as read.
    pub industry_terms: Vec<Preference>,
    /// Counts of rows read from tables SAM only retains (USERDATA, ADMIN_CONFIG other rows).
    pub retained_rows: BTreeMap<String, usize>,
    pub missing_tables: Vec<String>,
    /// Hash of the data-affecting values. Dependent calculations bind to it.
    pub revision: String,
    pub unverified: Vec<&'static str>,
}

fn classify(name: &str) -> Effect {
    if DATA_AFFECTING.contains(&name) {
        Effect::Data
    } else if DISPLAY.contains(&name) {
        Effect::Display
    } else {
        Effect::Unsupported
    }
}

fn user(grid: &Grid, row: &[Option<String>]) -> Option<i64> {
    grid.get(row, "user_id")?.trim().parse().ok()
}

pub fn project(tables: &TableSet) -> Settings {
    let mut admin = Vec::new();
    if let Some(grid) = tables.grid("PREFER") {
        let mut rows = grid.active();
        rows.sort_by_key(|row| grid.get(row, "prefer_id").and_then(|v| v.parse::<i64>().ok()).unwrap_or(i64::MAX));
        if let Some(row) = rows.first() {
            for (index, field) in grid.fields.iter().enumerate() {
                if field == "prefer_id" || WITHHELD.contains(&field.as_str()) || field.starts_with("create_")
                    || field.starts_with("update_") || field.starts_with("delete_")
                {
                    continue;
                }
                admin.push(Preference {
                    name: field.clone(),
                    value: row.get(index).cloned().flatten(),
                    effect: classify(field),
                });
            }
        }
    }

    let mut scoped = Vec::new();
    for table in ["SETTINGS", "USERSET"] {
        if let Some(grid) = tables.grid(table) {
            for row in grid.active() {
                let blob = grid.get(row, "userset_blob").map(str::len);
                scoped.push(Scoped {
                    user_id: user(grid, row),
                    namespace: grid.get(row, "namespace").unwrap_or_default().to_owned(),
                    name: grid.get(row, "setting_name").unwrap_or_default().to_owned(),
                    value: grid.get(row, "setting_value").map(str::to_owned),
                    blob_hex_len: blob,
                    effect: Effect::Unsupported,
                });
            }
        }
    }

    let mut labels = Vec::new();
    if let Some(grid) = tables.grid("USERCOL") {
        for row in grid.active() {
            if let Some(label) = grid.get(row, "user_col_label") {
                labels.push(Label {
                    table: grid.get(row, "table_name").unwrap_or_default().to_owned(),
                    column: grid.get(row, "user_col_name").unwrap_or_default().to_owned(),
                    label: label.to_owned(),
                });
            }
        }
    }

    let mut industry_terms = Vec::new();
    let mut retained_rows = BTreeMap::new();
    if let Some(grid) = tables.grid("ADMIN_CONFIG") {
        let rows = grid.active();
        retained_rows.insert("ADMIN_CONFIG".to_owned(), rows.len());
        for row in rows {
            let name = grid.get(row, "config_name").unwrap_or_default();
            let lower = name.to_ascii_lowercase();
            if lower.contains("industry") || lower.contains("terminolog") {
                industry_terms.push(Preference {
                    name: name.to_owned(),
                    value: grid.get(row, "config_value").map(str::to_owned),
                    effect: Effect::Data,
                });
            }
        }
    }
    if let Some(grid) = tables.grid("USERDATA") {
        retained_rows.insert("USERDATA".to_owned(), grid.active().len());
    }

    let bound: Vec<(&str, &Option<String>)> = admin
.iter()
.filter(|p| p.effect == Effect::Data)
.map(|p| (p.name.as_str(), &p.value))
.chain(industry_terms.iter().map(|p| (p.name.as_str(), &p.value)))
.collect();
    let revision = sam_domain::sha256(serde_json::to_string(&bound).unwrap_or_default().as_bytes());

    Settings {
        admin,
        scoped,
        labels,
        industry_terms,
        retained_rows,
        missing_tables: tables.missing.clone(),
        revision,
        unverified: UNVERIFIED.to_vec(),
    }
}

impl Settings {
    /// One setting for a user: the user's own row, else the global row, else None.
    pub fn effective(&self, namespace: &str, name: &str, user_id: i64) -> Option<&Scoped> {
        let pick = |scope: Option<i64>| {
            self.scoped
.iter()
.find(|s| s.user_id == scope && s.namespace == namespace && s.name == name)
        };
        pick(Some(user_id)).or_else(|| pick(None))
    }

    pub fn admin_value(&self, name: &str) -> Option<&str> {
        self.admin.iter().find(|p| p.name == name)?.value.as_deref()
    }

    /// The label the standard behaviour shows for a column, when the database renames it.
    pub fn label(&self, table: &str, column: &str) -> Option<&str> {
        self.labels
.iter()
.find(|l| l.table.eq_ignore_ascii_case(table) && l.column.eq_ignore_ascii_case(column))
.map(|l| l.label.as_str())
    }
}
