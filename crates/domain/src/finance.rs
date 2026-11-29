//! Bounded native project finance inputs; no postings or inferred enterprise defaults.
use crate::{costs::Money, workspace::ProjectDocument};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Project,
    Wbs { id: String },
}
impl Scope {
    pub fn key(&self) -> String {
        match self {
            Self::Project => "project".into(),
            Self::Wbs { id } => format!("wbs:{id}"),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Technique {
    Manual,
    ZeroHundred,
    FiftyFifty,
    CustomStart { percent: String },
    /// Percent complete from the weights of the WBS's milestones whose activity is completed.
    WbsMilestones,
    /// ev_compute_type EC_PctCmp_Spread): an activity with a curve or manual buckets on an assignment takes its Units %
    /// Complete (`crate::earned_value::curve_percent`), every other activity its entered percent as under `Manual`.
    ResourceCurves,
}

/// ETC policy explicitly saved for the activities owned by one WBS.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EtcPolicy {
    #[default]
    Remaining,
    BudgetRate,
    InverseCpi,
    InverseCpiSpi,
    Fixed { hundredths: u32 },
}

/// Highest milestone weight (the standard behaviour keeps weights as whole numbers).
pub const MAX_MILESTONE_WEIGHT: u32 = 100_000;

// ---- The standard earned value settings of a WBS element in its files ----
//
// The standard behaviour keeps each WBS element's earned value settings (the WBS Earned Value tab; the project's own element holds the
// project's) in PROJWBS ev_compute_type, ev_user_pct, ev_etc_compute_type and ev_etc_user_value, and in XML in the
// WBS (and Project) elements EarnedValueComputeType, EarnedValueUserPercent, EarnedValueETCComputeType and
// EarnedValueETCUserValue. The codes are the ones SAM's XML writer maps (exchange compat_xml.rs EV_COMPUTE / EV_ETC).
// Every XER release layout the 25.12 release writes (5.0 to 25.12) carries the four columns with the same values (evidence

/// PROJWBS.ev_compute_type of the standard new element and of SAM's `Technique::Manual` (Activity percent complete).
pub const COMPAT_DEFAULT_COMPUTE: &str = "EC_Cmp_pct";
/// PROJWBS.ev_etc_compute_type of the standard new element and of SAM's `EtcPolicy::Remaining`.
pub const COMPAT_DEFAULT_ETC: &str = "EE_Rem_hr";

impl Technique {
    /// The standard ev_compute_type code.
    pub fn compat_code(&self) -> &'static str {
        match self {
            Self::Manual => COMPAT_DEFAULT_COMPUTE,
            Self::ZeroHundred => "EC_0_100",
            Self::FiftyFifty => "EC_50_50",
            Self::CustomStart { .. } => "EC_User_pct",
            Self::WbsMilestones => "EC_WBS_pct",
            Self::ResourceCurves => "EC_PctCmp_Spread",
        }
    }

    /// The technique of a code; Custom percent complete takes its percent from `user_percent` (ev_user_pct).
    pub fn from_compat(code: &str, user_percent: &str) -> Result<Self, String> {
        Ok(match code.trim() {
            "" | COMPAT_DEFAULT_COMPUTE => Self::Manual,
            "EC_0_100" => Self::ZeroHundred,
            "EC_50_50" => Self::FiftyFifty,
            "EC_User_pct" => {
                let percent = plain_decimal(user_percent.trim());
                crate::earned_value::validate_percentage(&percent)
.map_err(|e| format!("Custom percent complete {:?}: {e}", user_percent.trim()))?;
                Self::CustomStart { percent }
            }
            "EC_WBS_pct" => Self::WbsMilestones,
            "EC_PctCmp_Spread" => Self::ResourceCurves,
            other => return Err(format!("{other:?} is not one of the performance percent complete techniques")),
        })
    }

    /// The percent the standard behaviour writes in ev_user_pct for this technique (Custom percent complete only).
    pub fn compat_user_percent(&self) -> Option<&str> {
        match self {
            Self::CustomStart { percent } => Some(percent),
            _ => None,
        }
    }
}

impl EtcPolicy {
    /// The standard ev_etc_compute_type code.
    pub fn compat_code(self) -> &'static str {
        match self {
            Self::Remaining => COMPAT_DEFAULT_ETC,
            Self::BudgetRate => "EE_PF_1",
            Self::InverseCpi => "EE_PF_cpi",
            Self::InverseCpiSpi => "EE_PF_cpi_spi",
            Self::Fixed { .. } => "EE_PF_user",
        }
    }

