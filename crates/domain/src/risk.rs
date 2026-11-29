//! Project risk register (CONTROLS-008 part 1 of 3): risk records, the scoring matrix and the
//! scored register view. SAM's own specification beside the 22.12 release's Risks window; nothing here
//! claims parity (the matrix labels, the status list and the columns are unconfirmed).
//!
//! Storage: `ProjectDocument::project_risks`, a list of tagged JSON records, like project issues.
//! A record of another kind stays opaque and blocks edits until it is understood.
use crate::workspace::ProjectDocument;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const RISK_KIND: &str = "sam_project_risk_v1";
pub const MATRIX_KIND: &str = "sam_risk_matrix_v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskStatus {
    Proposed,
    Open,
    Accepted,
    Rejected,
    Impacted,
    Closed,
    /// The standard Active and Managed (XML RiskType Status: Proposed, Open, Active, Rejected, Managed, Impacted; refapibo
    /// 22.12; gapsF2b). Accepted and Closed are SAM's own, kept for older records.
    Active,
    Managed,
}

impl RiskStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Proposed => "Proposed",
            Self::Open => "Open",
            Self::Accepted => "Accepted",
            Self::Rejected => "Rejected",
            Self::Impacted => "Impacted",
            Self::Closed => "Closed",
            Self::Active => "Active",
            Self::Managed => "Managed",
        }
    }
    /// The standard six, in XML's order (the Status drop-down offers these).
    pub const COMPAT: [RiskStatus; 6] = [Self::Proposed, Self::Open, Self::Active, Self::Rejected, Self::Managed, Self::Impacted];
}

/// The standard risk Type (PRORISK risk_to_type): a threat or an opportunity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskType {
    Threat,
    Opportunity,
}

impl RiskType {
    pub const ALL: [RiskType; 2] = [RiskType::Threat, RiskType::Opportunity];
    pub fn label(self) -> &'static str {
        match self {
            Self::Threat => "Threat",
            Self::Opportunity => "Opportunity",
        }
    }
    /// A spelling: the text after the last `_`, compared without case ("Threat", "RT_Threat").
    pub fn parse(text: &str) -> Option<Self> {
        let word = text.rsplit('_').next().unwrap_or(text).trim();
        // The standard cell is RT_Opport (and RT_Threat): a prefix of the label, at least three letters, names it.
        Self::ALL.into_iter().find(|t| {
            t.label().eq_ignore_ascii_case(word) || (word.len() >= 3 && t.label().to_ascii_lowercase().starts_with(&word.to_ascii_lowercase()))
        })
    }
}

/// The standard Response Types offered on the Impact tab, in XML's order (RiskType ResponseType, refapibo 22.12; gapsF2b).
/// Any other plain text a file holds is kept as it is.
pub const RESPONSE_TYPES: [&str; 8] = ["Avoid", "Transfer", "Reduce", "Accept", "Exploit", "Facilitate", "Enhance", "Reject"];

/// One risk. `probability`, `cost_impact` and `schedule_impact` are level labels of the
/// project's `RiskMatrix` (the standard Pre-Response values), as are the `post_*` ones (the standard Post-Response values);
/// `category` is a Risk Category name from the Admin Categories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRisk {
    pub id: String,
    pub name: String,
    pub description: String,
    pub status: RiskStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Responsible person: a resource of this project's directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_resource_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identified_by: Option<String>,
    /// `YYYY-MM-DD`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_identified: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cause: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub effect: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_impact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_impact: Option<String>,
    /// SAM's own response plan: free text (up to 64 KiB) saying what is done about the risk.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub response_plan: String,
    /// SAM's own cost exposure: the amount the project stands to lose if the risk happens, a non-negative decimal
    /// with up to 2 places (for example `12500.00`). It is a stated amount, not probability-weighted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_exposure: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub activity_ids: Vec<String>,
    /// X6: the PRORISK row this risk came from, kept whole so an unedited risk goes back to unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "source_risk")]
    pub compat: Option<CompatRisk>,
    /// The standard Type, Threat or Opportunity (General tab; PRORISK risk_to_type; gapsF2b). Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk_type: Option<RiskType>,
    /// The standard Response Type (Impact tab, Response box; PRORISK response_type); `response_plan` is its Response
    /// Description. Older files omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_type: Option<String>,
    /// The standard Post-Response Probability, Schedule and Cost (Impact tab; PRORISK post_rsp_prblty, post_rsp_schd_prblty,
    /// post_rsp_cost_prblty): levels of the scoring matrix, as the pre-response ones. Older files omit them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_probability: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_schedule_impact: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_cost_impact: Option<String>,
    /// The standard Notes tab (PRORISK notes), up to 64 KiB. Older files omit it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// What a PRORISK row carried (X6). `raw` is every cell as the file wrote it, by column name (the standard `risk_id`,
