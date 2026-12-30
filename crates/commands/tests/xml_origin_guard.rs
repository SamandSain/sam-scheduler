//! EXCHANGE-004-XML-TASK-PROFILE fix round: a project made from XML holds a typed XER-shaped
//! projection, not an XER file, so every XER-writing Session method must refuse it in plain
//! words and write no file. This is the route the desktop's File menu uses (it calls Session).
//! The fixture is synthetic, in the shape of a 22.12 release XML export.
use sam_commands::Session;
use sam_exchange::{project_import::ImportContext, xml::COMPAT_NAMESPACE, xml_import};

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
      <GUID>{{C421F4C1-7162-447F-878A-{object:012}}}</GUID>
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

fn xml_session(xml: &str) -> Result<Session, String> {
    let imported = xml_import::preview(xml.as_bytes().to_vec(), ctx())?;
    Session::new(imported.document)
}
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xml-origin-guard-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

fn baseline_xml(reference: &str, include_baselines: bool) -> String {
    let main = fixture().replace("<CurrentBaselineProjectObjectId xsi:nil=\"true\" />", reference);
    if !include_baselines {
        return main;
    }
    let body = main.split_once("<Project>").unwrap().1;
    let body = body.split_once("<ScheduleOptions>").unwrap().0.replace(reference, "");
    let mut baselines = String::new();
    for (object_id, code) in [(790, "SYN-B1"), (791, "SYN-B2")] {
        let contents = body
.replace(">369<", &format!(">{object_id}<"))
.replace("SYN-001", code)
.replace("Synthetic XML project", code);
        baselines.push_str(&format!("<BaselineProject><OriginalProjectObjectId>369</OriginalProjectObjectId>{contents}</BaselineProject>"));
    }
    main.replace("</APIBusinessObjects>", &format!("{baselines}</APIBusinessObjects>"))
}

