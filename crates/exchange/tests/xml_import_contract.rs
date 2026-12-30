//! EXCHANGE-004-XML-TASK-PROFILE and EXCHANGE-013-XML-PRECISION: import admission and refusals,
//! exact text, and the source-preserving export diff. The fixture is constructed (synthetic) in
//! and its XER when that private corpus is present.
use sam_domain::schedule::{Hours, SignedHours};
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
      <Code>WORK</Code>
      <Name>Synthetic work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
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
        a1 = activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00"),
        a2 = activity("A1010", 35848, "Complete test work", "24", "2026-11-13T17:00:00"),
)
}
fn import(xml: &str) -> Result<xml_import::XmlPreview, String> {
    xml_import::preview(xml.as_bytes().to_vec(), ctx())
}
fn refused(xml: &str, must_name: &str) {
    let e = import(xml).err().unwrap_or_else(|| panic!("accepted, expected a refusal naming {must_name}"));
    assert!(e.contains(must_name), "{e}");
    assert!(e.contains("not imported"), "{e}");
}
fn accepted(xml: &str) {
    if let Err(e) = import(xml) {
        panic!("The standard behaviour imports this file, so SAM must not refuse it: {e}");
    }
}
fn changed_lines(a: &[u8], b: &[u8]) -> Vec<(String, String)> {
    let (a, b) = (String::from_utf8(a.to_vec()).unwrap(), String::from_utf8(b.to_vec()).unwrap());
    let (la, lb): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    assert_eq!(la.len(), lb.len(), "line count changed");
    la.into_iter().zip(lb).filter(|(x, y)| x != y).map(|(x, y)| (x.trim().to_owned(), y.trim().to_owned())).collect()
}

#[test]
fn imports_the_supported_profile_with_exact_values() {
    let p = import(&fixture()).unwrap();
    let doc = &p.document;
    assert_eq!((p.report.activities, p.report.relationships, p.report.calendars), (2, 1, 1));
    assert_eq!(doc.input.project.id, "SYN-001");
    assert_eq!(doc.input.project.data_date, "2026-11-09 08:00");
    assert_eq!(doc.name, "Synthetic XML project");
    let a = &doc.input.activities;
    assert_eq!((a[0].id.as_str(), a[0].duration_hours.minutes(), a[1].duration_hours.minutes()), ("A1000", 960, 1440));
    assert_eq!(doc.activity_names["A1010"], "Complete test work");
    assert_eq!(doc.input.relationships[0].lag_hours.minutes(), 0);
    assert_eq!(doc.input.relationships[0].predecessor, "A1000");
    // 08:00-11:59 and 13:00-16:59 are the standard 08:00-12:00 and 13:00-17:00.
    assert_eq!(doc.input.calendar.work_intervals, vec![["08:00".to_owned(), "12:00".to_owned()], ["13:00".to_owned(), "17:00".to_owned()]]);
    assert_eq!(doc.input.calendar.working_weekdays, vec![1, 2, 3, 4, 5]);
    assert_eq!(doc.activity_planned_finishes["A1000"], "2026-11-10 17:00");
    assert!(p.report.calculation_blockers.is_empty(), "{:?}", p.report.calculation_blockers);
    assert!(p.report.retained_elements.contains_key("Currency"));
    // The Activity GUID is interpreted since N14 (4c2a4fc4: BL Match by GUID needs it), no longer only retained.
    assert!(!p.report.retained_elements.contains_key("Project/Activity/GUID"), "{:?}", p.report.retained_elements);
    assert!(p.report.interpreted_elements.contains(&"Project/Activity/GUID".to_owned()));
    assert!(p.report.interpreted_elements.contains(&"Project/Activity/PlannedDuration".to_owned()));
    // The fixture's GUID text is not a well-formed GUID (15-digit last group), so it is kept as written.
    assert_eq!(doc.activity_guids["A1000"], "{C421F4C1-7162-447F-878A-D583B648AA35847}");
    // The original bytes ride with the project and come back checked.
    let xml = xml_import::retained_xml(doc.source_xer.as_ref().unwrap()).unwrap().unwrap();
    assert_eq!(xml, fixture().as_bytes());
}

#[test]
fn activity_guids_are_stored_in_the_form_compat_writes_to_xer() {
    let xml = fixture()
.replacen("D583B648AA35847}", "D583B648AADB}", 1)
.replacen("{C421F4C1-7162-447F-878A-D583B648AA35848}", "{7a0d8b44-6293-4382-9499-6036e21c7f2c}", 1);
    let doc = import(&xml).unwrap().document;
    assert_eq!(doc.activity_guids["A1000"], "wfQhxGJxf0SHitWDtkiq2w");
    assert_eq!(doc.activity_guids["A1010"], "RIsNepNigkOUmWA24hx/LA");
}

#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn matches_the_xer_import_of_the_same_retained_project_when_present() {
    let root = std::path::Path::new(r"compat-reference/first-schedule");
    // The "after" export is the frozen held-out case of the runtime run, so development uses "before" only.
    for case in ["before"] {
        let (xml, xer) = (root.join(case).join("compat-export.xml"), root.join(case).join("compat-export.xer"));
        if !xml.exists() || !xer.exists() {
            eprintln!("skipped: {case} not present");
            continue;
        }
        let from_xml = xml_import::preview(std::fs::read(&xml).unwrap(), ctx()).unwrap();
        let from_xer = sam_exchange::project_import::preview(std::fs::read(&xer).unwrap(), sam_exchange::TextEncoding::Windows1252, ctx()).unwrap();
        let (mut a, mut b) = (serde_json::to_value(&from_xml.document).unwrap(), serde_json::to_value(&from_xer.document).unwrap());
        for v in [&mut a, &mut b] {
            let o = v.as_object_mut().unwrap();
            o.remove("source_xer");
            o["input"].as_object_mut().unwrap().remove("case_id");
            o["input"].as_object_mut().unwrap().remove("origin");
            o["settings"].as_object_mut().unwrap().remove("origin");
        }
        let mut differing = Vec::new();
        json_differences("", &a, &b, &mut differing);
        assert!(differing.is_empty(), "{case}: the XML import differs from the XER import at: {}", differing.iter().take(12).cloned().collect::<Vec<_>>().join("; "));
        assert_eq!(from_xml.report.calculation_blockers, from_xer.report.calculation_blockers, "{case}");
    }
}