/// `risk_to_type`, `response_type`, post-response values and any unfamiliar column included). `mapped` is the text SAM
/// derived into its own fields at import; on export a column is rewritten from the SAM field only when the field no
/// longer equals that text, otherwise the raw cell goes back. `category_chain` is the RISKTYPE chain, root first, as
/// `[risk_type_id, risk_type, parent_risk_type_id, seq_num]`. The mapping rules are unverified against the expected result.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatRisk {
    pub raw: std::collections::BTreeMap<String, String>,
    pub mapped: std::collections::BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub category_chain: Vec<[String; 4]>,
}

impl CompatRisk {
    pub fn validate(&self) -> Result<(), String> {
        let big = |s: &String| s.len() > 65_536 || s.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t');
        if self.raw.len() > 128 || self.mapped.len() > 128 || self.category_chain.len() > 32 {
            return Err("A source risk extension holds too many cells".into());
        }
        if self.raw.iter().chain(self.mapped.iter()).any(|(k, v)| k.len() > 64 || big(v))
            || self.category_chain.iter().flatten().any(big)
        {
            return Err("A source risk extension cell is oversized or holds control characters".into());
        }
        Ok(())
    }
}

/// A cost exposure in cents: digits, then optionally a dot and 1 or 2 digits; at most 15 whole digits.
pub fn exposure_cents(text: &str) -> Result<u64, String> {
    let bad = || format!("Cost exposure \"{text}\" must be a non-negative amount with up to 2 decimal places, such as 12500.00");
    let (whole, frac) = match text.split_once('.') {
        Some((w, f)) => (w, f),
        None => (text, ""),
    };
    if whole.is_empty() || whole.len() > 15 || frac.len() > 2 || text.ends_with('.') || !whole.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let whole: u64 = whole.parse().map_err(|_| bad())?;
    let frac: u64 = format!("{frac:0<2}").parse().map_err(|_| bad())?;
    whole.checked_mul(100).and_then(|w| w.checked_add(frac)).ok_or_else(bad)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Level {
    pub label: String,
    /// The number the score multiplies; strictly rising down the list.
    pub value: u32,
    /// A probability level's probability in percent (0.01 to 100, up to 2 places), as the standard exposure cost uses it
    /// (gapsF2b). Older matrices omit it; an impact level has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<String>,
    /// An impact level's cost impact (a non-negative amount, up to 2 places), the cost the standard exposure cost multiplies by
    /// the probability (gapsF2b). Older matrices omit it; a probability level has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Band {
    pub label: String,
    /// The lowest score this band covers; the first band starts at 0.
    pub min_score: u32,
}

/// Scoring matrix: score = probability value x the larger of the cost and schedule impact
/// values; the band is the highest one whose `min_score` the score reaches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RiskMatrix {
    pub probability: Vec<Level>,
    pub impact: Vec<Level>,
    pub bands: Vec<Band>,
}

fn level(label: &str, value: u32) -> Level {
    Level { label: label.into(), value, percent: None, cost: None }
}

