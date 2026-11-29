//! WBS.AnticipatedFinishDate; the project's own element's anticipated dates on the Project element). Import reads them,
//! an unchanged export is the retained bytes, and an edited export changes only those elements (a nil date element is
//! replaced whole, a cleared date becomes nil). The fixture is synthetic, in the shape of an XML export (the same
//! shape as xml_import_contract.rs). Written for the end-of-build test run (not run when written).
use sam_domain::wbs_details::{self, WbsDetails, WbsStatus};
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

fn activity(id: &str, object: u32, name: &str, hours: &str, finish: &str, wbs: u32) -> String {
    format!(
        "    <Activity>
      <ActualDuration>0</ActualDuration>
      <ActualLaborCost>0</ActualLaborCost>
      <AtCompletionDuration>{hours}</AtCompletionDuration>
      <CalendarObjectId>639</CalendarObjectId>
      <DurationType>Fixed Duration and Units</DurationType>
      <ExpectedFinishDate xsi:nil=\"true\" />
      <FinishDate>{finish}</FinishDate>
      <GUID>{{C421F4C1-7162-447F-878A-D583B648AA{object:02}}}</GUID>
      <Id>{id}</Id>
      <Name>{name}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentComplete>0</PercentComplete>
      <PercentCompleteType>Duration</PercentCompleteType>
      <PlannedDuration>{hours}</PlannedDuration>
      <PlannedFinishDate>{finish}</PlannedFinishDate>
      <PrimaryConstraintType xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <RemainingDuration>{hours}</RemainingDuration>
      <Status>Not Started</Status>
      <Type>Task Dependent</Type>
      <WBSObjectId>{wbs}</WBSObjectId>
    </Activity>
"
)
}

/// Two WBS elements as expected: WORK is Planned with an anticipated start and a nil finish; NEXT is Active with
/// both dates nil. The Project element carries the project's anticipated finish.
fn fixture() -> String {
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
    <AnticipatedFinishDate>2026-12-18T17:00:00</AnticipatedFinishDate>
    <AnticipatedStartDate xsi:nil=\"true\" />
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <CurrentBaselineProjectObjectId xsi:nil=\"true\" />
    <DataDate>2026-11-09T08:00:00</DataDate>
    <GUID>{{64CEBD3C-C7FE-4C21-92D4-A236AF4BC214}}</GUID>
    <Id><![CDATA[SYN-001]]></Id>
    <Name><![CDATA[Synthetic XML project]]></Name>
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
      <AnticipatedFinishDate xsi:nil=\"true\" />
      <AnticipatedStartDate>2026-11-16T08:00:00</AnticipatedStartDate>
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
      <Status>Planned</Status>
    </WBS>
    <WBS>
      <AnticipatedFinishDate xsi:nil=\"true\" />
      <AnticipatedStartDate xsi:nil=\"true\" />
      <Code>NEXT</Code>
      <Name>Synthetic next</Name>
      <ObjectId>3684</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>2</SequenceNumber>
      <Status>Active</Status>
    </WBS>
{a1}{a2}    <Relationship>
      <Lag>0</Lag>
      <ObjectId>1232</ObjectId>
      <PredecessorActivityObjectId>35847</PredecessorActivityObjectId>
      <PredecessorProjectObjectId>369</PredecessorProjectObjectId>
      <SuccessorActivityObjectId>35848</SuccessorActivityObjectId>
      <SuccessorProjectObjectId>369</SuccessorProjectObjectId>
      <Type>Finish to Start</Type>
    </Relationship>
    <ScheduleOptions>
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
        a1 = activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00", 3683),
        a2 = activity("A1010", 35848, "Complete test work", "24", "2026-11-13T17:00:00", 3684),
)
}

fn import(xml: &str) -> xml_import::XmlPreview {
    xml_import::preview(xml.as_bytes().to_vec(), ctx()).unwrap_or_else(|e| panic!("{e}"))
}

fn changed_lines(a: &[u8], b: &[u8]) -> Vec<(String, String)> {
    let (a, b) = (String::from_utf8(a.to_vec()).unwrap(), String::from_utf8(b.to_vec()).unwrap());
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    assert_eq!(la.len(), lb.len(), "line count changed");
    la.into_iter().zip(lb).filter(|(x, y)| x != y).map(|(x, y)| (x.trim().to_owned(), y.trim().to_owned())).collect()
}

/// The SAM WBS ID the import gave the element with this ObjectId (found by the fixture's element name).
fn sam_wbs(p: &xml_import::XmlPreview, object: &str) -> String {
    let name = match object {
        "3683" => "Synthetic work",
        "3684" => "Synthetic next",
        other => panic!("no fixture WBS with ObjectId {other}"),
    };
    p.document.wbs_names.iter().find(|(_, n)| *n == name).map(|(id, _)| id.clone()).unwrap_or_else(|| panic!("no WBS named {name}: {:?}", p.document.wbs_names))
}