#[test]
fn refuses_what_the_profile_does_not_name_and_imports_nothing() {
    let base = fixture();
    refused(&base.replace("  </Project>\n", "  </Project>\n  <Resource><Id>R1</Id></Resource>\n"), "Resource");
    refused(&base.replace("  </Project>\n", "  </Project>\n  <Project><Id>X</Id></Project>\n"), "more than one Project");
    refused(&base.replace("<Status>Not Started</Status>", "<Status>Completed</Status>"), "ActualStartDate");
    refused(&base.replace("<Status>Not Started</Status>", "<Status>Suspended</Status>"), "Status");
    // schemacov (the standard XML schemas name these): Resource Dependent reads as TT_Rsrc and a roll-up value with no assignment stays in
    // the original bytes with a note; neither is refused.
    accepted(&base.replace("<Type>Task Dependent</Type>", "<Type>Resource Dependent</Type>"));
    accepted(&base.replace("<ActualLaborCost>0</ActualLaborCost>", "<ActualLaborCost>12.5</ActualLaborCost>"));
    refused(&base.replace("<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintType>Start On</PrimaryConstraintType>"), "PrimaryConstraintType");
    refused(&base.replace("<Type>Finish to Start</Type>", "<Type>Sideways</Type>"), "Relationship");
    refused(&base.replace("<SuccessorProjectObjectId>369<", "<SuccessorProjectObjectId>370<"), "other projects");
    refused(&base.replace("<Name>Prepare test work</Name>", "<Name>Prepare\ttest</Name>"), "tab or line break");
    // schemacov: an element SAM does not list is kept in the original bytes and named in the notes (one no schema names blocks
    // Schedule), and every Relationship Lag Calendar value the standard behaviour writes is read; neither is refused.
    accepted(&base.replace("<Name>Prepare test work</Name>", "<Name>Prepare</Name><UserDefined>1</UserDefined>"));
    accepted(&base.replace("<RelationshipLagCalendar>Predecessor Activity Calendar", "<RelationshipLagCalendar>24 Hour Calendar"));
    refused(&base.replace("<Start>13:00:00</Start>", "<Start>13:00:30</Start>"), "Calendar");
    refused(&base.replace("<Finish>16:59:00</Finish>", "<Finish>16:59:30</Finish>"), "Calendar");
    refused(&base.replace("<Finish>16:59:00</Finish>", "<Finish>17:00:00</Finish>"), "Calendar");
    accepted(&base.replace("<StandardWorkWeek>", "<HolidayOrException><Date>x</Date></HolidayOrException><StandardWorkWeek>"));
    refused(&base.replace("<ParentEPSObjectId>3667</ParentEPSObjectId>\n", ""), "ParentEPSObjectId");
    // References must exist: an unknown calendar or WBS is refused at import, never compared as text.
    let e = import(&base.replacen("<CalendarObjectId>639<", "<CalendarObjectId>9999<", 1)).err().unwrap();
    assert!(e.contains("9999") && e.contains("not imported"), "{e}");
    let e = import(&base.replacen("<WBSObjectId>3683<", "<WBSObjectId>9998<", 1)).err().unwrap();
    assert!(e.contains("9998") && e.contains("not imported"), "{e}");
    let e = import("<APIBusinessObjects xmlns=\"urn:other\"/>").err().unwrap();
    assert!(e.contains("root"), "{e}");
}

#[test]
fn hour_and_date_text_follow_the_exact_rule_and_name_the_element() {
    let base = fixture();
    // Accepted spellings: padding, a half hour, one minute as expected.
    for (text, minutes) in [("16.000000", 960), ("41.5", 2490), ("0.016667", 1), ("0", 0)] {
        let xml = base.replacen("<PlannedDuration>16</PlannedDuration>", &format!("<PlannedDuration>{text}</PlannedDuration>"), 1)
.replacen("<RemainingDuration>16</RemainingDuration>", &format!("<RemainingDuration>{text}</RemainingDuration>"), 1);
        let p = import(&xml).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(p.document.input.activities[0].duration_hours.minutes(), minutes, "{text}");
    }
    // Refused spellings name the activity and the element, as XER names the cell.
    for text in ["0.016666", "0.0166667", "8.33333", "0.01", "1E1", "+16", "", " 16", "1,5"] {
        let xml = base.replacen("<PlannedDuration>16</PlannedDuration>", &format!("<PlannedDuration>{text}</PlannedDuration>"), 1);
        let e = import(&xml).err().unwrap_or_else(|| panic!("{text:?} accepted"));
        assert!(e.contains("PlannedDuration") && e.contains("A1000") && e.contains("[byte"), "{text:?}: {e}");
    }
    let near = import(&base.replacen("<Lag>0</Lag>", "<Lag>0.016666</Lag>", 1)).err().unwrap();
    assert!(near.contains("Lag") && near.contains("0.016667"), "{near}");
    assert!(import(&base.replacen("<Lag>0</Lag>", "<Lag>-1.5</Lag>", 1)).is_ok());
    // Dates: The standard XML spelling only.
    for bad in ["2026-11-09 08:00:00", "2026-11-09T08:00", "2026-11-09T08:00:30", "2026-11-09", "2026-13-09T08:00:00", "2026-11-9T08:00:00"] {
        let e = import(&base.replacen("<DataDate>2026-11-09T08:00:00<", &format!("<DataDate>{bad}<"), 1)).err().unwrap_or_else(|| panic!("{bad} accepted"));
        assert!(e.contains("DataDate"), "{bad}: {e}");
    }
    // Calendar hour counts too.
    let e = import(&base.replacen("<HoursPerDay>8<", "<HoursPerDay>8.0000001<", 1)).err().unwrap();
    assert!(e.contains("HoursPerDay"), "{e}");
}

#[test]
fn retained_xml_can_reparent_and_rename_an_existing_wbs_without_touching_other_xml() {
    let new_node = "    <WBS><Code>CHILD</Code><Name>Before</Name><ObjectId>3684</ObjectId><ParentObjectId>3683</ParentObjectId><ProjectObjectId>369</ProjectObjectId></WBS>\n";
    let xml = fixture().replacen("    </WBS>\n", &format!("    </WBS>\n{new_node}"), 1);
    let mut doc = xml_import::preview(xml.as_bytes().to_vec(), ctx()).unwrap().document;
    let root = doc.input.wbs.iter().find(|row| row.parent.is_none()).unwrap().id.clone();
    let child = doc.wbs_names.iter().find(|(_, name)| *name == "Before").unwrap().0.clone();
    doc.input.wbs.iter_mut().find(|row| row.id == child).unwrap().parent = Some(root);
    doc.wbs_names.insert(child, "After & detail".into());
    let output = xml_export::export(&doc, false).unwrap();
    let expected = xml.replacen(new_node, &new_node.replace("<Name>Before</Name>", "<Name>After &amp; detail</Name>")
.replace("<ParentObjectId>3683</ParentObjectId>", "<ParentObjectId>3682</ParentObjectId>"), 1);
    assert_eq!(output.bytes, expected.as_bytes());
    assert_eq!(output.report.edits.len(), 2);
}

#[test]
fn unchanged_export_is_the_retained_bytes() {
    let xml = fixture();
    let p = import(&xml).unwrap();
    let out = xml_export::export(&p.document, false).unwrap();
    assert!(out.report.unchanged && out.report.edits.is_empty());
    assert_eq!(out.bytes, xml.as_bytes());
    // A stored calculation does not change an unchanged export.
    assert_eq!(xml_export::export(&p.document, true).unwrap().bytes, xml.as_bytes());
}

