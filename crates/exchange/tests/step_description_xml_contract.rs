//! admits several of them (they stay in the retained file), an unchanged export is the retained bytes with every step
//! and description, and SAM's reader gives each step's description back in SAM's form. The fixture is synthetic, in the
//! shape of an XML export (the shape of wbs_details_xml_contract.rs; the ActivityStep fields are the standard API names, no the standard behaviour
//! XML export with steps has been captured yet). Written for the end-of-build test run (not run when written).
use sam_exchange::{project_import::ImportContext, steps_exchange, xml::{CompatXmlDocument, COMPAT_NAMESPACE}, xml_export, xml_import};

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

fn activity(id: &str, object: u32, name: &str, hours: &str, finish: &str) -> String {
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
      <WBSObjectId>3683</WBSObjectId>
    </Activity>
"
)
}

fn step(object: u32, activity: u32, seq: u32, name: &str, description: &str, done: bool) -> String {
    let (completed, percent) = if done { ("1", "1") } else { ("0", "0") };
    let description = if description.is_empty() { "<Description />".to_owned() } else { format!("<Description>{description}</Description>") };
    format!(
        "    <ActivityStep>
      <ActivityObjectId>{activity}</ActivityObjectId>
      {description}
      <IsCompleted>{completed}</IsCompleted>
      <Name>{name}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentComplete>{percent}</PercentComplete>
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>{seq}</SequenceNumber>
      <Weight>1</Weight>
    </ActivityStep>
"
)
}

/// Two activities; A1000 has two steps (one with a formatted description, the standard memo escaped in the element), A1010
/// one with a plain description.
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
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <CurrentBaselineProjectObjectId xsi:nil=\"true\" />
    <DataDate>2026-11-09T08:00:00</DataDate>
    <GUID>{{64CEBD3C-C7FE-4C21-92D4-A236AF4BC214}}</GUID>
    <Id><![CDATA[SYN-STEPS]]></Id>
    <Name><![CDATA[Synthetic steps project]]></Name>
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
      <AnticipatedStartDate xsi:nil=\"true\" />
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
      <Status>Active</Status>
    </WBS>
{a1}{a2}{s1}{s2}{s3}    <Relationship>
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
        a1 = activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00"),
        a2 = activity("A1010", 35848, "Complete test work", "24", "2026-11-13T17:00:00"),
        s1 = step(901, 35847, 1, "Torque", "&lt;HTML&gt;&lt;BODY&gt;&lt;P&gt;Check &lt;B&gt;all&lt;/B&gt; bolts&lt;/P&gt;&lt;/BODY&gt;&lt;/HTML&gt;", false),
        s2 = step(902, 35847, 0, "Inspect", "", true),
        s3 = step(903, 35848, 0, "Sign off", "plain &amp; simple", false),
)
}

#[test]
fn several_steps_import_and_an_unchanged_export_keeps_them_byte_for_byte() {
    let xml = fixture();
    let p = xml_import::preview(xml.as_bytes().to_vec(), ctx()).unwrap_or_else(|e| panic!("{e}"));
    let out = xml_export::export(&p.document, false).unwrap();
    assert!(out.report.unchanged && out.report.edits.is_empty());
    assert_eq!(out.bytes, xml.as_bytes());
    assert_eq!(out.bytes.windows(b"<ActivityStep>".len()).filter(|w| *w == b"<ActivityStep>").count(), 3);
}

#[test]
fn the_reader_gives_each_steps_description_back_clean_in_order() {
    let doc = CompatXmlDocument::parse(fixture().into_bytes()).unwrap();
    let steps = steps_exchange::steps_from_xml(&doc, Some("SYN-STEPS")).unwrap();
    let got: Vec<(&str, &str, bool, &str)> = steps.iter().map(|s| (s.activity_id.as_str(), s.name.as_str(), s.completed, s.description.as_str())).collect();
    assert_eq!(got, [
        ("A1000", "Inspect", true, ""),
        ("A1000", "Torque", false, "<p>Check <strong>all</strong> bolts</p>"),
        ("A1010", "Sign off", false, "<p>plain &amp; simple</p>"),
    ]);
    assert_eq!(steps[0].percent_complete, "100");
    for s in &steps {
        assert!(sam_domain::activity_steps::check_description(&s.description).is_ok());
    }
    assert!(steps_exchange::steps_from_xml(&doc, Some("OTHER")).unwrap().is_empty());
}