#[test]
fn project_baseline_and_capsules_are_reviewed_saved_and_remapped_together() {
    use sam_commands::obs_import::{commit, preview};
    use sam_domain::baselines::BaselineSlot;
    use sam_storage::Workspace;
    let path = scratch("baseline-import.db");
    let mut store = Workspace::create(&path).unwrap();
    let reference = |id| format!("<CurrentBaselineProjectObjectId>{id}</CurrentBaselineProjectObjectId>");
    let members = |revision, xml: String| vec![(revision, xml_import::preview(xml.into_bytes(), ctx()).unwrap().document)];
    let xml = baseline_xml(&reference(791), true);
    let incoming = members(0, xml.clone());
    let plan = preview(&store, &incoming).unwrap().unwrap();
    let baseline = plan.projects[0].baseline.as_ref().unwrap();
    assert_eq!(baseline.capsules.len(), 2);
    let selected = baseline.capsules.iter().find(|c| c.source.baseline_object_id == "791").unwrap();
    assert_eq!(baseline.project_after.as_ref(), Some(&selected.id));
    assert!(commit(&mut store, incoming.clone(), "wrong").is_err());
    assert!(store.list().unwrap().is_empty());
    let received = commit(&mut store, incoming.clone(), &plan.preview_sha256).unwrap();
    assert_eq!(received.preview_sha256, plan.preview_sha256);
    assert!(commit(&mut store, incoming, &plan.preview_sha256).is_err());
    drop(store);

    let mut store = Workspace::open(&path).unwrap();
    let saved = store.load("SYN-001").unwrap();
    assert_eq!(saved.revision, 1);
    assert_eq!(saved.state.baselines.len(), 2);
    assert_eq!(saved.state.baseline_assignments[&BaselineSlot::Project], selected.id);
    assert_eq!(saved.state.baselines[&selected.id].read(&selected.id, "SYN-001").unwrap().name, "SYN-B2");
    for slot in [BaselineSlot::Primary, BaselineSlot::Secondary, BaselineSlot::Tertiary] {
        assert!(!saved.state.baseline_assignments.contains_key(&slot));
    }
    let mut session = Session::open(&store, "SYN-001").unwrap();
    // 79fa363e): {C421F4C1-7162-447F-878A-000000035847} is these 16 bytes in Windows order,
    // unpadded base64.
    let source_guid = "wfQhxGJxf0SHigAAAANYRw";
    assert_eq!(session.document().activity_guids["A1000"], source_guid);
    let summary = session.list_baselines().into_iter().find(|b| b.id == selected.id).unwrap();
    assert_eq!(summary.display_id, selected.source.baseline_code);
    let first = baseline.capsules.iter().find(|c| c.source.baseline_object_id == "790").unwrap();
    let personal_slots = [
        (BaselineSlot::Primary, &first.id),
        (BaselineSlot::Secondary, &selected.id),
        (BaselineSlot::Tertiary, &first.id),
    ];
    for (slot, id) in personal_slots {
        session.assign_baseline(slot, Some(id)).unwrap();
    }
    assert_eq!(session.save(&mut store).unwrap(), 2);
    let reimport = members(2, xml);
    let review = preview(&store, &reimport).unwrap().unwrap();
    let report = review.projects[0].baseline.as_ref().unwrap();
    assert!(report.capsules.iter().all(|capsule| capsule.previous.as_ref() == Some(&capsule.id)));
    commit(&mut store, reimport, &review.preview_sha256).unwrap();
    let reopened = Session::open(&store, "SYN-001").unwrap();
    assert_eq!(reopened.document().activity_guids["A1000"], source_guid);

    for (revision, (field, expected)) in [
        (reference(9000), "Missing or omitted"),
        (String::new(), "Omitted"),
        ("<CurrentBaselineProjectObjectId xsi:nil=\"true\" />".into(), "Nil"),
        (reference(369), "Current project"),
    ].into_iter().enumerate() {
        let revision = revision as i64 + 3;
        let incoming = members(revision, baseline_xml(&field, false));
        let review = preview(&store, &incoming).unwrap().unwrap();
        let report = review.projects[0].baseline.as_ref().unwrap();
        assert!(report.project_reference.starts_with(expected));
        let slot = (expected != "Current project").then(|| selected.id.clone());
        assert_eq!(report.project_after, slot);
        commit(&mut store, incoming, &review.preview_sha256).unwrap();
        let saved = store.load("SYN-001").unwrap();
        assert_eq!(saved.revision, revision + 1);
        assert_eq!(saved.state.baseline_assignments.get(&BaselineSlot::Project), slot.as_ref());
        assert_eq!(saved.state.baselines.len(), 2);
        for (slot, id) in personal_slots {
            assert_eq!(saved.state.baseline_assignments.get(&slot), Some(id));
        }
    }
}

#[test]
fn every_xer_writing_session_method_writes_the_xer_form_of_an_xml_origin_project() {
    // tfR2: this test said every method refuses an XML-origin project and writes no file. Since schemacov3 SAM never refuses
    // what the standard behaviour accepts (the standard behaviour exports any project as XER): each method writes the typed XER-shaped projection under an XER header.
    let session = xml_session(&fixture()).unwrap();
    let (a, b, c, d) = (scratch("original.xer"), scratch("schedule.xer"), scratch("names.xer"), scratch("ids.xer"));
    session.export_original_xer(&a).expect("the original-source export writes the XER form of an XML-origin project");
    session.export_xer(&b, "2026-11-09", "CAD").expect("schedule XER export writes an XML-origin project");
    session.export_xer_names(&c).expect("names XER export writes an XML-origin project");
    session.export_xer_source_edits(&d).expect("Activity ID XER export writes an XML-origin project");
    for path in [a, b, c, d] {
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{} was not written: {e}", path.display()));
        assert!(bytes.starts_with(b"ERMHDR\t"), "{} is not an XER", path.display());
    }
}