#[test]
fn an_edited_export_differs_only_in_the_edited_elements() {
    let xml = fixture();
    let base = import(&xml).unwrap().document;
    // Name with an ampersand and a bracket (plain text element).
    let mut d = base.clone();
    d.activity_names.insert("A1000".into(), "Fit <A&B> out".into());
    let out = xml_export::export(&d, false).unwrap();
    assert_eq!(changed_lines(xml.as_bytes(), &out.bytes), vec![("<Name>Prepare test work</Name>".into(), "<Name>Fit &lt;A&amp;B&gt; out</Name>".into())]);
    assert_eq!(out.report.edits.len(), 1);
    // Duration of an unstarted task: planned, remaining and at-completion move together; dates stay.
    let mut d = base.clone();
    d.input.activities[0].duration_hours = Hours::from_minutes(2490);
    let out = xml_export::export(&d, false).unwrap();
    let diff = changed_lines(xml.as_bytes(), &out.bytes);
    assert_eq!(diff.len(), 3, "{diff:?}");
    assert!(diff.iter().all(|(_, after)| after.contains(">41.5<")), "{diff:?}");
    // Lag, written in the standard canonical text.
    let mut d = base.clone();
    d.input.relationships[0].lag_hours = SignedHours::from_minutes(-90);
    let out = xml_export::export(&d, false).unwrap();
    assert_eq!(changed_lines(xml.as_bytes(), &out.bytes), vec![("<Lag>0</Lag>".into(), "<Lag>-1.5</Lag>".into())]);
    // The edited file imports to the edited project.
    let again = xml_import::preview(out.bytes.clone(), ctx()).unwrap();
    assert_eq!(again.document.input.relationships[0].lag_hours.minutes(), -90);
    // A CDATA name stays CDATA; the bytes outside the element are equal.
    let cdata = xml.replacen("<Name>Prepare test work</Name>", "<Name><![CDATA[Prepare test work]]></Name>", 1);
    let b = import(&cdata).unwrap().document;
    let mut d = b.clone();
    d.activity_names.insert("A1000".into(), "a]]>b".into());
    let out = xml_export::export(&d, false).unwrap();
    assert!(String::from_utf8(out.bytes.clone()).unwrap().contains("<Name><![CDATA[a]]]]><![CDATA[>b]]></Name>"));
    assert_eq!(xml_import::preview(out.bytes, ctx()).unwrap().document.activity_names["A1000"], "a]]>b");
}

#[test]
fn an_export_that_cannot_carry_the_change_is_refused_and_writes_nothing() {
    let xml = fixture();
    let base = import(&xml).unwrap().document;
    let refuse = |d: &sam_domain::workspace::ProjectDocument, calc: bool, text: &str| {
        let e = xml_export::export(d, calc).err().unwrap_or_else(|| panic!("accepted, expected {text}"));
        assert!(e.contains(text) && e.contains("Nothing was written"), "{e}");
    };
    let mut d = base.clone();
    d.activity_names.insert("A1000".into(), "x".into());
    refuse(&d, true, "calculated schedule");
    let mut d = base.clone();
    d.activity_names.insert("A1000".into(), "tab\there".into());
    refuse(&d, false, "cannot be written");
    let mut d = base.clone();
    d.input.activities.pop();
    refuse(&d, false, "Added, deleted");
    let mut d = base.clone();
    d.input.relationships.clear();
    refuse(&d, false, "relationships");
    let mut d = base.clone();
    d.input.project.data_date = "2026-11-10 08:00".into();
    refuse(&d, false, "cannot carry");
    // tfR2: since schemacov3 the XER exports write the XER form of an XML-origin project (the standard behaviour exports any project as XER) and the
    // complete one says what the XER cannot carry; they no longer refuse it.
    assert!(sam_exchange::source_names::export(&base).unwrap().bytes.starts_with(b"ERMHDR"));
    let complete = sam_exchange::source_schedule::export(&base, None).unwrap();
    assert!(complete.report.warnings.iter().any(|w| w.contains("came from XML")), "{:?}", complete.report.warnings);
    // A source that is not XML-origin is not exported as XML.
    let mut d = base.clone();
    d.source_xer = None;
    assert!(xml_export::export(&d, false).is_err());
}

#[test]
fn xml_milestone_links_round_trip_all_four_types_and_signed_lag() {
    let old_activity = activity("A1000", 35847, "Prepare test work", "16", "2026-11-10T17:00:00");
    let xml = fixture();
    assert!(xml.contains(&old_activity));
    for milestone in ["Start Milestone", "Finish Milestone"] {
        let milestone_xml = old_activity.replace(">16<", ">0<").replace("Task Dependent", milestone);
        let xml = xml.replace(&old_activity, &milestone_xml);
        let original = import(&xml).unwrap().document;
        for kind in ["FS", "SS", "FF", "SF"] {
            let mut doc = original.clone();
            doc.input.relationships[0].relationship_type = kind.into();
            doc.input.relationships[0].lag_hours = SignedHours::from_minutes(-90);
            let written = xml_export::export(&doc, false).unwrap();
            assert!(written.report.edits.iter().all(|edit| edit.element.ends_with("/Lag") || edit.element.ends_with("/Type")));
            let reopened = xml_import::preview(written.bytes, ctx()).unwrap().document;
            let link = &reopened.input.relationships[0];
            assert_eq!((link.relationship_type.as_str(), link.lag_hours.minutes()), (kind, -90));
        }
    }
}

#[test]
fn a_large_xml_is_kept_whole_up_to_the_xer_source_limit() {
    // The XML is kept as an XER-shaped source, so its limit is the XER source limit (256 MiB), not a 2 MiB slot.
    assert_eq!(xml_import::MAX_XML_SOURCE_BYTES, sam_exchange::project_import::MAX_SOURCE_BYTES);
    let base = fixture();
    // 6 MiB of padding (well past the old 1.5 MB limit) is read, kept byte for byte, and written back unchanged.
    let big = base.replacen("  <Project>\n", &format!("  <!--{}-->\n  <Project>\n", "x".repeat(6 * 1024 * 1024)), 1);
    let ok = import(&big).unwrap();
    let source = ok.document.source_xer.as_ref().unwrap();
    assert!(source.bytes.len() > big.len() && source.bytes.len() <= xml_import::MAX_XML_SOURCE_BYTES, "{}", source.bytes.len());
    let out = xml_export::export(&ok.document, false).unwrap();
    assert!(out.report.unchanged);
    assert_eq!(out.bytes, big.as_bytes());
    // An edit to a large file still patches only the edited element and the result imports again.
    let mut edited = ok.document.clone();
    edited.activity_names.insert("A1000".into(), "A much longer activity name than before".into());
    let out = xml_export::export(&edited, false).unwrap();
    assert!(out.bytes.len() > big.len());
    assert!(import(&String::from_utf8(out.bytes).unwrap()).is_ok());
}

#[test]
fn a_file_that_is_not_xml_is_said_so_in_plain_words() {
    let mut mpp = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    mpp.extend_from_slice(&[0; 64]);
    let e = xml_import::preview(mpp, ctx()).err().unwrap();
    assert!(e.contains(".mpp") && e.contains("File > Import") && !e.contains("[byte 0]"), "{e}");
    let e = xml_import::preview(b"just some words".to_vec(), ctx()).err().unwrap();
    assert!(e.contains("not XML") && !e.contains("[byte 0]"), "{e}");
}