/// An amount in cents as text with two places ("12500.00").
pub fn money_text(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

impl Default for RiskMatrix {
    /// SAM's default (five levels each, three bands); unconfirmed against the standard defaults.
    fn default() -> Self {
        let five = ["Very Low", "Low", "Medium", "High", "Very High"];
        let levels = || five.iter().zip(1..).map(|(l, v)| level(l, v)).collect::<Vec<_>>();
        Self {
            probability: levels(),
            impact: levels(),
            bands: vec![
                Band { label: "Low".into(), min_score: 0 },
                Band { label: "Medium".into(), min_score: 5 },
                Band { label: "High".into(), min_score: 10 },
            ],
        }
    }
}

fn plain_name(what: &str, text: &str) -> Result<(), String> {
    if text.is_empty() || text.trim() != text || text.len() > 64 || text.chars().any(char::is_control) {
        return Err(format!("{what} \"{text}\" needs 1 to 64 bytes, no outer spaces and no control characters"));
    }
    Ok(())
}

fn check_levels(what: &str, levels: &[Level]) -> Result<(), String> {
    for l in levels {
        let (amount, other, unit) = if what == "Probability" { (&l.percent, &l.cost, "percent") } else { (&l.cost, &l.percent, "cost") };
        if other.is_some() {
            return Err(format!("{what} level \"{}\" holds an amount of the other axis", l.label));
        }
        if let Some(text) = amount {
            let cents = exposure_cents(text).map_err(|_| format!("{what} level \"{}\": the {unit} must be a non-negative amount with up to 2 places", l.label))?;
            if what == "Probability" && !(1..=10_000).contains(&cents) {
                return Err(format!("Probability level \"{}\": the percent must be from 0.01 to 100", l.label));
            }
        }
    }
    if !(2..=9).contains(&levels.len()) {
        return Err(format!("{what} levels need between 2 and 9 entries"));
    }
    let mut seen = BTreeSet::new();
    let mut last = 0;
    for l in levels {
        plain_name(&format!("{what} level"), &l.label)?;
        if !seen.insert(l.label.to_ascii_lowercase()) {
            return Err(format!("{what} level \"{}\" is listed twice (ignoring case)", l.label));
        }
        if l.value == 0 || l.value > 100 || l.value <= last {
            return Err(format!("{what} level values run from 1 to 100 and rise down the list; check \"{}\"", l.label));
        }
        last = l.value;
    }
    Ok(())
}

impl RiskMatrix {
    pub fn validate(&self) -> Result<(), String> {
        check_levels("Probability", &self.probability)?;
        check_levels("Impact", &self.impact)?;
        if !(1..=8).contains(&self.bands.len()) {
            return Err("The score bands need between 1 and 8 entries".into());
        }
        let mut seen = BTreeSet::new();
        for (i, b) in self.bands.iter().enumerate() {
            plain_name("Score band", &b.label)?;
            if !seen.insert(b.label.to_ascii_lowercase()) {
                return Err(format!("Score band \"{}\" is listed twice (ignoring case)", b.label));
            }
            let ok = if i == 0 { b.min_score == 0 } else { b.min_score > self.bands[i - 1].min_score };
            if !ok {
                return Err("The first score band starts at 0 and each next band starts higher".into());
            }
        }
        Ok(())
    }
    fn find<'a>(levels: &'a [Level], label: &str) -> Option<&'a Level> {
        levels.iter().find(|l| l.label == label)
    }
    /// The score of a risk, or `None` while the probability or both impacts are unset.
    pub fn score(&self, risk: &ProjectRisk) -> Option<u32> {
        self.score_of(risk.probability.as_deref(), risk.cost_impact.as_deref(), risk.schedule_impact.as_deref())
    }
    /// The standard exposure cost: the probability level's
    /// percent of the cost impact level's cost, in cents, rounded half up. None while either level is unset or the
    /// matrix holds no percent or cost for it.
    fn exposure_of(&self, probability: Option<&str>, cost: Option<&str>) -> Option<u64> {
        let percent = Self::find(&self.probability, probability?)?.percent.as_deref().and_then(|t| exposure_cents(t).ok())?;
        let cents = Self::find(&self.impact, cost?)?.cost.as_deref().and_then(|t| exposure_cents(t).ok())?;
        u64::try_from((u128::from(cents) * u128::from(percent) + 5_000) / 10_000).ok()
    }
    /// The standard Pre-Response Exposure Cost: the pre-response probability and cost impact.
    pub fn pre_exposure(&self, risk: &ProjectRisk) -> Option<u64> {
        self.exposure_of(risk.probability.as_deref(), risk.cost_impact.as_deref())
    }
    /// The standard Post-Response Exposure Cost: the post-response probability and cost impact.
    pub fn post_exposure(&self, risk: &ProjectRisk) -> Option<u64> {
        self.exposure_of(risk.post_probability.as_deref(), risk.post_cost_impact.as_deref())
    }
    /// The Post-Response score of a risk (gapsF2b), by the same rule from its post-response levels.
    pub fn post_score(&self, risk: &ProjectRisk) -> Option<u32> {
        self.score_of(risk.post_probability.as_deref(), risk.post_cost_impact.as_deref(), risk.post_schedule_impact.as_deref())
    }
    fn score_of(&self, probability: Option<&str>, cost: Option<&str>, schedule: Option<&str>) -> Option<u32> {
        let p = Self::find(&self.probability, probability?)?.value;
        let impact = [cost, schedule]
.into_iter()
.flatten()
.filter_map(|l| Self::find(&self.impact, l))
.map(|l| l.value)
.max()?;
        Some(p * impact)
    }
    pub fn band(&self, score: u32) -> &str {
        self.bands.iter().rev().find(|b| score >= b.min_score).map_or("", |b| b.label.as_str())
    }
}

