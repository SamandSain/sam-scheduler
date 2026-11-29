//! exports write it on every Activity and on no WBS element). Import reads it into the top-down activity weights after
//! the projection (the XER-shaped source stays as earlier builds made it), an unchanged export is the retained bytes,
//! synthetic, in the shape of an XML export (the same shape as wbs_details_xml_contract.rs). Written for the
//! end-of-build test run (not run when written).
use sam_exchange::{project_import::ImportContext, xml::COMPAT_NAMESPACE, xml_export, xml_import};

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn week() -> String {
    let mut out = String::from("      <StandardWorkWeek>\n");
    for day in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
        out.push_str(&format!("        <StandardWorkHours>\n          <DayOfWeek>{day}</DayOfWeek>\n"));
        if (day != "Sunday") && (day != "Saturday") {
            out.push_str("          <WorkTime>\n            <Start>08:00:00</Start>\n            <Finish>11:59:00</Finish>\n          </WorkTime>\n          <WorkTime>\n            <Start>13:00:00</Start>\n            <Finish>16:59:00</Finish>\n          </WorkTime>\n");
        } else {
            out.push_str("          <WorkTime xsi:nil=\"true\" />\n");
        }
        out.push_str("        </StandardWorkHours>\n");
    }
    out.push_str("      </StandardWorkWeek>\n");
    out
}

fn activity(id: &str, object: u32, weight: &str, finish: &str) -> String {
    format!(
        "    <Activity>
      <ActualDuration>0</ActualDuration>
      <ActualLaborCost>0</ActualLaborCost>
      <AtCompletionDuration>8</AtCompletionDuration>
      <CalendarObjectId>639</CalendarObjectId>
      <DurationType>Fixed Duration and Units</DurationType>
      <EstimatedWeight>{weight}</EstimatedWeight>
      <ExpectedFinishDate xsi:nil=\"true\" />
      <FinishDate>{finish}</FinishDate>
      <GUID>{{C421F4C1-7162-447F-878A-D583B648AA{object:02}}}</GUID>
      <Id>{id}</Id>
      <Name>Work {id}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentComplete>0</PercentComplete>
      <PercentCompleteType>Duration</PercentCompleteType>
      <PlannedDuration>8</PlannedDuration>
      <PlannedFinishDate>{finish}</PlannedFinishDate>
      <PrimaryConstraintType xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <RemainingDuration>8</RemainingDuration>
      <Status>Not Started</Status>
      <Type>Task Dependent</Type>
      <WBSObjectId>3683</WBSObjectId>
    </Activity>
"
)
}

/// One WBS element and three activities weighing 1 (the standard default), 2.5 and 0.
fn fixture(weights: [&str; 3]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>
<APIBusinessObjects xmlns=\"{COMPAT_NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">
  <Currency>
    <Id>CAD</Id>
    <ObjectId>1</ObjectId>
  </Currency>
  <Project>
    <ActivityDefaultCalendarObjectId>639</ActivityDefaultCalendarObjectId>
    <ActivityIdIncrement>10</ActivityIdIncrement>
    <ActivityIdPrefix>A</ActivityIdPrefix>
    <ActivityIdSuffix>1000</ActivityIdSuffix>
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <CurrentBaselineProjectObjectId xsi:nil=\"true\" />
    <DataDate>2026-11-09T08:00:00</DataDate>
    <GUID>{{64CEBD3C-C7FE-4C21-92D4-A236AF4BC214}}</GUID>
    <Id><![CDATA[SYN-EW]]></Id>
    <Name><![CDATA[Synthetic weights]]></Name>
    <ObjectId>369</ObjectId>
    <ParentEPSObjectId>3667</ParentEPSObjectId>
    <PlannedStartDate>2026-11-09T08:00:00</PlannedStartDate>
    <WBSObjectId>3682</WBSObjectId>
    <Calendar>
      <BaseCalendarObjectId xsi:nil=\"true\" />
      <HoursPerDay>8</HoursPerDay>
      <HoursPerMonth>160</HoursPerMonth>
      <HoursPerWeek>40</HoursPerWeek>
      <HoursPerYear>1920</HoursPerYear>
      <IsDefault>0</IsDefault>
      <IsPersonal>0</IsPersonal>
      <Name>SYN-5D</Name>
      <ObjectId>639</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <Type>Project</Type>
{week}    </Calendar>
    <WBS>
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
      <Status>Active</Status>
    </WBS>
{a1}{a2}{a3}    <ScheduleOptions>
      <CalculateFloatBasedOnFinishDate>1</CalculateFloatBasedOnFinishDate>
      <ComputeTotalFloatType>Smallest of Start Float and Finish Float</ComputeTotalFloatType>
      <IgnoreOtherProjectRelationships>0</IgnoreOtherProjectRelationships>
      <MakeOpenEndedActivitiesCritical>0</MakeOpenEndedActivitiesCritical>
      <MultipleFloatPathsEnabled>0</MultipleFloatPathsEnabled>
      <OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType>
      <ProjectObjectId>369</ProjectObjectId>
      <RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar>
      <StartToStartLagCalculationType>0</StartToStartLagCalculationType>
      <UseExpectedFinishDates>1</UseExpectedFinishDates>
    </ScheduleOptions>
  </Project>
</APIBusinessObjects>
",
        week = week(),
        a1 = activity("A1000", 35847, weights[0], "2026-11-09T17:00:00"),
        a2 = activity("A1010", 35848, weights[1], "2026-11-09T17:00:00"),
        a3 = activity("A1020", 35849, weights[2], "2026-11-09T17:00:00"),
)
}