/// Replaces `from` with `to` inside the nth `<Activity>` block only.
fn in_activity(xml: &str, n: usize, from: &str, to: &str) -> String {
    let starts: Vec<usize> = xml.match_indices("<Activity>").map(|(i, _)| i).collect();
    let s = starts[n];
    let e = xml[s..].find("</Activity>").unwrap() + s;
    let block = &xml[s..e];
    assert!(block.contains(from), "{from} is not in activity {n}");
    format!("{}{}{}", &xml[..s], block.replacen(from, to, 1), &xml[e..])
}
fn started_fixture() -> String {
    // A1000 Completed; A1010 In Progress with 8 hours left.
    let x = fixture();
    let x = in_activity(&x, 0, "<ActualDuration>0</ActualDuration>", "<ActualDuration>16</ActualDuration>\n      <ActualFinishDate>2026-11-10T17:00:00</ActualFinishDate>\n      <ActualStartDate>2026-11-09T08:00:00</ActualStartDate>");
    let x = in_activity(&x, 0, "<PercentComplete>0</PercentComplete>", "<PercentComplete>100</PercentComplete>\n      <DurationPercentComplete>100</DurationPercentComplete>");
    let x = in_activity(&x, 0, "<RemainingDuration>16</RemainingDuration>", "<RemainingDuration>0</RemainingDuration>");
    let x = in_activity(&x, 0, "<Status>Not Started</Status>", "<Status>Completed</Status>");
    let x = in_activity(&x, 1, "<ActualDuration>0</ActualDuration>", "<ActualDuration>16</ActualDuration>\n      <ActualStartDate>2026-11-11T08:00:00</ActualStartDate>");
    let x = in_activity(&x, 1, "<PercentComplete>0</PercentComplete>", "<PercentComplete>33.333333</PercentComplete>");
    let x = in_activity(&x, 1, "<RemainingDuration>24</RemainingDuration>", "<RemainingDuration>8</RemainingDuration>");
    in_activity(&x, 1, "<Status>Not Started</Status>", "<Status>In Progress</Status>")
}

#[test]
fn started_and_completed_activities_import_with_their_actual_dates() {
    let p = import(&started_fixture()).unwrap_or_else(|e| panic!("{e}"));
    let a = &p.document.input.activities;
    assert_eq!((a[0].status.as_str(), a[1].status.as_str()), ("completed", "in_progress"));
    assert_eq!(a[0].actual_start.as_deref(), Some("2026-11-09 08:00"));
    assert_eq!(a[0].actual_finish.as_deref(), Some("2026-11-10 17:00"));
    assert_eq!(a[0].remaining_duration_hours.map(|h| h.minutes()), Some(0));
    assert_eq!(a[1].actual_start.as_deref(), Some("2026-11-11 08:00"));
    assert!(a[1].actual_finish.is_none());
    assert_eq!(a[1].remaining_duration_hours.map(|h| h.minutes()), Some(480));
    assert_eq!(a[1].duration_hours.minutes(), 1440);
    assert!(p.report.interpreted_elements.contains(&"Project/Activity/ActualStartDate".to_owned()));
    // The retained bytes come back unchanged, and the preview agrees with the import.
    let out = xml_export::export(&p.document, false).unwrap();
    assert_eq!(out.bytes, started_fixture().as_bytes());
}

#[test]
fn progress_that_does_not_fit_the_status_is_refused() {
    let base = fixture();
    // Not Started with an actual date, or with progress.
    refused(&in_activity(&base, 0, "<ActualDuration>0</ActualDuration>", "<ActualDuration>0</ActualDuration><ActualStartDate>2026-11-09T08:00:00</ActualStartDate>"), "Not Started");
    // schemacov: The standard behaviour computes these, so a value on a Not Started activity stays in the original bytes with a note and is not refused.
    accepted(&in_activity(&base, 0, "<PercentComplete>0</PercentComplete>", "<PercentComplete>10</PercentComplete>"));
    accepted(&in_activity(&base, 0, "<ActualDuration>0</ActualDuration>", "<ActualDuration>8</ActualDuration>"));
    let started = started_fixture();
    // In Progress needs a start and no finish; Completed needs both, in order, and nothing remaining.
    refused(&in_activity(&started, 1, "<ActualStartDate>2026-11-11T08:00:00</ActualStartDate>", ""), "ActualStartDate");
    refused(&in_activity(&started, 1, "<ActualDuration>16</ActualDuration>", "<ActualDuration>16</ActualDuration><ActualFinishDate>2026-11-12T08:00:00</ActualFinishDate>"), "ActualFinishDate");
    refused(&in_activity(&started, 0, "<ActualFinishDate>2026-11-10T17:00:00</ActualFinishDate>", "<ActualFinishDate>2026-11-08T17:00:00</ActualFinishDate>"), "not earlier");
    refused(&in_activity(&started, 0, "<RemainingDuration>0</RemainingDuration>", "<RemainingDuration>4</RemainingDuration>"), "RemainingDuration");
    refused(&in_activity(&started, 1, "<PercentComplete>33.333333</PercentComplete>", "<PercentComplete>-5</PercentComplete>"), "PercentComplete");
    refused(&in_activity(&started, 1, "<PercentComplete>33.333333</PercentComplete>", "<PercentComplete>1e2</PercentComplete>"), "PercentComplete");
    // Physical percent complete imports since B34 PCT-COMPLETE-TYPES; suspend and resume dates import since schemacov (the XER's
    // suspend_date / resume_date cells as expected).
    accepted(&in_activity(&started, 1, "<ActualDuration>16</ActualDuration>", "<ActualDuration>16</ActualDuration><SuspendDate>2026-11-12T08:00:00</SuspendDate>"));
    accepted(&in_activity(&started, 1, "<ActualDuration>16</ActualDuration>", "<ActualDuration>16</ActualDuration><ResumeDate>2026-11-13T08:00:00</ResumeDate>"));
}