impl ProjectRisk {
    pub fn validate(&self) -> Result<(), String> {
        crate::expenses::identity_named(&self.id, "Risk").map_err(|_| "Invalid risk ID".to_string())?;
        if self.name.is_empty() || self.name.trim() != self.name || self.name.len() > 256 || self.name.chars().any(char::is_control) {
            return Err("Risk name requires 1-256 bytes without outer whitespace or control characters".into());
        }
        for (what, text) in [("Description", &self.description), ("Cause", &self.cause), ("Effect", &self.effect), ("Response plan", &self.response_plan), ("Notes", &self.notes)] {
            if text.len() > 65_536 || text.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') {
                return Err(format!("{what} exceeds 65536 bytes or contains unsupported control characters"));
            }
        }
        if let Some(amount) = &self.cost_exposure {
            exposure_cents(amount)?;
        }
        if let Some(ext) = &self.compat {
            ext.validate()?;
        }
        if let Some(c) = &self.category {
            plain_name("Risk category", c)?;
        }
        if let Some(c) = &self.identified_by {
            plain_name("Identified by", c)?;
        }
        if let Some(t) = &self.response_type {
            plain_name("Response type", t)?;
        }
        if let Some(id) = &self.owner_resource_id {
            crate::expenses::identity(id)?;
        }
        if let Some(d) = &self.date_identified {
            valid_date(d)?;
        }
        let mut seen = BTreeSet::new();
        for id in &self.activity_ids {
            crate::expenses::identity(id)?;
            if !seen.insert(id) {
                return Err("Duplicate risk activity link".into());
            }
        }
        Ok(())
    }
}

fn valid_date(d: &str) -> Result<(), String> {
    check_civil_date("Date identified", d)
}

/// A real calendar date written `YYYY-MM-DD` in years from 1900, named `what` in the refusal.
pub fn check_civil_date(what: &str, d: &str) -> Result<(), String> {
    let bad = || format!("{what} \"{d}\" must be a real date written YYYY-MM-DD");
    let parts: Vec<&str> = d.split('-').collect();
    if parts.len() != 3 || parts[0].len() != 4 || parts[1].len() != 2 || parts[2].len() != 2 || !d.bytes().all(|b| b == b'-' || b.is_ascii_digit()) {
        return Err(bad());
    }
    let (y, m, day): (u32, u32, u32) = (parts[0].parse().map_err(|_| bad())?, parts[1].parse().map_err(|_| bad())?, parts[2].parse().map_err(|_| bad())?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => return Err(bad()),
    };
    if y < 1900 || day == 0 || day > max { return Err(bad()); }
    Ok(())
}

