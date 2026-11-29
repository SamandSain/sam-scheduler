//! Explicit assignment planning snapshots; not an implicit CPM/actual spread.
pub const MAX_MANUAL_BUCKETS: usize = 84_180; // 3660 days times 23 representable working hours.
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualBucket {
    pub start: String,
    pub finish: String,
    pub planned_units_hours: String,
    pub remaining_units_hours: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag="mode",rename_all="snake_case",deny_unknown_fields)]
pub enum AssignmentDistribution {
    Curve { basis_sha256:String, curve_id:String, curve_name:String, weights:Vec<u32> },
    Manual { basis_sha256:String, buckets:Vec<ManualBucket> },
}
pub fn validate_curve(name:&str,weights:&[u32])->Result<(),String>{
    if name.trim().is_empty() || name.len()>256 || name.chars().any(char::is_control){return Err("Curve name requires 1-256 bytes without control characters".into());}
    if weights.len()!=21 || weights.iter().any(|w|*w>1_000_000) || weights.iter().all(|w|*w==0){return Err("Curve requires 21 whole point weights in 0..1000000 with a positive total (pct_usage_0..20)".into());}
    Ok(())
}

/// The 22.12 release's built-in resource curves (B17 follow-up), as every new database is seeded with them
/// (COMPAT_R2212_Database\lib\DBS_PPM_22_12_00.jar, sampledata/PPM_22_12_00/ppmdb_mk_empty.zip, rsrccurv.xml; copy in
/// the scale of the RSRCCURVDATA admission. Each sums to exactly 100%. They are available in every project, as in the standard behaviour;
/// a curve saved in the project's dictionary under the same ID takes precedence.
pub const COMPAT_STANDARD_CURVES: [(&str, &str, [u32; 21]); 13] = [
    ("STD-MANUAL", "Manual", [0, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000]),
    ("STD-BACK-LOADED", "Back Loaded", [0, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000]),
    ("STD-BELL-SHAPED", "Bell Shaped", [0, 5000, 5000, 15000, 15000, 40000, 40000, 75000, 75000, 115000, 115000, 115000, 115000, 75000, 75000, 40000, 40000, 15000, 15000, 5000, 5000]),
    ("STD-FRONT-LOADED", "Front Loaded", [0, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000, 35000]),
    ("STD-LINEAR", "Linear", [0, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000, 50000]),
    ("STD-OFFSET-TRIANGULAR", "Offset Triangular", [0, 10000, 10000, 25000, 25000, 35000, 35000, 50000, 50000, 65000, 65000, 75000, 75000, 85000, 85000, 70000, 70000, 50000, 50000, 35000, 35000]),
    ("STD-THREE-STEP", "Three Step", [0, 40000, 40000, 40000, 40000, 40000, 40000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 65000, 40000, 40000, 40000, 40000, 40000, 40000]),
    ("STD-TRAPEZOIDAL", "Trapezoidal", [0, 10000, 10000, 35000, 35000, 55000, 55000, 75000, 75000, 75000, 75000, 75000, 75000, 75000, 75000, 55000, 55000, 35000, 35000, 10000, 10000]),
    ("STD-TRIANGULAR", "Triangular", [0, 10000, 10000, 30000, 30000, 50000, 50000, 70000, 70000, 90000, 90000, 90000, 90000, 70000, 70000, 50000, 50000, 30000, 30000, 10000, 10000]),
    ("STD-TRIANGULAR-DECREASE", "Triangular Decrease", [0, 90000, 90000, 85000, 85000, 70000, 70000, 65000, 65000, 55000, 55000, 45000, 45000, 35000, 35000, 30000, 30000, 15000, 15000, 10000, 10000]),
    ("STD-TRIANGULAR-INCREASE", "Triangular Increase", [0, 10000, 10000, 15000, 15000, 30000, 30000, 35000, 35000, 45000, 45000, 55000, 55000, 65000, 65000, 70000, 70000, 85000, 85000, 90000, 90000]),
    ("STD-DOUBLE-PEAK", "Double Peak", [0, 13000, 25000, 38000, 51000, 76000, 101000, 76000, 51000, 38000, 25000, 25000, 25000, 38000, 51000, 76000, 101000, 76000, 51000, 38000, 25000]),
    ("STD-EARLY-PEAK", "Early Peak", [0, 12000, 25000, 38000, 50000, 75000, 101000, 101000, 101000, 88000, 75000, 63000, 50000, 50000, 50000, 38000, 25000, 20000, 15000, 13000, 10000]),
];
/// How a curve ID is shown to people: the stored value is kept, the standard prefix is dropped
/// ("STD-BELL-SHAPED" shows as "Bell-shaped"). The one shared display source.
pub fn curve_display_id(id: &str) -> String {
    let id = crate::legacy_names::standard_curve_id(id);
    match id.strip_prefix("STD-") {
        Some(rest) => {
            let lower = rest.to_lowercase();
            let mut chars = lower.chars();
            chars.next().map(|c| c.to_uppercase().collect::<String>() + chars.as_str()).unwrap_or_default()
        }
        None => id.to_string(),
    }
}
/// A standard curve's name and weights by its ID.
pub fn standard_curve(id: &str) -> Option<(String, Vec<u32>)> {
    let id = crate::legacy_names::standard_curve_id(id);
    COMPAT_STANDARD_CURVES.iter().find(|(i, _, _)| *i == id.as_ref()).map(|(_, name, weights)| ((*name).to_owned(), weights.to_vec()))
}
impl AssignmentDistribution {
    pub fn basis(&self)->&str { match self {Self::Curve{basis_sha256,..}|Self::Manual{basis_sha256,..}=>basis_sha256} }
    pub fn validate(&self)->Result<(),String>{
        if self.basis().len()!=64 || !self.basis().bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)){return Err("Distribution requires a canonical SHA256 basis".into());}
        match self {
            Self::Curve{curve_id,curve_name,weights,..}=>{crate::expenses::identity(curve_id)?;validate_curve(curve_name,weights)?;},
            Self::Manual{buckets,..}=>{
                if buckets.is_empty()||buckets.len()>MAX_MANUAL_BUCKETS{return Err("Manual distribution requires 1..84180 explicit hourly buckets".into());}
                for b in buckets {crate::costs::decimal(&b.planned_units_hours)?;crate::costs::decimal(&b.remaining_units_hours)?;}
            }
        }
        Ok(())
    }
}
/// CURVES-3 (B17): a manual hour-by-hour plan, which stays pinned to the inputs it was made on. A curve plan is a
/// shape that respreads over the activity's current working time whenever its dates or duration change, as the standard
/// curves do (reference cases: "a duration edit, a start-constraint edit and a curve change each respread at once").
pub fn manual_present(p:&crate::schedule::ProjectSnapshot)->bool {
    p.activities.iter().flat_map(|a|&a.resources).any(|v|v.get("distribution").and_then(|d|d.get("mode")).and_then(|m|m.as_str())==Some("manual"))
}
pub fn present(p:&crate::schedule::ProjectSnapshot)->bool {
    p.activities.iter().flat_map(|a|&a.resources).any(|v|v.get("distribution").is_some_and(|v|!v.is_null()))
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag="operation",rename_all="snake_case",deny_unknown_fields)]
pub enum Edit {
    SetCurve {activity_id:String,resource_id:String,curve_id:String,replace:bool},
    SetManual {activity_id:String,resource_id:String,buckets:Vec<ManualBucket>,replace:bool},
    Clear {activity_id:String,resource_id:String},
}
#[derive(Serialize, Deserialize)]
pub struct Interval {
    pub start:String,pub finish:String,pub planned_units_hours:String,pub remaining_units_hours:String,
}
#[derive(Serialize, Deserialize)]
pub struct AssignmentReport {
    pub activity_id:String,pub resource_id:String,pub mode:String,
    pub curve_id:Option<String>,pub curve_name:Option<String>,
    pub planned_units_hours:String,pub remaining_units_hours:String,pub intervals:Vec<Interval>,
}
#[derive(Serialize, Deserialize)]
pub struct Report {
    pub kind:String,pub document_sha256:String,pub engine_source_sha256:String,pub basis_sha256:String,
    pub scope:String,pub assignments:Vec<AssignmentReport>,
}
/// Read-only curve application (RESOURCES-007/009 calculation): a dictionary curve applied to one
/// unstarted assignment and summed into the usage grid's calendar buckets. Nothing is saved.
pub const CURVE_PREVIEW_KIND: &str = "sam_curve_preview_v1";
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurveRequest {
    pub activity_id: String,
    pub resource_id: String,
    pub curve_id: String,
    pub timescale: crate::usage_grid::Timescale,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurveBucket {
    pub bucket: crate::usage_grid::Bucket,
    /// Exact reduced values (integer or n/d).
    pub planned_units_hours: String,
    pub remaining_units_hours: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurvePreview {
    pub kind: String,
    pub activity_id: String,
    pub resource_id: String,
    pub curve_id: String,
    pub curve_name: String,
    /// Percent of the assignment's units falling in each 20th (5%) of its working hours; sums to 100.
    pub percent_per_five: Vec<String>,
    pub planned_units_hours: String,
    pub remaining_units_hours: String,
    pub buckets: Vec<CurveBucket>,
}
/// A curve's share of units per 5% of duration, in percent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurveProfile {
    pub curve_id: String,
    pub curve_name: String,
    pub percent_per_five: Vec<String>,
}