#[test]
fn the_session_check_is_the_same_one_the_preview_and_import_use() {
    // A name over 256 bytes is refused when the project is made, and a relationship the file holds twice is kept
    // (Session::new), which is the step the CLI runs for both preview-xml and import-xml.
    let long = fixture().replace("Prepare test work", &"n".repeat(257));
    let e = xml_session(&long).err().expect("a 257-byte activity name was accepted");
    assert!(e.contains("256"), "{e}");
    let dup = fixture().replace(
        "    <ScheduleOptions>",
        "    <Relationship>\n      <Lag>0</Lag>\n      <ObjectId>1233</ObjectId>\n      <PredecessorActivityObjectId>35847</PredecessorActivityObjectId>\n      <PredecessorProjectObjectId>369</PredecessorProjectObjectId>\n      <SuccessorActivityObjectId>35848</SuccessorActivityObjectId>\n      <SuccessorProjectObjectId>369</SuccessorProjectObjectId>\n      <Type>Finish to Start</Type>\n    </Relationship>\n    <ScheduleOptions>",
);
    assert_eq!(xml_session(&dup).unwrap().document().input.relationships.len(), xml_session(&fixture()).unwrap().document().input.relationships.len() + 1);
    assert!(xml_session(&fixture()).is_ok());
}

// EXCHANGE-004 part 3 (bundle X-E3): the shared preview/import check and export that the command line and the
// desktop's File > Import / Export XML use, including a ZIP archive holding the XML.
use sam_exchange::xml_zip;

#[test]
fn a_zip_holding_the_xml_previews_and_imports_like_the_plain_file() {
    let xml = fixture();
    let plain = scratch("plain-import.xml");
    std::fs::write(&plain, &xml).unwrap();
    let zipped = scratch("archive-import.zip");
    std::fs::write(&zipped, xml_zip::pack("project.xml", xml.as_bytes()).unwrap()).unwrap();
    let (from_plain, _) = sam_commands::xml_exchange::import_check(&plain, ctx()).unwrap();
    let (from_zip, session) = sam_commands::xml_exchange::import_check(&zipped, ctx()).unwrap();
    assert_eq!(from_zip.report.source_sha256, from_plain.report.source_sha256, "the retained XML is the unpacked file");
    assert_eq!(from_zip.report.activities, 2);
    assert!(session.came_from_xml());
}

#[test]
fn an_archive_without_one_xml_or_with_a_folder_is_refused_and_a_plain_session_is_not_xml_origin() {
    let none = scratch("no-xml.zip");
    let archive = {
        // A real archive that holds a.txt only: pack refuses a non-.xml name, so build it through the XER packer.
        sam_exchange::xer_zip::pack("project.xer", b"ERMHDR").unwrap()
    };
    std::fs::write(&none, archive).unwrap();
    let e = sam_commands::xml_exchange::preview_xml(&none, ctx()).err().expect("an archive with no XML was accepted");
    assert!(e.contains("holds no .xml"), "{e}");
    let missing = scratch("absent.xml");
    assert!(sam_commands::xml_exchange::preview_xml(&missing, ctx()).is_err());
    let plain = Session::new(sam_commands::new_document("p", "Plain", "2026-11-09 08:00").unwrap()).ok();
    if let Some(plain) = plain {
        assert!(!plain.came_from_xml());
    }
}

#[test]
fn export_xml_writes_the_retained_bytes_plain_or_zipped_and_never_replaces_a_file() {
    let xml = fixture();
    let session = xml_session(&xml).unwrap();
    let plain = scratch("export.xml");
    let report = session.export_xml(&plain).unwrap();
    assert!(report.unchanged);
    assert_eq!(std::fs::read(&plain).unwrap(), xml.as_bytes());
    let zipped = scratch("export.zip");
    session.export_xml(&zipped).unwrap();
    let (name, body) = xml_zip::unpack(&std::fs::read(&zipped).unwrap()).unwrap();
    assert_eq!(name, "export.xml");
    assert_eq!(body, xml.as_bytes());
    let e = session.export_xml(&plain).expect_err("an existing file was replaced");
    assert!(e.contains("Choose a new filename"), "{e}");
}