pub fn validate_risks(risks: &[ProjectRisk]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for r in risks {
        r.validate()?;
        if !ids.insert(r.id.to_ascii_lowercase()) {
            return Err("Duplicate risk ID (ignoring case)".into());
        }
    }
    Ok(())
}

fn kind_of(v: &serde_json::Value) -> Option<&str> {
    v.get("kind").and_then(serde_json::Value::as_str)
}

fn read_tagged<T: serde::de::DeserializeOwned>(record: &serde_json::Value, kind: &str, what: &str) -> Result<T, String> {
    let mut object = record.as_object().cloned().ok_or_else(|| format!("Unrecognized {what} record; original retained"))?;
    if object.remove("kind").and_then(|v| v.as_str().map(str::to_owned)).as_deref() != Some(kind) {
        return Err(format!("Unrecognized {what} record; original retained"));
    }
    serde_json::from_value(serde_json::Value::Object(object)).map_err(|_| format!("Malformed {what} record; original retained"))
}

fn write_tagged<T: Serialize>(value: &T, kind: &str) -> Result<serde_json::Value, String> {
    let mut v = serde_json::to_value(value).map_err(|e| e.to_string())?;
    v.as_object_mut().ok_or("Could not encode risk record")?.insert("kind".into(), kind.into());
    Ok(v)
}

pub fn write_risk(risk: &ProjectRisk) -> Result<serde_json::Value, String> {
    risk.validate()?;
    write_tagged(risk, RISK_KIND)
}

pub fn write_matrix(matrix: &RiskMatrix) -> Result<serde_json::Value, String> {
    matrix.validate()?;
    write_tagged(matrix, MATRIX_KIND)
}

/// The stored matrix, or SAM's default while none is stored.
pub fn matrix_of(doc: &ProjectDocument) -> Result<RiskMatrix, String> {
    let mut found = None;
    for r in doc.project_risks.iter().filter(|r| kind_of(r) == Some(MATRIX_KIND)) {
        if found.is_some() {
            return Err("More than one risk matrix is stored; original retained".into());
        }
        found = Some(read_tagged::<RiskMatrix>(r, MATRIX_KIND, "risk matrix")?);
    }
    Ok(found.unwrap_or_default())
}

pub fn risks_of(doc: &ProjectDocument) -> Result<Vec<ProjectRisk>, String> {
    doc.project_risks
.iter()
.filter(|r| kind_of(r) == Some(RISK_KIND))
.map(|r| read_tagged(r, RISK_KIND, "risk"))
.collect()
}

/// Read the risks for editing: refused on a source-backed project or while an unrecognized
/// record is present.
pub fn edit_document(doc: &ProjectDocument) -> Result<Vec<ProjectRisk>, String> {
    if doc.project_risks.iter().any(|r| !matches!(kind_of(r), Some(RISK_KIND | MATRIX_KIND))) {
        return Err("Unrecognized risk records exist; risk data remains unchanged".into());
    }
    validate_document(doc)?;
    risks_of(doc)
}