    /// The policy of a code; PF = Custom Value takes its factor from `user_value` (ev_etc_user_value), 0.01 to 100
    /// with at most two decimals.
    pub fn from_compat(code: &str, user_value: &str) -> Result<Self, String> {
        Ok(match code.trim() {
            "" | COMPAT_DEFAULT_ETC => Self::Remaining,
            "EE_PF_1" => Self::BudgetRate,
            "EE_PF_cpi" => Self::InverseCpi,
            "EE_PF_cpi_spi" => Self::InverseCpiSpi,
            "EE_PF_user" => {
                let text = plain_decimal(user_value.trim());
                let (digits, scale) =
                    crate::costs::decimal(&text).map_err(|e| format!("PF = Custom Value {:?}: {e}", user_value.trim()))?;
                let hundredths = 2u32
.checked_sub(scale)
.and_then(|shift| digits.checked_mul(10u128.pow(shift)))
.filter(|v| (1..=10_000).contains(v))
.ok_or_else(|| {
                        format!("PF = Custom Value {:?} is not a factor from 0.01 to 100 with at most two decimals", user_value.trim())
                    })?;
                Self::Fixed { hundredths: hundredths as u32 }
            }
            other => return Err(format!("{other:?} is not one of SAM's estimate to complete techniques")),
        })
    }

    /// The factor the standard behaviour writes in ev_etc_user_value for PF = Custom Value ("0.88", "1.5", "2").
    pub fn compat_user_value(self) -> Option<String> {
        match self {
            Self::Fixed { hundredths } => {
                let (whole, part) = (hundredths / 100, hundredths % 100);
                Some(match part {
                    0 => whole.to_string(),
                    p if p % 10 == 0 => format!("{whole}.{}", p / 10),
                    p => format!("{whole}.{p:02}"),
                })
            }
            _ => None,
        }
    }
}

/// A decimal without trailing fraction zeros ("6.0" is "6", "12.50" is "12.5"); other text is returned as it is.
fn plain_decimal(text: &str) -> String {
    match text.split_once('.') {
        Some((whole, part))
            if !whole.is_empty() && whole.bytes().all(|b| b.is_ascii_digit()) && part.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let part = part.trim_end_matches('0');
            if part.is_empty() { whole.to_owned() } else { format!("{whole}.{part}") }
        }
        _ => text.to_owned(),
    }
}