fn import(xml: &str) -> xml_import::XmlPreview {
    xml_import::preview(xml.as_bytes().to_vec(), ctx()).unwrap_or_else(|e| panic!("{e}"))
}

/// The activity weights by activity code (the import names activities by their Id).
fn weights(p: &xml_import::XmlPreview) -> Vec<(String, String)> {
    let store = sam_domain::top_down::read(&p.document).unwrap();
    store.activity_weights.into_iter().collect()
}

#[test]
fn import_reads_each_activitys_estimated_weight_and_leaves_the_default_out() {
    let p = import(&fixture(["1", "2.5", "0"]));
    assert_eq!(weights(&p), [("A1010".to_owned(), "2.5".to_owned()), ("A1020".to_owned(), "0".to_owned())]);
    // XML writes whole weights as "1.0" too: the same weights.
    let p = import(&fixture(["1.0", "2.50", "0.0"]));
    assert_eq!(weights(&p), [("A1010".to_owned(), "2.5".to_owned()), ("A1020".to_owned(), "0".to_owned())]);
}

#[test]
fn an_unchanged_export_is_the_retained_bytes_also_for_an_older_import() {
    let xml = fixture(["1", "2.5", "0"]);
    let p = import(&xml);
    let out = xml_export::export(&p.document, false).unwrap();
    assert!(out.report.unchanged);
    assert_eq!(out.bytes, xml.as_bytes());
    let mut older = p.document.clone();
    let mut store = sam_domain::top_down::read(&older).unwrap();
    store.activity_weights.clear();
    sam_domain::top_down::write(&mut older, &store).unwrap();
    let out = xml_export::export(&older, false).unwrap();
    assert!(out.report.unchanged);
    assert_eq!(out.bytes, xml.as_bytes());
}

#[test]
fn every_release_namespace_reads_the_same_weights() {
    let xml = fixture(["1", "2.5", "0"]);
    let want = weights(&import(&xml));
    // The 15.2 release (a public export) and 25.12 both write EstimatedWeight on every Activity.
    for release in ["V15.2", "V25.12"] {
        let other = xml.replacen("/V22.12/", &format!("/{release}/"), 1);
        assert_eq!(weights(&import(&other)), want, "{release}");
    }
}

#[test]
fn a_weight_sam_cannot_hold_is_named_and_left_in_the_file() {
    let p = import(&fixture(["1", "2.00005", "-1"]));
    assert!(weights(&p).is_empty());
    let notes = &p.report.notes;
    assert!(notes.iter().any(|n| n.contains("A1010") && n.contains("EstimatedWeight")), "{notes:?}");
    assert!(notes.iter().any(|n| n.contains("A1020") && n.contains("EstimatedWeight")), "{notes:?}");
    assert_eq!(sam_domain::top_down::weight_from_compat("1.0"), Ok(None));
    assert_eq!(sam_domain::top_down::weight_from_compat("3.2500"), Ok(Some("3.25".into())));
}