pub fn validate_document(doc: &ProjectDocument) -> Result<(), String> {
    if doc.project_risks.is_empty() {
        return Ok(());
    }
    let matrix = matrix_of(doc)?;
    matrix.validate()?;
    let risks = risks_of(doc)?;
    validate_risks(&risks)?;
    for r in &risks {
        if r.owner_resource_id.as_ref().is_some_and(|id| !doc.resource_directory.iter().any(|x| &x.id == id)) {
            return Err(format!("Risk {} owner must reference a saved project resource", r.id));
        }
        for id in &r.activity_ids {
            if !doc.input.activities.iter().any(|a| &a.id == id) {
                return Err(format!("Risk {} links an activity that is not in this project", r.id));
            }
        }
        for l in [&r.probability, &r.post_probability].into_iter().flatten() {
            if RiskMatrix::find(&matrix.probability, l).is_none() {
                return Err(format!("Risk {} uses probability level \"{l}\", which the scoring matrix does not have", r.id));
            }
        }
        for l in [&r.cost_impact, &r.schedule_impact, &r.post_cost_impact, &r.post_schedule_impact].into_iter().flatten() {
            if RiskMatrix::find(&matrix.impact, l).is_none() {
                return Err(format!("Risk {} uses impact level \"{l}\", which the scoring matrix does not have", r.id));
            }
        }
    }
    Ok(())
}

/// Risk Category names the project's risks use (for the Admin Categories assignment guard).
pub fn categories_in_use(doc: &ProjectDocument) -> BTreeSet<String> {
    doc.project_risks
.iter()
.filter(|r| kind_of(r) == Some(RISK_KIND))
.filter_map(|r| r.get("category").and_then(serde_json::Value::as_str).map(str::to_owned))
.collect()
}

/// An activity delete or ID change cannot follow an unrecognized risk record's links.
pub fn require_followable_links(doc: &ProjectDocument, deleting: bool) -> Result<(), String> {
    let bad = doc.project_risks.iter().any(|r| match kind_of(r) {
        Some(RISK_KIND) => read_tagged::<ProjectRisk>(r, RISK_KIND, "risk").is_err(),
        Some(MATRIX_KIND) => false,
        _ => true,
    });
    if bad {
        return Err(if deleting {
            "Activities cannot be deleted while unrecognized risk records exist; risk data remains unchanged"
        } else {
            "Activity IDs cannot change while unrecognized risk records exist; risk data remains unchanged"
        }
.into());
    }
    Ok(())
}

/// A delete never drops a risk's activity link silently: it refuses and names the risk.
pub fn require_activity_unlinked(doc: &ProjectDocument, activity: &str) -> Result<(), String> {
    for r in doc.project_risks.iter().filter(|r| kind_of(r) == Some(RISK_KIND)) {
        if let Ok(risk) = read_tagged::<ProjectRisk>(r, RISK_KIND, "risk") {
            if risk.activity_ids.iter().any(|id| id == activity) {
                return Err(format!("Remove activity {activity} from risk {} before deleting it", risk.id));
            }
        }
    }
    Ok(())
}

/// Carry risk activity links with activities whose IDs change together (renumber or cut).
/// Only links named in `moved` change.
pub fn remap_activity_links(doc: &mut ProjectDocument, moved: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    if doc.project_risks.is_empty() {
        return Ok(());
    }
    require_followable_links(doc, false)?;
    for record in doc.project_risks.iter_mut().filter(|r| kind_of(r) == Some(RISK_KIND)) {
        if let Some(links) = record.get_mut("activity_ids").and_then(serde_json::Value::as_array_mut) {
            for link in links {
                if let Some(new) = link.as_str().and_then(|id| moved.get(id)) {
                    *link = new.clone().into();
                }
            }
        }
    }
    Ok(())
}

/// The records a project copy keeps. Without the resource directory a risk's owner cannot stay,
pub fn copy_records(records: Vec<serde_json::Value>, keep_owners: bool) -> Vec<serde_json::Value> {
    if keep_owners {
        return records;
    }
    records
.into_iter()
.map(|mut r| {
            if kind_of(&r) == Some(RISK_KIND) {
                if let Some(o) = r.as_object_mut() {
                    o.remove("owner_resource_id");
                }
            }
            r
        })
.collect()
}

/// One line of the scored register.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegisterRow {
    pub id: String,
    pub name: String,
    pub status: RiskStatus,
    pub category: Option<String>,
    pub owner_resource_id: Option<String>,
    pub probability: Option<String>,
    pub cost_impact: Option<String>,
    pub schedule_impact: Option<String>,
    pub score: Option<u32>,
    pub band: Option<String>,
    pub activities: usize,
}

