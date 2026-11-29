//! DD-07 fields backed by SAM project risks and issues.

use super::catalog::{Selection, field};
use super::{Cell, Field, Metric::*, Rule::Current as now, Subject, Subject::*, Unit, Values};

const ISSUE: &[Subject] = &[Issue];
const RISK_MATRIX: &[Subject] = &[RiskMatrix];
const PROJECT: &[Subject] = &[Project];
const RISK_THRESHOLD: &[Subject] = &[RiskThreshold];
const RISK_RESPONSE: &[Subject] = &[RiskResponse];
const RISK: &[Subject] = &[Risk];

pub(super) const DD07_FIELDS: [Field; 12] = [
    field!(
        "dd07.issue_applies_to",
        "Applies To (Issues)",
        ISSUE,
        TextList,
        Current,
        now(IssueAppliesTo),
        unverified_description
),
    field!(
        "dd07.issue_code",
        "Issue Code",
        ISSUE,
        Text,
        Current,
        now(IssueCode),
        unverified_description
),
    field!(
        "dd07.probability_threshold",
        "Probability Threshold",
        RISK_MATRIX,
        Text,
        Current,
        now(ProbabilityThreshold),
        unverified_description
),
    field!(
        "dd07.project_risk_exposure",
        "Project Risk Exposure",
        PROJECT,
        Currency,
        Current,
        now(ProjectRiskExposure),
        vendor_formula
),
    field!(
        "dd07.project_risk_score",
        "Project Risk Score",
        PROJECT,
        Score,
        Current,
        now(ProjectRiskScore),
        vendor_formula
),
    field!(
        "dd07.threshold_range",
        "Range (Risk Thresholds)",
        RISK_THRESHOLD,
        Text,
        Current,
        now(RiskThresholdRange),
        unverified_description
),
    field!(
        "dd07.risk_scoring_matrix",
        "Risk Scoring Matrix",
        PROJECT,
        Text,
        Current,
        now(RiskScoringMatrix),
        unverified_description
),
    field!(
        "dd07.schedule_impact_threshold",
        "Schedule Impact Threshold",
        RISK_MATRIX,
        Text,
        Current,
        now(ScheduleImpactThreshold),
        unverified_description
),
    field!(
        "dd07.post_mitigated_score_text",
        "Score (Text) (Post-mitigated Response Plans)",
        RISK_RESPONSE,
        Text,
        Current,
        now(PostMitigatedScoreText),
        unverified_description
),
    field!(
        "dd07.pre_response_score_text",
        "Score (Text) (Pre-response Thresholds)",
        RISK,
        Text,
        Current,
        now(PreResponseScoreText),
        unverified_description
),
    field!(
        "dd07.tolerance_threshold",
        "Tolerance Threshold",
        RISK_MATRIX,
        Text,
        Current,
        now(ToleranceThreshold),
        unverified_description
),
    field!(
        "dd07.user_impact_threshold",
        "User Impact Threshold",
        RISK_MATRIX,
        Text,
        Current,
        now(UserImpactThreshold),
        unverified_description
),
];

use sam_domain::{
    project_issues::ProjectIssue,
    risk::{ProjectRisk, RiskMatrix as SamRiskMatrix},
    thresholds,
    workspace::ProjectDocument,
};
use serde::Serialize;
use std::collections::BTreeMap;

/// X6 owns native PRORISK/RISKTYPE identifiers, threat/opportunity, and status
/// crosswalks. The SAM register has no threat flag or Pre-Response Risk Exposure.
/// Project Risk Exposure and Project Risk Score need those operands to be complete.
pub(super) const X6_SCOPE: &str = "Risk and issue fields use SAM records. Native PRORISK/RISKTYPE codes, project risk totals and named threshold/response definitions require qualified inputs (X6/D5).";

pub(super) fn add_risk(values: &mut Values, risk: &ProjectRisk, matrix: Option<&SamRiskMatrix>) {
    values.put(
        PreResponseScoreText,
        matrix.and_then(|matrix| Some(Cell::Text(matrix.band(matrix.score(risk)?).into()))),
);
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum IssueOrigin {
    Authored,
    Threshold { threshold_id: String, check: u64 },
}

pub(super) struct IssueFields {
    generated: Option<BTreeMap<String, thresholds::Generated>>,
}

impl IssueFields {
    pub(super) fn new(doc: &ProjectDocument) -> Self {
        let generated = thresholds::edit_document(doc).ok().map(|records| {
            records
.into_iter()
.filter_map(|record| match record {
                    thresholds::Record::Generated(value) => Some((value.issue_id.clone(), value)),
                    _ => None,
                })
.collect()
        });
        Self { generated }
    }

    pub(super) fn add(
        &self,
        values: &mut Values,
        issue: &ProjectIssue,
        project: &str,
) -> Option<IssueOrigin> {
        // This is the saved SAM issue identifier. A native issue code crosswalk belongs to D5.
        values.put(IssueCode, Some(Cell::Text(issue.id.clone())));
        let generated = self.generated.as_ref().map(|rows| rows.get(&issue.id));
        let scope = if !issue.activity_ids.is_empty() {
            Some(
                issue
.activity_ids
.iter()
.map(|id| format!("Activity {id}"))
.collect(),
)
        } else {
            match generated {
                Some(Some(value)) => value.wbs_id.as_ref().map(|id| vec![format!("WBS {id}")]),
                Some(None) => Some(vec![format!("Project {project}")]),
                None => None,
            }
        };
        values.put(IssueAppliesTo, scope.map(Cell::TextList));
        if issue.activity_ids.is_empty() {
            let subject = match generated {
                Some(Some(value)) => value.wbs_id.as_deref(),
                Some(None) => Some(project),
                None => None,
            };
            values.put(IssueAppliesToWbs, subject.map(|id| Cell::Text(id.into())));
        }
        Some(match generated? {
            Some(value) => IssueOrigin::Threshold {
                threshold_id: value.threshold_id.clone(),
                check: value.check,
            },
            None => IssueOrigin::Authored,
        })
    }
}
