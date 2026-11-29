//! XML risks in (gapsF2b): the `Risk` and `ActivityRisk` business objects of the standard APIBusinessObjects schema (refapibo
//! register PRORISK carries in an XER. The writer is `compat_xml::from_xer_with_risks`. Every release's namespace reads the
//! same (`CompatXmlDocument` reads them all as the standard), and the schema's Risk fields are the same in 22.12 and 25.12's
//! exports SAM has seen; no XML export holding risks has been captured yet, so the values below are the schema's.
//!
//! Mapping (SAM field <- Risk element): id <- `Id` (else `R<ObjectId>`), name <- `Name`, description <- `Description`,
//! cause <- `Cause`, effect <- `Effect`, notes <- `Note`, response plan <- `ResponseDescription`, response type <-
//! `ResponseType`, status <- `Status`, type <- `Type`, category <- `CategoryName` (else the RiskCategory its
//! `RiskCategoryObjectId` names), owner <- the Resource `ResourceObjectId` names (else `ResourceId`), identified by <-
//! the Resource `IdentifiedByResourceObjectId` names, date identified <- `IdentifiedDate`, pre- and post-response
//! probability / schedule / cost <- the six `PreResponse*` / `PostResponse*` values as levels of the scoring matrix (by
//! label, without case). Activity links <- `ActivityRisk` (`RiskObjectId`, `ActivityObjectId` or `ActivityId`).
use crate::{risk_xer::Imported, xml::CompatXmlDocument};
use sam_domain::risk::{self, ProjectRisk, RiskMatrix, RiskStatus, RiskType};
use std::collections::{BTreeMap, BTreeSet};

/// XML's probability and impact values (RiskType's PreResponseProbability and the like), highest first.
pub const LEVELS: [&str; 6] = ["Very High", "High", "Medium", "Low", "Very Low", "Negligible"];

/// The XML spelling of a SAM matrix level label, when it is one of the standard.
pub fn compat_level(label: &str) -> Option<&'static str> {
    LEVELS.iter().copied().find(|l| l.eq_ignore_ascii_case(label.trim()))
}

fn plain_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

fn status_of(text: &str) -> Option<RiskStatus> {
    [RiskStatus::Proposed, RiskStatus::Open, RiskStatus::Active, RiskStatus::Rejected, RiskStatus::Managed, RiskStatus::Impacted, RiskStatus::Accepted, RiskStatus::Closed]
.into_iter()
.find(|s| s.label().eq_ignore_ascii_case(text.trim()))
}