/// The standard four PROJWBS cells for one element's settings, in the order ev_compute_type, ev_user_pct, ev_etc_compute_type,
/// ev_etc_user_value; the user values are blank unless the technique uses them.
pub fn compat_cells(technique: &Technique, etc: EtcPolicy) -> [(&'static str, String); 4] {
    [
        ("ev_compute_type", technique.compat_code().to_owned()),
        ("ev_user_pct", technique.compat_user_percent().unwrap_or_default().to_owned()),
        ("ev_etc_compute_type", etc.compat_code().to_owned()),
        ("ev_etc_user_value", etc.compat_user_value().unwrap_or_default()),
    ]
}

/// The technique record the standard four values give for a WBS element, or None for the standard new-element values (Activity percent
/// complete, ETC = remaining), which SAM stores as no record. A value SAM cannot read is passed to `note` and taken as
/// The standard default (the import keeps it in the original file).
pub fn record_from_compat(
    wbs_id: &str, compute: &str, user_percent: &str, etc: &str, etc_value: &str, note: &mut dyn FnMut(String),
) -> Option<Record> {
    let technique = Technique::from_compat(compute, user_percent).unwrap_or_else(|e| {
        note(e);
        Technique::Manual
    });
    let etc = EtcPolicy::from_compat(etc, etc_value).unwrap_or_else(|e| {
        note(e);
        EtcPolicy::Remaining
    });
    if matches!(technique, Technique::Manual) && etc == EtcPolicy::Remaining {
        return None;
    }
    Some(Record::WbsTechnique { wbs_id: wbs_id.to_owned(), technique, etc: (etc != EtcPolicy::Remaining).then_some(etc) })
}

/// The document holds a WBS technique record (read from a file or saved in SAM).
pub fn has_techniques(doc: &ProjectDocument) -> bool {
    doc.finance.iter().any(|v| v["kind"] == "sam_wbs_ev_technique_v1")
}

/// Each WBS element's saved technique and ETC policy (`Record::WbsTechnique`), by WBS ID.
pub fn techniques(doc: &ProjectDocument) -> Result<BTreeMap<String, (Technique, EtcPolicy)>, String> {
    if !has_techniques(doc) {
        return Ok(BTreeMap::new());
    }
    Ok(read(doc)?
.into_iter()
.filter_map(|r| match r {
            Record::WbsTechnique { wbs_id, technique, etc } => Some((wbs_id, (technique, etc.unwrap_or_default()))),
            _ => None,
        })
.collect())
}

/// A fresh read of the retained file's techniques (keyed by the file's WBS codes), keyed by the document's current codes.
pub fn techniques_in_current_codes(
    doc: &ProjectDocument, file: &BTreeMap<String, (Technique, EtcPolicy)>,
) -> BTreeMap<String, (Technique, EtcPolicy)> {
    doc.input.wbs.iter().filter_map(|w| file.get(doc.wbs_source_code(&w.id)).map(|t| (w.id.clone(), t.clone()))).collect()
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub enum Record {
    #[serde(rename = "sam_funding_source_v1")]
    Source {
        id: String,
        name: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
        /// The enterprise funding source dictionary entry this source stands for (RESOURCES-012); absent when none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enterprise_id: Option<String>,
    },
    #[serde(rename = "sam_project_funding_v1")]
    Funding {
        source_id: String,
        amount: Money,
        /// Explicit share of the project's funding, in percent (RESOURCES-012); absent when unset.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        share_percent: Option<String>,
    },
    #[serde(rename = "sam_budget_v1")]
    Budget {
        scope: Scope,
        #[serde(deserialize_with = "Option::deserialize")]
        original: Option<Money>,
        #[serde(deserialize_with = "Option::deserialize")]
        current: Option<Money>,
    },
    #[serde(rename = "sam_spending_plan_v1")]
    Spending {
        id: String,
        scope: Scope,
        date: String,
        amount: Money,
        #[serde(deserialize_with = "Option::deserialize")]
        period_id: Option<String>,
    },
    /// FIN-BUDGET-2: a benefit plan amount on a date, beside the spending plan (Benefit Plan, WBSBUDG.benefit_cost).
    #[serde(rename = "sam_benefit_plan_v1")]
    Benefit {
        id: String,
        scope: Scope,
        date: String,
        amount: Money,
        #[serde(deserialize_with = "Option::deserialize")]
        period_id: Option<String>,
    },
    #[serde(rename = "sam_financial_calendar_v1")]
    Calendar {
        id: String,
        name: String,
        /// The standard Default financial period calendar (Admin > Financial Period Calendars): the one a project takes when it is
        /// created or imported. At most one calendar of a project is the default.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        default: bool,
    },
    #[serde(rename = "sam_financial_period_v1")]
    Period {
        id: String,
        calendar_id: String,
        name: String,
        start: String,
        end: String,
    },
    #[serde(rename = "sam_period_performance_v1")]
    PeriodPerformance {
        period_id: String,
        data_date: String,
        rows: Vec<crate::finance_periods::PeriodRow>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        activities: Vec<crate::finance_periods::ActivityRow>,
    },
    #[serde(rename = "sam_wbs_ev_technique_v1")]
    WbsTechnique {
        wbs_id: String,
        technique: Technique,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etc: Option<EtcPolicy>,
    },
    /// Independently authored estimates for this exact scope.
    #[serde(rename = "sam_independent_etc_v1")]
    IndependentEtc {
        scope: Scope,
        labor_hours: Option<String>,
        cost: Option<Money>,
    },
    /// One signed change to a budget with a status (RESOURCES-013); see `finance_budget`.
    #[serde(rename = "sam_budget_log_v1")]
    BudgetLog {
        id: String,
        scope: Scope,
        date: String,
        currency: String,
        amount: String,
        status: crate::finance_budget::LogStatus,
        #[serde(deserialize_with = "Option::deserialize")]
        responsible: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        reason: Option<String>,
    },
    /// A scope's current budget spread over the periods of one financial calendar (RESOURCES-013).
    #[serde(rename = "sam_budget_spread_v1")]
    BudgetSpread { scope: Scope, calendar_id: String, first_period: String, last_period: String },
    /// A weighted WBS milestone: done when its activity is completed.
    #[serde(rename = "sam_wbs_milestone_v1")]
    WbsMilestone {
        id: String,
        wbs_id: String,
        name: String,
        weight: u32,
        #[serde(deserialize_with = "Option::deserialize")]
        activity_id: Option<String>,
    },
    /// X7: a WBS element's planned quantity of one resource (or role) in weekly/monthly buckets (WBSRSRC_QTY).
    /// Kept apart from assignment actuals and spread results; nothing here feeds a calculation.
    #[serde(rename = "sam_wbs_resource_qty_v1")]
    WbsResourceQty {
        wbs_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resource_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role_id: Option<String>,
        rows: Vec<WbsQtyRow>,
    },
}
/// One WBSRSRC_QTY bucket. `week_start`, `month_start` (`YYYY-MM-DD`) and `qty` are the standard required columns;
/// `period_id1/2` name SAM financial periods (the standard behaviour `fin_dates_id1/2`) with their `qty1/2`. `source` keeps the file's
/// own cells (original `wbsrsrc_id`, `fin_dates_id1/2` as written, any unfamiliar column) so nothing is discarded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WbsQtyRow {
    pub week_start: String,
    pub month_start: String,
    pub qty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_id1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qty1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_id2: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qty2: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub source: BTreeMap<String, String>,
}
fn validate_wbs_qty(rows: &[WbsQtyRow], periods: &BTreeSet<&str>) -> Result<(), String> {
    if rows.is_empty() || rows.len() > 5_000 {
        return Err("A WBS resource quantity holds 1 to 5000 buckets".into());
    }
    let mut seen = BTreeSet::new();
    for r in rows {
        date(&r.week_start)?;
        date(&r.month_start)?;
        if !seen.insert((r.week_start.as_str(), r.month_start.as_str())) {
            return Err("A WBS quantity repeats a week/month bucket".into());
        }
        for q in [Some(&r.qty), r.qty1.as_ref(), r.qty2.as_ref()].into_iter().flatten() {
            crate::costs::decimal(q)?;
        }
        for p in [r.period_id1.as_ref(), r.period_id2.as_ref()].into_iter().flatten() {
            if !periods.contains(p.as_str()) {
                return Err("A WBS quantity bucket references an unknown financial period".into());
            }
        }
        if r.source.len() > 64 || r.source.iter().any(|(k, v)| k.len() > 64 || v.len() > 4096 || v.chars().any(char::is_control)) {
            return Err("A WBS quantity bucket carries too many or oversized source cells".into());
        }
    }
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Save { record: Record, replace: bool },
    Remove { key: String },
    /// Store a financial period's performance from the assignments' current actuals.
    StorePeriod {
        period_id: String,
        replace: bool,
        /// Filled by the Session from the calculated project; a caller leaves it out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        figures: Option<crate::finance_periods::Figures>,
    },
}
impl Record {
    pub fn key(&self) -> String {
        match self {
            Self::Source { id, .. } => format!("source:{id}"),
            Self::Funding { source_id, .. } => format!("funding:{source_id}"),
            Self::Budget { scope, .. } => format!("budget:{}", scope.key()),
            Self::Spending { id, .. } => format!("spending:{id}"),
            Self::Benefit { id, .. } => format!("benefit:{id}"),
            Self::Calendar { id, .. } => format!("calendar:{id}"),
            Self::Period { id, .. } => format!("period:{id}"),
            Self::PeriodPerformance { period_id, .. } => format!("performance:{period_id}"),
            Self::WbsTechnique { wbs_id, .. } => format!("technique:{wbs_id}"),
            Self::IndependentEtc { scope, .. } => format!("independent_etc:{}", scope.key()),
            Self::WbsMilestone { id, .. } => format!("milestone:{id}"),
            Self::WbsResourceQty { wbs_id, resource_id, role_id, .. } => match (resource_id, role_id) {
                (Some(r), _) => format!("wbs_qty:{wbs_id}:resource:{r}"),
                (None, r) => format!("wbs_qty:{wbs_id}:role:{}", r.as_deref().unwrap_or_default()),
            },
            Self::BudgetLog { id, .. } => format!("budgetlog:{id}"),
            Self::BudgetSpread { scope, .. } => format!("spread:{}", scope.key()),
        }
    }
}
fn known(v: &serde_json::Value) -> bool {
    matches!(
        v["kind"].as_str(),
        Some(
            "sam_funding_source_v1"
                | "sam_project_funding_v1"
                | "sam_budget_v1"
                | "sam_spending_plan_v1"
                | "sam_benefit_plan_v1"
                | "sam_financial_calendar_v1"
                | "sam_financial_period_v1"
                | "sam_period_performance_v1"
                | "sam_wbs_ev_technique_v1"
                | "sam_independent_etc_v1"
                | "sam_wbs_milestone_v1"
                | "sam_budget_log_v1"
                | "sam_budget_spread_v1"
                | "sam_wbs_resource_qty_v1"
)
)
}
pub fn read(doc: &ProjectDocument) -> Result<Vec<Record>, String> {
    doc.finance
.iter()
.map(|v| {
            serde_json::from_value(v.clone()).map_err(|_| {
                "Unknown or malformed finance record retained; editing/report unavailable".into()
            })
        })
.collect()
}
pub fn date(s: &str) -> Result<chrono::NaiveDate, String> {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
.map_err(|_| "Finance dates require YYYY-MM-DD in1900..2200")?;
    if d.format("%Y-%m-%d").to_string() != s || !(1900..=2200).contains(&d.year()) {
        return Err("Finance dates require YYYY-MM-DD in1900..2200".into());
    }
    Ok(d)
}
fn id(s: &str) -> Result<(), String> {
    crate::expenses::identity(s).map_err(|_| {
        "Finance IDs require1-40 ASCII letters, digits, dots, underscores or hyphens".into()
    })
}
fn name(s: &str) -> Result<(), String> {
    if s.trim().is_empty() || s.len() > 256 || s.chars().any(char::is_control) {
        return Err("Finance names require1-256 UTF-8 bytes without control characters".into());
    }
    Ok(())
}
pub fn validate(doc: &ProjectDocument) -> Result<(), String> {
    if doc.finance.is_empty() {
        return Ok(());
    }
    // Financial calendars, periods and stored period performance may sit beside a retained source (its export adds
    // FINTMPL, FINDATES, TASKFIN and TRSRCFIN), and so may the WBS earned value technique records the import read from
    // document, costs::require_edit); every other finance record needs a native document.
    let period_kinds = |v: &serde_json::Value| {
        matches!(
            v["kind"].as_str(),
            Some("sam_financial_calendar_v1" | "sam_financial_period_v1" | "sam_period_performance_v1" | "sam_wbs_ev_technique_v1")
)
    };
    if (doc.source_xer.is_some() || doc.original_source_xer.is_some()) && !doc.finance.iter().all(period_kinds) {
        return Err(
            "Local finance records require a native SAM document; retained source is unchanged"
.into(),
);
    }
    let rows = doc
.finance
.iter()
.filter(|v| known(v))
.map(|v| serde_json::from_value::<Record>(v.clone()).map_err(|e| e.to_string()))
.collect::<Result<Vec<_>, _>>()?;
    let sources: BTreeMap<_, _> = rows
.iter()
.filter_map(|r| {
            if let Record::Source { id, parent_id, .. } = r {
                Some((id.as_str(), parent_id.as_deref()))
            } else {
                None
            }
        })
.collect();
    let calendars: BTreeSet<_> = rows
.iter()
.filter_map(|r| {
            if let Record::Calendar { id, .. } = r {
                Some(id.as_str())
            } else {
                None
            }
        })
.collect();
    if rows.iter().filter(|r| matches!(r, Record::Calendar { default: true, .. })).count() > 1 {
        return Err("Only one financial period calendar can be the default".into());
    }
    let mut keys = BTreeSet::new();
    let mut folded = BTreeSet::new();
    for r in &rows {
        if !keys.insert(r.key()) || !folded.insert(r.key().to_ascii_lowercase()) {
            return Err("Duplicate finance identity, ignoring ASCII case".into());
        }
        match r {
            Record::Source {
                id: identity,
                name: n,
                parent_id,
                enterprise_id,
            } => {
                id(identity)?;
                name(n)?;
                if let Some(e) = enterprise_id {
                    id(e)?;
                }
                if let Some(parent) = parent_id {
                    if !sources.contains_key(parent.as_str()) {
                        return Err("Funding source references unknown parent".into());
                    }
                }
            }
            Record::Funding { source_id, amount, share_percent } => {
                if let Some(share) = share_percent {
                    crate::finance_funding::validate_share(share)?;
                }
                if !sources.contains_key(source_id.as_str()) {
                    return Err("Project funding references unknown source; clear allocations before deleting".into());
                }
                amount.validate()?;
            }
            Record::Budget {
                scope,
                original,
                current,
            } => {
                scope_valid(doc, scope)?;
                for m in [original, current].into_iter().flatten() {
                    m.validate()?;
                }
            }
            Record::Spending {
                id: identity,
                scope,
                date: stamp,
                amount,
                period_id,
            }
            | Record::Benefit {
                id: identity,
                scope,
                date: stamp,
                amount,
                period_id,
            } => {
                id(identity)?;
                scope_valid(doc, scope)?;
                date(stamp)?;
                amount.validate()?;
                if let Some(period) = period_id {
                    let Some(Record::Period { start, end, .. }) = rows
.iter()
.find(|r| matches!(r,Record::Period{id,..} if id==period))
                    else {
                        return Err("Spending plan references unknown financial period; clear its link before deleting".into());
                    };
                    if stamp < start || stamp > end {
                        return Err(
                            "Spending date is outside its explicitly linked financial period"
.into(),
);
                    }
                }
            }
            Record::Calendar {
                id: identity,
                name: n,
..
            } => {
                id(identity)?;
                name(n)?;
            }
            Record::Period {
                id: identity,
                calendar_id,
                name: n,
                start,
                end,
            } => {
                id(identity)?;
                name(n)?;
                date(start)?;
                date(end)?;
                if start > end {
                    return Err("Financial period start must be on or before end".into());
                }
                if !calendars.contains(calendar_id.as_str()) {
                    return Err("Financial period references unknown financial calendar; remove periods before deleting calendar".into());
                }
            }
            Record::PeriodPerformance { period_id, data_date, rows: stored, activities } => {
                id(period_id)?;
                let mut seen = std::collections::BTreeSet::new();
                for a in activities {
                    if a.activity_id.is_empty() || a.activity_id.len() > 40 || !seen.insert(&a.activity_id) {
                        return Err("Stored period activity rows need distinct activity IDs of 1-40 characters".into());
                    }
                    for v in a.values() {
                        crate::costs::decimal(v)?;
                    }
                }
                let period = rows.iter().find_map(|r| match r {
                    Record::Period { id, calendar_id, end, .. } if id == period_id => Some((calendar_id.as_str(), end.as_str())),
                    _ => None,
                });
                crate::finance_periods::validate_record(period_id, data_date, stored, period)?;
            }
            Record::WbsTechnique { wbs_id, technique, etc } => {
                scope_valid(doc, &Scope::Wbs { id: wbs_id.clone() })?;
                if let Technique::CustomStart { percent } = technique {
                    crate::earned_value::validate_percentage(percent)?;
                }
                if let Some(EtcPolicy::Fixed { hundredths }) = etc
                    && !(1..=10000).contains(hundredths)
                {
                    return Err("Fixed performance factor must be between 0.01 and 100".into());
                }
            }
            Record::IndependentEtc { scope, labor_hours, cost } => {
                scope_valid(doc, scope)?;
                if labor_hours.is_none() && cost.is_none() {
                    return Err("Enter independent ETC labor hours or cost".into());
                }
                if let Some(hours) = labor_hours {
                    crate::costs::decimal(hours)?;
                }
                if let Some(cost) = cost {
                    cost.validate()?;
                }
            }
            Record::BudgetLog { id: identity, scope, date: stamp, currency, amount, responsible, reason, .. } => {
                id(identity)?;
                scope_valid(doc, scope)?;
                crate::finance_budget::validate_log(currency, amount, stamp, responsible, reason)?;
            }
            Record::BudgetSpread { scope, calendar_id, first_period, last_period } => {
                scope_valid(doc, scope)?;
                if !calendars.contains(calendar_id.as_str()) {
                    return Err("Budget spread references unknown financial calendar; clear the spread before deleting".into());
                }
                let periods: Vec<(&str, &str, &str, &str)> = rows
.iter()
.filter_map(|r| match r {
                        Record::Period { id, calendar_id, start, end, .. } => Some((id.as_str(), calendar_id.as_str(), start.as_str(), end.as_str())),
                        _ => None,
                    })
.collect();
                crate::finance_budget::spread_range(calendar_id, first_period, last_period, &periods)?;
            }
            Record::WbsMilestone { id: identity, wbs_id, name: n, weight, activity_id } => {
                id(identity)?;
                name(n)?;
                scope_valid(doc, &Scope::Wbs { id: wbs_id.clone() })?;
                if !(1..=MAX_MILESTONE_WEIGHT).contains(weight) {
                    return Err(format!("WBS milestone weight is a whole number from 1 to {MAX_MILESTONE_WEIGHT}"));
                }
                if let Some(activity) = activity_id {
                    let Some(task) = doc.input.activities.iter().find(|a| a.id == *activity) else {
                        return Err("WBS milestone references unknown activity; clear its link before deleting".into());
                    };
                    if task.wbs != *wbs_id {
                        return Err("A WBS milestone's activity must belong to that WBS".into());
                    }
                }
            }
            Record::WbsResourceQty { wbs_id, resource_id, role_id, rows: buckets } => {
                scope_valid(doc, &Scope::Wbs { id: wbs_id.clone() })?;
                match (resource_id, role_id) {
                    (Some(who), None) | (None, Some(who)) => id(who)?,
                    _ => return Err("A WBS quantity names exactly one resource or one role".into()),
                }
                let periods: BTreeSet<&str> = rows.iter().filter_map(|r| if let Record::Period { id, .. } = r { Some(id.as_str()) } else { None }).collect();
                validate_wbs_qty(buckets, &periods)?;
            }
        }
    }

    let mut spans: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for row in &rows {
        if let Record::Period {
            calendar_id,
            start,
            end,
..
        } = row
        {
            spans.entry(calendar_id).or_default().push((start, end));
        }
    }
    for periods in spans.values_mut() {
        periods.sort();
        if periods.windows(2).any(|p| p[1].0 <= p[0].1) {
            return Err(
                "Financial periods overlap within their calendar; endpoints are inclusive dates"
.into(),
);
        }
    }
    let stored: Vec<(&str, &str, &str)> = rows
.iter()
.filter_map(|r| match r {
            Record::PeriodPerformance { period_id, data_date, .. } => rows.iter().find_map(|p| match p {
                Record::Period { id, calendar_id, end, .. } if id == period_id => {
                    Some((calendar_id.as_str(), end.as_str(), data_date.as_str()))
                }
                _ => None,
            }),
            _ => None,
        })
.collect();
    crate::finance_periods::validate_order(&stored)?;
    crate::finance_funding::validate_total(&rows)?;
    for start in sources.keys() {
        let mut seen = BTreeSet::new();
        let mut at = Some(*start);
        while let Some(id) = at {
            if !seen.insert(id) {
                return Err("Funding source hierarchy contains a cycle".into());
            }
            at = sources.get(id).copied().flatten();
        }
    }
    Ok(())
}
fn scope_valid(doc: &ProjectDocument, scope: &Scope) -> Result<(), String> {
    if let Scope::Wbs { id } = scope {
        if !doc.input.wbs.iter().any(|w| w.id == *id) {
            return Err("Finance record references unknown WBS".into());
        }
    }
    Ok(())
}