#[test]
fn import_reads_each_elements_status_and_anticipated_dates_and_the_projects_dates() {
    let xml = fixture();
    let p = import(&xml);
    let (work, next) = (sam_wbs(&p, "3683"), sam_wbs(&p, "3684"));
    let root = p.document.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    assert_eq!(
        wbs_details::of(&p.document, &work),
        WbsDetails { status: WbsStatus::Planned, anticipated_start: Some("2026-11-16 08:00".into()), anticipated_finish: None }
);
    // The standard new-element values are stored as no entry.
    assert!(!p.document.wbs_details.as_ref().unwrap().contains_key(&next));
    // The project's element carries the project's anticipated dates and no status of its own.
    assert_eq!(
        wbs_details::of(&p.document, &root),
        WbsDetails { status: WbsStatus::Active, anticipated_start: None, anticipated_finish: Some("2026-12-18 17:00".into()) }
);
    assert!(wbs_details::validate(&p.document).is_ok());
}

#[test]
fn an_unchanged_export_is_the_retained_bytes() {
    let xml = fixture();
    let p = import(&xml);
    let out = xml_export::export(&p.document, false).unwrap();
    assert!(out.report.unchanged && out.report.edits.is_empty());
    assert_eq!(out.bytes, xml.as_bytes());
}

#[test]
fn an_edit_writes_only_the_status_and_date_elements_and_reads_back() {
    let xml = fixture();
    let p = import(&xml);
    let (work, next) = (sam_wbs(&p, "3683"), sam_wbs(&p, "3684"));
    let root = p.document.input.wbs.iter().find(|w| w.parent.is_none()).unwrap().id.clone();
    let mut d = p.document.clone();
    // WORK: Planned -> Inactive, its start cleared (becomes nil), a finish where the file had nil.
    wbs_details::set(&mut d, &work, WbsDetails { status: WbsStatus::Inactive, anticipated_start: None, anticipated_finish: Some("2026-12-04 17:00".into()) }).unwrap();
    // NEXT: Active -> What-If.
    wbs_details::set(&mut d, &next, WbsDetails { status: WbsStatus::WhatIf, ..WbsDetails::default() }).unwrap();
    // The project's anticipated start, on the Project element.
    wbs_details::set(&mut d, &root, WbsDetails { anticipated_start: Some("2026-11-09 08:00".into()), anticipated_finish: Some("2026-12-18 17:00".into()), ..WbsDetails::default() }).unwrap();
    let out = xml_export::export(&d, false).unwrap();
    let mut diff = changed_lines(xml.as_bytes(), &out.bytes);
    diff.sort();
    let mut expected: Vec<(String, String)> = [
        ("<AnticipatedStartDate xsi:nil=\"true\" />", "<AnticipatedStartDate>2026-11-09T08:00:00</AnticipatedStartDate>"),
        ("<AnticipatedFinishDate xsi:nil=\"true\" />", "<AnticipatedFinishDate>2026-12-04T17:00:00</AnticipatedFinishDate>"),
        ("<AnticipatedStartDate>2026-11-16T08:00:00</AnticipatedStartDate>", "<AnticipatedStartDate xsi:nil=\"true\" />"),
        ("<Status>Planned</Status>", "<Status>Inactive</Status>"),
        ("<Status>Active</Status>", "<Status>What-If</Status>"),
    ]
.into_iter()
.map(|(a, b)| (a.to_owned(), b.to_owned()))
.collect();
    expected.sort();
    assert_eq!(diff, expected);
    assert_eq!(out.report.edits.len(), 5, "{:?}", out.report.edits);

    let again = import(&String::from_utf8(out.bytes).unwrap());
    for id in [&work, &next, &root] {
        assert_eq!(wbs_details::of(&again.document, id), wbs_details::of(&d, id), "{id}");
    }
}

#[test]
fn a_status_or_date_sam_cannot_read_is_named_and_left_in_the_file() {
    let xml = fixture()
.replacen("<Status>Planned</Status>", "<Status>Someday</Status>", 1)
.replacen("<AnticipatedStartDate>2026-11-16T08:00:00</AnticipatedStartDate>", "<AnticipatedStartDate>2026-11-16T08:00:30</AnticipatedStartDate>", 1);
    let p = import(&xml);
    let work = sam_wbs(&p, "3683");
    assert_eq!(wbs_details::of(&p.document, &work), WbsDetails::default());
    assert!(p.report.notes.iter().any(|n| n.contains("Someday")), "{:?}", p.report.notes);
    assert!(p.report.notes.iter().any(|n| n.contains("AnticipatedStartDate")), "{:?}", p.report.notes);
    // Nothing was changed, so the export is the file as it came in.
    assert_eq!(xml_export::export(&p.document, false).unwrap().bytes, xml.as_bytes());
}