/// The register in risk-ID order (case-insensitive), each with its score and band.
pub fn register(doc: &ProjectDocument) -> Result<Vec<RegisterRow>, String> {
    validate_document(doc)?;
    let matrix = matrix_of(doc)?;
    let mut rows: Vec<RegisterRow> = risks_of(doc)?
.into_iter()
.map(|r| {
            let score = matrix.score(&r);
            RegisterRow {
                band: score.map(|s| matrix.band(s).to_string()),
                score,
                activities: r.activity_ids.len(),
                id: r.id,
                name: r.name,
                status: r.status,
                category: r.category,
                owner_resource_id: r.owner_resource_id,
                probability: r.probability,
                cost_impact: r.cost_impact,
                schedule_impact: r.schedule_impact,
            }
        })
.collect();
    rows.sort_by_key(|r| r.id.to_ascii_lowercase());
    Ok(rows)
}

/// Plain text of the register: a header and one tab-separated line per risk.
pub fn register_text(rows: &[RegisterRow]) -> String {
    let mut out = String::from("Risk ID\tName\tStatus\tCategory\tOwner\tProbability\tCost impact\tSchedule impact\tScore\tBand\tActivities\n");
    let dash = |o: &Option<String>| o.clone().unwrap_or_else(|| "-".into());
    for r in rows {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            r.id, r.name, r.status.label(), dash(&r.category), dash(&r.owner_resource_id), dash(&r.probability),
            dash(&r.cost_impact), dash(&r.schedule_impact),
            r.score.map_or("-".into(), |s| s.to_string()), dash(&r.band), r.activities
));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn risk(id: &str) -> ProjectRisk {
        ProjectRisk {
            id: id.into(), name: "Late permit".into(), description: String::new(), status: RiskStatus::Open,
            category: None, owner_resource_id: None, identified_by: None, date_identified: None,
            cause: String::new(), effect: String::new(), probability: None, cost_impact: None,
            schedule_impact: None, response_plan: String::new(), cost_exposure: None, activity_ids: vec![], compat: None,
            risk_type: None, response_type: None, post_probability: None, post_schedule_impact: None, post_cost_impact: None,
            notes: String::new(),
        }
    }

    #[test]
    fn pre_and_post_response_values_score_by_the_same_rule_and_older_records_read_unchanged() {
        let m = RiskMatrix::default();
        let mut r = risk("R1");
        r.probability = Some("High".into());
        r.cost_impact = Some("Very High".into());
        r.post_probability = Some("Low".into());
        r.post_schedule_impact = Some("Medium".into());
        assert_eq!((m.score(&r), m.post_score(&r)), (Some(20), Some(6)));
        r.response_type = Some("Reduce".into());
        r.risk_type = Some(RiskType::Threat);
        r.notes = "Watch the permit office.".into();
        r.validate().unwrap();
        // An older record (none of the gapsF2b fields) reads and writes back byte for byte.
        let old = serde_json::json!({"id":"R2","name":"Old","description":"","status":"open"});
        let read: ProjectRisk = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(&read).unwrap(), old);
        assert_eq!((RiskType::parse("RT_Opportunity"), RiskType::parse("threat"), RiskType::parse("x")), (Some(RiskType::Opportunity), Some(RiskType::Threat), None));
        r.response_type = Some(" Reduce".into());
        assert!(r.validate().is_err());
    }

    #[test]
    fn exposure_cost_is_the_probability_percent_of_the_cost_impact() {
        let mut m = RiskMatrix::default();
        let mut r = risk("R1");
        r.probability = Some("High".into());
        r.cost_impact = Some("Very High".into());
        r.post_probability = Some("Low".into());
        r.post_cost_impact = Some("Medium".into());
        assert_eq!((m.pre_exposure(&r), m.post_exposure(&r)), (None, None), "no amounts in the matrix yet");
        m.probability[3].percent = Some("70".into());
        m.probability[1].percent = Some("12.5".into());
        m.impact[4].cost = Some("100000".into());
        m.impact[2].cost = Some("2000.01".into());
        m.validate().unwrap();
        assert_eq!(m.pre_exposure(&r).map(money_text).as_deref(), Some("70000.00"));
        // 12.5% of 2000.01 is 250.00125: rounded half up to the cent.
        assert_eq!(m.post_exposure(&r).map(money_text).as_deref(), Some("250.00"));
        m.probability[0].percent = Some("0".into());
        assert!(m.validate().is_err(), "a probability of 0 percent is refused");
        m.probability[0].percent = None;
        m.impact[0].percent = Some("5".into());
        assert!(m.validate().is_err(), "an impact level holds no percent");
    }

    #[test]
    fn exposure_amounts_read_as_cents_and_anything_else_is_refused() {
        assert_eq!(exposure_cents("0").unwrap(), 0);
        assert_eq!(exposure_cents("12500.5").unwrap(), 1_250_050);
        assert_eq!(exposure_cents("12500.50").unwrap(), 1_250_050);
        assert_eq!(exposure_cents("7").unwrap(), 700);
        for bad in ["", ".5", "5.", "1.234", "-1", "1e3", "1,000", " 1", "1234567890123456"] {
            assert!(exposure_cents(bad).is_err(), "{bad:?}");
        }
        let mut r = risk("R1");
        r.cost_exposure = Some("9.99".into());
        r.validate().unwrap();
        r.cost_exposure = Some("9.999".into());
        assert!(r.validate().is_err());
    }

    #[test]
    fn default_matrix_is_valid_and_scores_by_the_larger_impact() {
        let m = RiskMatrix::default();
        m.validate().unwrap();
        let mut r = risk("R1");
        assert_eq!(m.score(&r), None);
        r.probability = Some("High".into());
        assert_eq!(m.score(&r), None, "no impact set");
        r.cost_impact = Some("Low".into());
        r.schedule_impact = Some("Very High".into());
        assert_eq!(m.score(&r), Some(20));
        assert_eq!(m.band(20), "High");
        assert_eq!(m.band(0), "Low");
        assert_eq!(m.band(4), "Low");
        assert_eq!(m.band(5), "Medium");
        assert_eq!(m.band(9), "Medium");
        assert_eq!(m.band(10), "High");
    }

    #[test]
    fn matrix_rules_refuse_plainly() {
        let mut m = RiskMatrix::default();
        m.probability[1].value = 1;
        assert!(m.validate().is_err());
        let mut m = RiskMatrix::default();
        m.impact[1].label = "very low".into();
        assert!(m.validate().is_err());
        let mut m = RiskMatrix::default();
        m.bands[0].min_score = 1;
        assert!(m.validate().is_err());
        let mut m = RiskMatrix::default();
        m.bands[2].min_score = 5;
        assert!(m.validate().is_err());
        let mut m = RiskMatrix::default();
        m.probability.truncate(1);
        assert!(m.validate().is_err());
    }

    #[test]
    fn risk_fields_validate() {
        assert!(validate_risks(&[risk("R-1"), risk("r-1")]).is_err());
        assert!(risk("bad id").validate().is_err());
        let mut r = risk("R1");
        r.name = " x".into();
        assert!(r.validate().is_err());
        let mut r = risk("R1");
        r.date_identified = Some("2026-02-30".into());
        assert!(r.validate().is_err());
        r.date_identified = Some("2028-02-29".into());
        assert!(r.validate().is_ok());
        r.activity_ids = vec!["A".into(), "A".into()];
        assert!(r.validate().is_err());
    }

    #[test]
    fn risk_rejects_unknown_fields_and_status() {
        let mut v = serde_json::to_value(risk("R1")).unwrap();
        v["future"] = serde_json::json!(1);
        assert!(serde_json::from_value::<ProjectRisk>(v.clone()).is_err());
        v.as_object_mut().unwrap().remove("future");
        v["status"] = serde_json::json!("future");
        assert!(serde_json::from_value::<ProjectRisk>(v).is_err());
    }
}