#[test]
fn constraints_import_with_their_dates_and_refuse_incomplete_ones() {
    let base = fixture();
    let x = in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-10T08:00:00</PrimaryConstraintDate>\n      <PrimaryConstraintType>Start On or After</PrimaryConstraintType>\n      <SecondaryConstraintDate>2026-11-20T17:00:00</SecondaryConstraintDate>\n      <SecondaryConstraintType>Finish On or Before</SecondaryConstraintType>");
    let x = in_activity(&x, 1, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintType>As Late As Possible</PrimaryConstraintType>");
    let p = import(&x).unwrap_or_else(|e| panic!("{e}"));
    let a = &p.document.input.activities;
    assert_eq!(a[0].constraints.len(), 2);
    assert_eq!((a[0].constraints[0]["kind"].as_str(), a[0].constraints[0]["date"].as_str()), (Some("sam_start_on_or_after_v1"), Some("2026-11-10 08:00")));
    assert_eq!((a[0].constraints[1]["kind"].as_str(), a[0].constraints[1]["date"].as_str()), (Some("sam_finish_on_or_before_v1"), Some("2026-11-20 17:00")));
    assert_eq!(a[1].constraints.len(), 1);
    assert_eq!(a[1].constraints[0]["kind"].as_str(), Some("sam_as_late_as_possible_v1"));
    // Every other kind maps to its SAM kind.
    for (label, kind) in [("Start On", "sam_start_on_v1"), ("Start On or Before", "sam_start_on_or_before_v1"), ("Finish On", "sam_finish_on_v1"), ("Finish On or After", "sam_finish_on_or_after_v1"), ("Mandatory Start", "sam_mandatory_start_v1"), ("Mandatory Finish", "sam_mandatory_finish_v1")] {
        let one = in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", &format!("<PrimaryConstraintDate>2026-11-10T08:00:00</PrimaryConstraintDate><PrimaryConstraintType>{label}</PrimaryConstraintType>"));
        let p = import(&one).unwrap_or_else(|e| panic!("{label}: {e}"));
        assert_eq!(p.document.input.activities[0].constraints[0]["kind"].as_str(), Some(kind), "{label}");
    }
    // A type needs its date (except As Late As Possible); a date needs a type; an unknown label is refused.
    refused(&in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintType>Start On</PrimaryConstraintType>"), "PrimaryConstraintDate");
    refused(&in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-10T08:00:00</PrimaryConstraintDate>"), "names no constraint");
    refused(&in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-10T08:00:00</PrimaryConstraintDate><PrimaryConstraintType>Sometime</PrimaryConstraintType>"), "PrimaryConstraintType");
    refused(&in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-10 08:00</PrimaryConstraintDate><PrimaryConstraintType>Start On</PrimaryConstraintType>"), "PrimaryConstraintDate");
    // The constraint is read the way an XER constraint is: the same typed project.
    let one = in_activity(&base, 0, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-10T08:00:00</PrimaryConstraintDate><PrimaryConstraintType>Mandatory Finish</PrimaryConstraintType>");
    let out = xml_export::export(&import(&one).unwrap().document, false).unwrap();
    assert_eq!(out.bytes, one.as_bytes());
}

#[test]
fn activity_types_duration_types_and_relationship_types_import() {
    let base = fixture();
    let zero_hours = |x: &str, n: usize| {
        let x = in_activity(x, n, "<AtCompletionDuration>16</AtCompletionDuration>", "<AtCompletionDuration>0</AtCompletionDuration>");
        let x = in_activity(&x, n, "<PlannedDuration>16</PlannedDuration>", "<PlannedDuration>0</PlannedDuration>");
        in_activity(&x, n, "<RemainingDuration>16</RemainingDuration>", "<RemainingDuration>0</RemainingDuration>")
    };
    let x = zero_hours(&base, 0);
    let x = in_activity(&x, 0, "<Type>Task Dependent</Type>", "<Type>Start Milestone</Type>");
    let x = in_activity(&x, 1, "<Type>Task Dependent</Type>", "<Type>Level of Effort</Type>");
    let p = import(&x).unwrap_or_else(|e| panic!("{e}"));
    let a = &p.document.input.activities;
    assert_eq!((a[0].activity_type.as_str(), a[1].activity_type.as_str()), ("start_milestone", "level_of_effort"));
    for (label, kind) in [("Finish Milestone", "finish_milestone"), ("WBS Summary", "wbs_summary"), ("Level Of Effort", "level_of_effort")] {
        let one = in_activity(&base, 1, "<Type>Task Dependent</Type>", &format!("<Type>{label}</Type>"));
        assert_eq!(import(&one).unwrap_or_else(|e| panic!("{label}: {e}")).document.input.activities[1].activity_type, kind, "{label}");
    }
    for (label, kind) in [("Fixed Duration and Units/Time", "fixed_duration"), ("Fixed Units", "fixed_units"), ("Fixed Units/Time", "fixed_units_per_time")] {
        let one = in_activity(&base, 0, "<DurationType>Fixed Duration and Units</DurationType>", &format!("<DurationType>{label}</DurationType>"));
        assert_eq!(import(&one).unwrap_or_else(|e| panic!("{label}: {e}")).document.input.activities[0].duration_type, kind, "{label}");
    }
    // schemacov: Resource Dependent is read (TT_Rsrc) as expected.
    accepted(&in_activity(&base, 0, "<Type>Task Dependent</Type>", "<Type>Resource Dependent</Type>"));
    // All four relationship types, with a negative lag on a Start to Finish.
    for (label, kind) in [("Finish to Finish", "FF"), ("Start to Start", "SS"), ("Start to Finish", "SF")] {
        let one = base.replace("<Type>Finish to Start</Type>", &format!("<Type>{label}</Type>")).replacen("<Lag>0</Lag>", "<Lag>-8</Lag>", 1);
        let p = import(&one).unwrap_or_else(|e| panic!("{label}: {e}"));
        let r = &p.document.input.relationships[0];
        assert_eq!((r.relationship_type.as_str(), r.lag_hours.minutes()), (kind, -480), "{label}");
    }
}

#[test]
fn a_widened_import_exports_unchanged_and_edits_only_what_it_owns() {
    // Constraint, in-progress and Start to Start activity together.
    let x = in_activity(&started_fixture(), 1, "<PrimaryConstraintType xsi:nil=\"true\" />", "<PrimaryConstraintDate>2026-11-30T17:00:00</PrimaryConstraintDate><PrimaryConstraintType>Finish On or Before</PrimaryConstraintType>");
    let x = x.replace("<Type>Finish to Start</Type>", "<Type>Start to Start</Type>");
    let base = import(&x).unwrap_or_else(|e| panic!("{e}")).document;
    assert_eq!(xml_export::export(&base, false).unwrap().bytes, x.as_bytes());
    // A name edit changes one line; a lag edit changes only the Lag and keeps the type.
    let mut d = base.clone();
    d.activity_names.insert("A1010".into(), "Complete the test work".into());
    d.input.relationships[0].lag_hours = SignedHours::from_minutes(480);
    let out = xml_export::export(&d, false).unwrap();
    let diff = changed_lines(x.as_bytes(), &out.bytes);
    assert_eq!(diff.len(), 2, "{diff:?}");
    assert!(diff.iter().any(|(_, b)| b == "<Name>Complete the test work</Name>") && diff.iter().any(|(_, b)| b == "<Lag>8</Lag>"), "{diff:?}");
    assert!(String::from_utf8(out.bytes.clone()).unwrap().contains("<Type>Start to Start</Type>"));
    let again = xml_import::preview(out.bytes, ctx()).unwrap();
    assert_eq!(again.document.input.relationships[0].relationship_type, "SS");
    // The duration of a started activity is not written (its remaining work is not the planned work).
    let mut d = base.clone();
    d.input.activities[1].duration_hours = Hours::from_minutes(1500);
    let e = xml_export::export(&d, false).err().unwrap();
    assert!(e.contains("unstarted") && e.contains("Nothing was written"), "{e}");
    // Changing a constraint, a status or an actual date is a change the export cannot carry.
    let mut d = base.clone();
    d.input.activities[1].constraints.clear();
    assert!(xml_export::export(&d, false).err().unwrap().contains("Nothing was written"));
    let mut d = base.clone();
    d.input.activities[0].status = "in_progress".into();
    assert!(xml_export::export(&d, false).err().unwrap().contains("Nothing was written"));
    let mut d = base.clone();
    d.input.activities[1].actual_start = Some("2026-11-12 08:00".into());
    assert!(xml_export::export(&d, false).err().unwrap().contains("Nothing was written"));
}

// ---- EXCHANGE-004 part 2 (X-E2): resources, rates and assignments. Synthetic, in the shape of the standard 22.12 XML mapping. ----
const RESOURCES: &str = "  <UnitOfMeasure>
    <Abbreviation>m3</Abbreviation>
    <Name>Cubic metre</Name>
    <ObjectId>7</ObjectId>
  </UnitOfMeasure>
  <Resource>
    <AutoComputeActuals>1</AutoComputeActuals>
    <CalculateCostFromUnits>1</CalculateCostFromUnits>
    <CurrencyObjectId>1</CurrencyObjectId>
    <DefaultUnitsPerTime>1</DefaultUnitsPerTime>
    <Id>ENG</Id>
    <IsActive>1</IsActive>
    <Name>Engineer</Name>
    <ObjectId>501</ObjectId>
    <ResourceType>Labor</ResourceType>
  </Resource>
  <Resource>
    <CurrencyObjectId>1</CurrencyObjectId>
    <Id>SAND</Id>
    <IsActive>1</IsActive>
    <Name>Sand</Name>
    <ObjectId>502</ObjectId>
    <ResourceType>Material</ResourceType>
    <UnitOfMeasureObjectId>7</UnitOfMeasureObjectId>
  </Resource>
  <ResourceRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>601</ObjectId>
    <PricePerUnit>50</PricePerUnit>
    <ResourceObjectId>501</ResourceObjectId>
  </ResourceRate>
  <ResourceRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <ObjectId>602</ObjectId>
    <PricePerUnit>12.5</PricePerUnit>
    <ResourceObjectId>502</ResourceObjectId>
  </ResourceRate>
";
const ASSIGNMENTS: &str = "    <ResourceAssignment>
      <ActivityObjectId>35847</ActivityObjectId>
      <ObjectId>701</ObjectId>
      <PlannedCost>800.0000</PlannedCost>
      <PlannedUnits>16</PlannedUnits>
      <PlannedUnitsPerTime>1</PlannedUnitsPerTime>
      <ProjectObjectId>369</ProjectObjectId>
      <RateType>Price / Unit</RateType>
      <RemainingCost>800.0000</RemainingCost>
      <RemainingUnits>16</RemainingUnits>
      <RemainingUnitsPerTime>1</RemainingUnitsPerTime>
      <ResourceObjectId>501</ResourceObjectId>
    </ResourceAssignment>
    <ResourceAssignment>
      <ActivityObjectId>35848</ActivityObjectId>
      <ObjectId>702</ObjectId>
      <PlannedCost>25.0000</PlannedCost>
      <PlannedUnits>2</PlannedUnits>
      <ProjectObjectId>369</ProjectObjectId>
      <RateType>Price / Unit</RateType>
      <RemainingCost>25.0000</RemainingCost>
      <RemainingUnits>2</RemainingUnits>
      <ResourceObjectId>502</ResourceObjectId>
    </ResourceAssignment>
";
fn with_resources() -> String {
    fixture().replacen("  <Project>\n", &format!("{RESOURCES}  <Project>\n"), 1).replacen("    <ScheduleOptions>\n", &format!("{ASSIGNMENTS}    <ScheduleOptions>\n"), 1)
}
fn replace(xml: &str, from: &str, to: &str) -> String {
    assert!(xml.contains(from), "{from} is not in the fixture");
    xml.replacen(from, to, 1)
}
const ROLLUP: &str = "<ActualLaborCost>0</ActualLaborCost>";

#[test]
fn resources_rates_and_assignments_import_into_the_retained_slot() {
    let x = with_resources();
    let p = import(&x).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((p.report.resources, p.report.resource_rates, p.report.assignments), (2, 2, 2));
    assert_eq!((p.report.activities, p.report.relationships), (2, 1));
    let slot = String::from_utf8_lossy(&p.document.source_xer.as_ref().unwrap().bytes).into_owned();
    for table in ["CURRTYPE", "UMEASURE", "RSRC", "RSRCRATE", "TASKRSRC"] {
        assert!(slot.contains(&format!("%T\t{table}\r\n")), "{table} is not in the retained slot");
    }
    assert!(slot.contains("RT_Mat") && slot.contains("RT_Labor") && slot.contains("COST_PER_QTY"));
    assert!(p.report.interpreted_elements.contains(&"ResourceAssignment/PlannedUnits".to_owned()));
    // The activities are the same as without resources, and a file without resources adds no resource table.
    let plain = import(&fixture()).unwrap();
    assert_eq!(p.document.input.activities.len(), plain.document.input.activities.len());
    assert_eq!(p.document.input.activities[0].duration_hours, plain.document.input.activities[0].duration_hours);
    let bare = String::from_utf8_lossy(&plain.document.source_xer.as_ref().unwrap().bytes).into_owned();
    assert!(!bare.contains("%T\tRSRC\r\n"));
}

#[test]
fn activity_rollups_are_admitted_only_with_their_assignments() {
    let rollup = format!("{ROLLUP}\n      <PlannedLaborUnits>16</PlannedLaborUnits>");
    let ok = in_activity(&with_resources(), 0, ROLLUP, &format!("{rollup}\n      <PrimaryResourceObjectId>501</PrimaryResourceObjectId>"));
    import(&ok).unwrap_or_else(|e| panic!("{e}"));
    // The same roll-up on an activity that holds no assignment: The standard behaviour imports such a file (schemacov), so the value stays in the
    // original bytes with a note and is not refused.
    accepted(&in_activity(&fixture(), 0, ROLLUP, &rollup));
    // A primary resource the activity does not hold.
    refused(&in_activity(&with_resources(), 1, ROLLUP, &format!("{ROLLUP}\n      <PrimaryResourceObjectId>501</PrimaryResourceObjectId>")), "PrimaryResourceObjectId");
}

#[test]
fn what_the_resource_profile_does_not_carry_is_refused_naming_it() {
    let base = with_resources();
    // xchgacct: a resource parent, overtime, prices 2 to 5, an assignment curve the file lacks (a note now) and Rate Types 2
    // to 5 are read as the standard behaviour writes them (crates/exchange/tests/xchgacct_xml_contract.rs), no longer refused here.
    let cases: Vec<(String, &str)> = vec![
        (replace(&base, "<Id>ENG</Id>", "<Id>ENG</Id>\n    <PrimaryRoleObjectId>3</PrimaryRoleObjectId>"), "PrimaryRoleObjectId"),
        (replace(&base, "<ResourceType>Labor</ResourceType>", "<ResourceType>Crew</ResourceType>"), "ResourceType"),
        (replace(&base, "<CurrencyObjectId>1</CurrencyObjectId>\n    <DefaultUnitsPerTime>", "<CurrencyObjectId>9</CurrencyObjectId>\n    <DefaultUnitsPerTime>"), "names no Currency"),
        (replace(&base, "<ResourceType>Labor</ResourceType>", "<ResourceType>Labor</ResourceType>\n    <UnitOfMeasureObjectId>7</UnitOfMeasureObjectId>"), "unit of measure"),
        (replace(&base, "<UnitOfMeasureObjectId>7</UnitOfMeasureObjectId>", "<UnitOfMeasureObjectId>8</UnitOfMeasureObjectId>"), "names no UnitOfMeasure"),
        (replace(&base, "<ResourceObjectId>502</ResourceObjectId>\n  </ResourceRate>", "<ResourceObjectId>599</ResourceObjectId>\n  </ResourceRate>"), "names no Resource"),
        (replace(&base, "<ActivityObjectId>35848</ActivityObjectId>", "<ActivityObjectId>99999</ActivityObjectId>"), "is not an activity"),
        (replace(&base, "<ResourceObjectId>502</ResourceObjectId>\n    </ResourceAssignment>", "<ResourceObjectId>502</ResourceObjectId>\n      <RoleObjectId>5</RoleObjectId>\n    </ResourceAssignment>"), "RoleObjectId"),
        (replace(&base, "<PlannedUnits>16</PlannedUnits>", "<PlannedUnits>16</PlannedUnits>\n      <ActualRegularUnits>4</ActualRegularUnits>\n      <ActualUnits>5</ActualUnits>"), "ActualUnits"),
        (replace(&base, "<PlannedUnits>16</PlannedUnits>", "<PlannedUnits>16</PlannedUnits>\n      <ActualStartDate>2026-11-09 08:00</ActualStartDate>"), "ActualStartDate"),
        (replace(&base, "<PlannedUnits>16</PlannedUnits>", "<PlannedUnits>-16</PlannedUnits>"), "PlannedUnits"),
    ];
    for (xml, name) in &cases {
        refused(xml, name);
    }
    // tfR2 / schemacov: files carry shifts and elements outside SAM's lists; the shift is noted and the rest stays in the
    // original bytes (an unknown populated element blocks Schedule), none is refused.
    let shifted = import(&replace(&base, "<Id>ENG</Id>", "<Id>ENG</Id>\n    <ShiftObjectId>3</ShiftObjectId>")).unwrap_or_else(|e| panic!("{e}"));
    assert!(shifted.report.notes.iter().any(|n| n.contains("Shift 3 is not imported")), "{:?}", shifted.report.notes);
    accepted(&replace(&base, "<Id>ENG</Id>", "<Id>ENG</Id>\n    <Surprise>1</Surprise>"));
    accepted(&replace(&base, "<PricePerUnit>50</PricePerUnit>", "<PricePerUnit>50</PricePerUnit>\n    <ShiftPeriodObjectId>4</ShiftPeriodObjectId>"));
    // A Material resource with no unit of measure is read as one with none (SAM's own export writes a nil unit for it).
    accepted(&replace(&base, "<UnitOfMeasureObjectId>7</UnitOfMeasureObjectId>", ""));
    // A resource with no rate has no price and the standard behaviour reads its assignment unpriced (SAM's own XML export of one must import):
    // move the Material resource's only rate to the Labor resource.
    let no_rate = replace(&base, "<ResourceObjectId>502</ResourceObjectId>\n  </ResourceRate>", "<ResourceObjectId>501</ResourceObjectId>\n  </ResourceRate>");
    import(&no_rate).unwrap_or_else(|e| panic!("an assigned resource with no ResourceRate is read unpriced: {e}"));
    // The same resource assigned twice to one activity is read (files from other programs carry it; each assignment keeps its own ObjectId).
    let twice = replace(&base, "<ActivityObjectId>35848</ActivityObjectId>", "<ActivityObjectId>35847</ActivityObjectId>");
    let twice = replace(&twice, "<ResourceObjectId>502</ResourceObjectId>\n    </ResourceAssignment>", "<ResourceObjectId>501</ResourceObjectId>\n    </ResourceAssignment>");
    accepted(&twice);
}

/// where the reviewed resource copy types them. Not run yet.
#[test]
fn assignment_actuals_reach_the_retained_slot() {
    let x = replace(&with_resources(), "<PlannedUnits>16</PlannedUnits>", "<PlannedUnits>16</PlannedUnits>
      <ActualRegularUnits>4</ActualRegularUnits>
      <ActualOvertimeUnits>1</ActualOvertimeUnits>
      <ActualRegularCost>200.0000</ActualRegularCost>
      <ActualUnits>5</ActualUnits>
      <ActualStartDate>2026-11-09T08:00:00</ActualStartDate>
      <ActualFinishDate xsi:nil=\"true\" />");
    let p = import(&x).unwrap_or_else(|e| panic!("{e}"));
    let slot = String::from_utf8_lossy(&p.document.source_xer.as_ref().unwrap().bytes).into_owned();
    let mut lines = slot.lines().skip_while(|l| *l != "%T\tTASKRSRC");
    lines.next();
    let fields: Vec<&str> = lines.next().unwrap().split('\t').skip(1).collect();
    let row: Vec<&str> = lines.find(|l| l.starts_with("%R\t701\t")).unwrap().split('\t').skip(1).collect();
    let cell = |name: &str| row[fields.iter().position(|f| *f == name).unwrap()];
    assert_eq!((cell("act_reg_qty"), cell("act_ot_qty"), cell("act_reg_cost")), ("4", "1", "200.0000"));
    assert_eq!((cell("act_start_date"), cell("act_end_date")), ("2026-11-09 08:00", ""));
}

#[test]
fn a_project_with_resources_exports_unchanged_and_refuses_a_duration_the_assignments_depend_on() {
    let x = with_resources();
    let base = import(&x).unwrap().document;
    assert_eq!(xml_export::export(&base, false).unwrap().bytes, x.as_bytes());
    // A name edit still changes one line, and the edited file imports again.
    let mut d = base.clone();
    d.activity_names.insert("A1000".into(), "Prepare the test work".into());
    let out = xml_export::export(&d, false).unwrap();
    assert_eq!(changed_lines(x.as_bytes(), &out.bytes).len(), 1);
    assert!(xml_import::preview(out.bytes, ctx()).is_ok());
    // A duration edit on an assigned activity is refused: The standard behaviour would recalculate its units and costs.
    let mut d = base.clone();
    d.input.activities[0].duration_hours = Hours::from_minutes(1200);
    d.input.activities[0].remaining_duration_hours = Some(Hours::from_minutes(1200));
    let e = xml_export::export(&d, false).err().unwrap();
    assert!(e.contains("resource assignments") && e.contains("Nothing was written"), "{e}");
    // The same edit on the same file without assignments is still written (the unassigned control).
    let plain = import(&fixture()).unwrap().document;
    let mut d = plain.clone();
    d.input.activities[0].duration_hours = Hours::from_minutes(1200);
    d.input.activities[0].remaining_duration_hours = Some(Hours::from_minutes(1200));
    xml_export::export(&d, false).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn xml_obs_reads_only_the_selected_project_and_its_wbs_and_keeps_source_on_export() {
    let xml = fixture()
.replace("  <Project>", r#"  <OBS><ObjectId>91</ObjectId><Name>Team</Name></OBS>
  <OBS><ObjectId>92</ObjectId><Name>Lead</Name><ParentObjectId>91</ParentObjectId></OBS>
  <Project>"#)
.replace("<ObjectId>369</ObjectId>", "<ObjectId>369</ObjectId><OBSObjectId>91</OBSObjectId>")
.replace("<ObjectId>3683</ObjectId>", "<ObjectId>3683</ObjectId><OBSObjectId>92</OBSObjectId>");
    let (rows, links) = sam_exchange::xml_obs::project_managers(xml.clone().into_bytes(), "SYN-001").unwrap();
    assert_eq!(rows.unwrap()[1].parent.as_deref(), Some("91"));
    assert_eq!(links, vec![(None, "91".to_owned()), (Some("3683".to_owned()), "92".to_owned())]);
    assert!(sam_exchange::xml_obs::project_managers(xml.clone().into_bytes(), "OTHER").is_err());

    let mut document = import(&xml).unwrap().document;
    let map = std::collections::BTreeMap::from([
        ("project".into(), "team".into()), ("wbs:WORK".into(), "lead".into()),
    ]);
    let record = document.project_record.get_or_insert_with(Default::default);
    record.responsible_managers = map.clone();
    record.imported_responsible_managers = map;
    assert_eq!(xml_export::export(&document, false).unwrap().bytes, xml.as_bytes());
    document.project_record.as_mut().unwrap().responsible_managers.remove("project");
    assert!(xml_export::export(&document, false).is_err());
}

/// UI-02 part 3: WBSCategory elements (the standard WBS category dictionary) and a WBS element's WBSCategoryObjectId.
#[test]
fn wbs_categories_import_through_wbscategory_and_an_unknown_reference_is_refused() {
    let categories = "  <WBSCategory>\n    <Name>Procurement</Name>\n    <ObjectId>7</ObjectId>\n    <SequenceNumber>3</SequenceNumber>\n  </WBSCategory>\n";
    let listed_only = replace(&fixture(), "  <Project>\n", &format!("{categories}  <Project>\n"));
    let xml = replace(
        &listed_only,
        "      <SequenceNumber>1</SequenceNumber>\n    </WBS>",
        "      <SequenceNumber>1</SequenceNumber>\n      <WBSCategoryObjectId>7</WBSCategoryObjectId>\n    </WBS>",
);
    let p = import(&xml).unwrap();
    let work = p.document.wbs_names.iter().find(|(_, n)| *n == "Synthetic work").unwrap().0.clone();
    assert_eq!(p.document.wbs_categories.get(&work).map(String::as_str), Some("Procurement"));
    // An unchanged project writes the original bytes back, WBSCategory included.
    assert_eq!(xml_export::export(&p.document, false).unwrap().bytes, xml.as_bytes());
    // A category list no WBS element uses stays in the original bytes only.
    assert!(import(&listed_only).unwrap().document.wbs_categories.is_empty());
    refused(&xml.replace("<WBSCategoryObjectId>7<", "<WBSCategoryObjectId>8<"), "WBSCategoryObjectId 8");
}

/// releases run here are 22.12 and 25.12; the other releases change only the namespace of the same fixture.
#[test]
fn xml_of_any_schema_release_imports_the_same_project() {
    let base = xml_import::preview(fixture().into_bytes(), ctx()).unwrap();
    let want = serde_json::to_value(&base.document.input).unwrap();
    for release in ["25.12", "8.2", "15.2", "23.4", "26.4"] {
        let text = fixture().replace("/V22.12/", &format!("/V{release}/"));
        let preview = xml_import::preview(text.into_bytes(), ctx()).unwrap_or_else(|e| panic!("V{release}: {e}"));
        let mut got = serde_json::to_value(&preview.document.input).unwrap();
        let mut expect = want.clone();
        // The case id hashes the file's own bytes.
        got["case_id"] = serde_json::Value::Null;
        expect["case_id"] = serde_json::Value::Null;
        assert_eq!(got, expect, "V{release}");
    }
    for bad in ["/V22.12.0/", "/Vx/", "/V22/"] {
        let text = fixture().replace("/V22.12/", bad);
        assert!(xml_import::preview(text.into_bytes(), ctx()).is_err(), "{bad}");
    }
}

/// The 25.12 release's own XML exports (evidence of the xerver captures) are accepted when that folder is present.
#[test]
#[ignore = "needs reference exports that are not shipped in this repository"]
fn compat_25_12s_own_xml_exports_pass_the_namespace_check() {
    let root = std::path::PathBuf::from(r"compat-reference\compat-reference/");
    let Ok(cases) = std::fs::read_dir(&root) else { return };
    let mut read = 0;
    for case in cases.flatten() {
        let Ok(bytes) = std::fs::read(case.path().join("compat-export.xml")) else { continue };
        let doc = sam_exchange::xml::CompatXmlDocument::parse(bytes).unwrap_or_else(|e| panic!("{:?}: {e}", case.file_name()));
        assert_eq!(doc.schema_release(), Some(sam_domain::compat_version::P25_12));
        read += 1;
    }
    assert!(read > 0);
}

#[test]
fn the_imported_project_carries_the_schema_release_and_each_activitys_leveling_priority() {
    let base = fixture();
    assert_eq!(import(&base).unwrap().document.settings.compat_release.as_deref(), Some("22.12"));
    let newer = crate_swap(&base, "22.12", "25.12");
    assert_eq!(import(&newer).unwrap().document.settings.compat_release.as_deref(), Some("25.12"));
    let older = crate_swap(&base, "22.12", "8.2");
    assert_eq!(import(&older).unwrap().document.settings.compat_release.as_deref(), Some("8.2"));
    // No LevelingPriority element: every activity is Normal.
    let none = import(&base).unwrap();
    assert!(none.document.input.activities.iter().all(|a| a.leveling_priority == sam_domain::schedule::LevelingPriority::Normal));
    // One activity's priority is read, and the others stay Normal.
    let one = in_activity(&base, 0, "<Name>", "<LevelingPriority>Top</LevelingPriority>\n      <Name>");
    let one = import(&one).unwrap();
    let kinds: Vec<_> = one.document.input.activities.iter().map(|a| a.leveling_priority).collect();
    assert_eq!(kinds[0], sam_domain::schedule::LevelingPriority::Top, "{kinds:?}");
    assert!(kinds[1..].iter().all(|p| *p == sam_domain::schedule::LevelingPriority::Normal), "{kinds:?}");
    // A value the standard behaviour does not use is refused.
    refused(&in_activity(&base, 0, "<Name>", "<LevelingPriority>Urgent</LevelingPriority>\n      <Name>"), "LevelingPriority");
}

/// Where two JSON values differ (path, XML side, XER side), so a failure names the field.
fn json_differences(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
    use serde_json::Value::{Array, Object};
    match (a, b) {
        (Object(x), Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                json_differences(&format!("{path}/{key}"), x.get(key).unwrap_or(&serde_json::Value::Null), y.get(key).unwrap_or(&serde_json::Value::Null), out);
            }
        }
        (Array(x), Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                json_differences(&format!("{path}/{i}"), p, q, out);
            }
        }
        _ if a != b => out.push(format!("{path}: xml {a} vs xer {b}")),
        _ => {}
    }
}

fn crate_swap(text: &str, from: &str, to: &str) -> String {
    sam_exchange::xml_namespace::swap_release(text, from, to)
}