/// The risks of an XML file (every project's Risk records, or the top-level ones), with their activity links.
/// A record SAM cannot hold refuses the whole read, naming it; values SAM has no place for are named in the notes.
pub fn risks_from_xml(bytes: Vec<u8>, matrix: &RiskMatrix) -> Result<Imported, String> {
    let doc = CompatXmlDocument::parse(bytes)?;
    let records = doc.records();
    let leaf = |leaves: &BTreeMap<String, Option<String>>, name: &str| leaves.get(name).cloned().flatten().unwrap_or_default();
    let by_object = |element: &str, value: &str| -> BTreeMap<String, String> {
        records.iter().filter(|r| r.element == element)
.filter_map(|r| Some((r.leaves.get("ObjectId").cloned().flatten()?, r.leaves.get(value).cloned().flatten()?)))
.collect()
    };
    let activities = by_object("Activity", "Id");
    let resources = by_object("Resource", "Id");
    let categories = by_object("RiskCategory", "Name");
    let mut notes = Vec::new();
    let mut risks: Vec<ProjectRisk> = Vec::new();
    let mut object_of: BTreeMap<String, usize> = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for r in records.iter().filter(|r| r.element == "Risk") {
        let get = |name: &str| leaf(&r.leaves, name);
        let object = get("ObjectId");
        let code = get("Id");
        let id = if plain_id(code.trim()) && !taken.contains(&code.trim().to_ascii_lowercase()) { code.trim().to_owned() } else { format!("R{}", object.trim()) };
        if !plain_id(&id) || !taken.insert(id.to_ascii_lowercase()) {
            return Err(format!("XML Risk with ObjectId {object:?}: no usable SAM risk ID (Id {code:?}) and R<ObjectId> is empty, invalid or repeated."));
        }
        let mut level = |levels: &[risk::Level], name: &str| {
            let raw = get(name);
            let found = levels.iter().find(|l| l.label.eq_ignore_ascii_case(raw.trim())).map(|l| l.label.clone());
            if found.is_none() && !raw.trim().is_empty() {
                notes.push(format!("Risk {id}: {name} {raw:?} is not a level of the scoring matrix; it is left empty."));
            }
            found
        };
        let (probability, cost_impact, schedule_impact) = (
            level(&matrix.probability, "PreResponseProbability"),
            level(&matrix.impact, "PreResponseCostImpact"),
            level(&matrix.impact, "PreResponseScheduleImpact"),
);
        let (post_probability, post_cost_impact, post_schedule_impact) = (
            level(&matrix.probability, "PostResponseProbability"),
            level(&matrix.impact, "PostResponseCostImpact"),
            level(&matrix.impact, "PostResponseScheduleImpact"),
);
        let status = status_of(&get("Status"));
        if status.is_none() && !get("Status").trim().is_empty() {
            notes.push(format!("Risk {id}: Status {:?} is not a status SAM knows; it reads as Open.", get("Status")));
        }
        let response = get("ResponseType");
        let response_type = (!response.trim().is_empty()).then(|| response.trim().to_owned());
        let category = Some(get("CategoryName")).filter(|c| !c.trim().is_empty())
.or_else(|| categories.get(&get("RiskCategoryObjectId")).cloned())
.map(|c| c.trim().to_owned())
.filter(|c| !c.is_empty() && c.len() <= 64 && !c.chars().any(char::is_control));
        let owner = resources.get(&get("ResourceObjectId")).cloned().or_else(|| Some(get("ResourceId")).filter(|r| !r.trim().is_empty()))
.map(|r| r.trim().to_owned()).filter(|r| plain_id(r));
        if owner.is_none() && !(get("ResourceObjectId").is_empty() && get("ResourceId").is_empty()) {
            notes.push(format!("Risk {id}: its owner names no resource SAM can use; the owner stays empty."));
        }
        let identified_by = resources.get(&get("IdentifiedByResourceObjectId")).cloned()
.filter(|n| !n.is_empty() && n.trim() == n && n.len() <= 64 && !n.chars().any(char::is_control));
        let date = get("IdentifiedDate");
        let date_identified = date.get(..10).filter(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok() && *d >= "1900-01-01").map(str::to_owned);
        let name = if get("Name").trim().is_empty() { id.clone() } else { get("Name").trim().to_owned() };
        let risk = ProjectRisk {
            id: id.clone(),
            name,
            description: get("Description"),
            status: status.unwrap_or(RiskStatus::Open),
            category,
            owner_resource_id: owner,
            identified_by,
            date_identified,
            cause: get("Cause"),
            effect: get("Effect"),
            probability,
            cost_impact,
            schedule_impact,
            response_plan: get("ResponseDescription"),
            cost_exposure: None,
            activity_ids: vec![],
            compat: None,
            risk_type: RiskType::parse(&get("Type")),
            response_type,
            post_probability,
            post_schedule_impact,
            post_cost_impact,
            notes: get("Note"),
        };
        risk.validate().map_err(|e| format!("XML risk {id}: {e}"))?;
        object_of.insert(object, risks.len());
        risks.push(risk);
    }
    let mut unlinked = 0usize;
    for link in records.iter().filter(|r| r.element == "ActivityRisk") {
        let get = |name: &str| leaf(&link.leaves, name);
        let activity = activities.get(&get("ActivityObjectId")).cloned().or_else(|| Some(get("ActivityId")).filter(|a| !a.trim().is_empty()));
        match (object_of.get(&get("RiskObjectId")), activity) {
            (Some(&index), Some(activity)) if !risks[index].activity_ids.contains(&activity) => risks[index].activity_ids.push(activity),
            (Some(_), Some(_)) => {}
            _ => unlinked += 1,
        }
    }
    if unlinked > 0 {
        notes.push(format!("{unlinked} ActivityRisk link(s) name a risk or activity the file does not hold; they were left out."));
    }
    if risks.is_empty() {
        return Err("The XML file holds no Risk records.".into());
    }
    risk::validate_risks(&risks)?;
    Ok(Imported { risks, matrix: None, notes })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = concat!(r#"<?xml version="1.0" encoding="utf-8"?>
<APIBusinessObjects xmlns=""#, crate::xml_ns_prefix!(), r#"22.12/API/BusinessObjects" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
  <Resource><Id>PAT</Id><Name>Pat</Name><ObjectId>7</ObjectId></Resource>
  <Project ObjectId="1">
    <Id>RX</Id>
    <Activity><Id>A1</Id><Name>Dig</Name><ObjectId>11</ObjectId></Activity>
    <Risk><CategoryName>Design</CategoryName><Cause>Late drawings</Cause><Description>Text</Description><Effect>Delay</Effect><Id>RK1</Id><IdentifiedDate>2026-03-02T00:00:00</IdentifiedDate><Name>Late permit</Name><Note>Call weekly</Note><ObjectId>501</ObjectId><PostResponseCostImpact>Low</PostResponseCostImpact><PostResponseProbability>Low</PostResponseProbability><PostResponseScheduleImpact /><PreResponseCostImpact>Very High</PreResponseCostImpact><PreResponseProbability>High</PreResponseProbability><PreResponseScheduleImpact>Negligible</PreResponseScheduleImpact><ResourceObjectId>7</ResourceObjectId><ResponseDescription>Apply early</ResponseDescription><ResponseType>Reduce</ResponseType><Status>Managed</Status><Type>Threat</Type></Risk>
    <ActivityRisk><ActivityObjectId>11</ActivityObjectId><ProjectObjectId>1</ProjectObjectId><RiskObjectId>501</RiskObjectId></ActivityRisk>
  </Project>
</APIBusinessObjects>"#);

    #[test]
    fn a_compat_xml_risk_reads_into_sam_fields_with_its_activity_link() {
        let got = risks_from_xml(XML.as_bytes().to_vec(), &RiskMatrix::default()).unwrap();
        let r = &got.risks[0];
        assert_eq!((r.id.as_str(), r.name.as_str(), r.category.as_deref(), r.owner_resource_id.as_deref()), ("RK1", "Late permit", Some("Design"), Some("PAT")));
        assert_eq!((r.status, r.risk_type, r.response_type.as_deref(), r.response_plan.as_str()), (RiskStatus::Managed, Some(RiskType::Threat), Some("Reduce"), "Apply early"));
        assert_eq!((r.probability.as_deref(), r.cost_impact.as_deref(), r.schedule_impact.as_deref()), (Some("High"), Some("Very High"), None));
        assert_eq!((r.post_probability.as_deref(), r.post_cost_impact.as_deref(), r.post_schedule_impact.as_deref()), (Some("Low"), Some("Low"), None));
        assert_eq!((r.notes.as_str(), r.date_identified.as_deref(), r.activity_ids.as_slice()), ("Call weekly", Some("2026-03-02"), &["A1".to_string()][..]));
        // SAM's default matrix has no Negligible level: named, left empty.
        assert!(got.notes.iter().any(|n| n.contains("Negligible")));
        assert!(risks_from_xml(XML.replace("<Risk>", "<Other>").replace("</Risk>", "</Other>").into_bytes(), &RiskMatrix::default()).is_err());
    }
}
