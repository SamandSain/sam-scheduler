//! X9: an XML packet with two projects that share a currency, a global calendar and a role, each project with its
//! own calendar and one baseline, and a relationship from the first project to the second. The fixture is synthetic,
use sam_commands::{obs_import, Session};
use sam_domain::baselines::BaselineSlot;
use sam_exchange::{project_import::ImportContext, xml::COMPAT_NAMESPACE, xml_export, xml_import, xml_import::packet};
use sam_storage::Workspace;

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn week() -> String {
    let mut out = String::from("<StandardWorkWeek>");
    for day in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
        out.push_str(&format!("<StandardWorkHours><DayOfWeek>{day}</DayOfWeek>"));
        if day == "Sunday" || day == "Saturday" {
            out.push_str("<WorkTime xsi:nil=\"true\" />");
        } else {
            out.push_str("<WorkTime><Start>08:00:00</Start><Finish>16:59:00</Finish></WorkTime>");
        }
        out.push_str("</StandardWorkHours>");
    }
    out + "</StandardWorkWeek>"
}

fn calendar(object: u32, name: &str, kind: &str, project: Option<u32>) -> String {
    let owner = project.map_or("<ProjectObjectId xsi:nil=\"true\" />".to_owned(), |p| format!("<ProjectObjectId>{p}</ProjectObjectId>"));
    format!(
        "<Calendar><BaseCalendarObjectId xsi:nil=\"true\" /><HoursPerDay>8</HoursPerDay><HoursPerMonth>160</HoursPerMonth><HoursPerWeek>40</HoursPerWeek><HoursPerYear>1920</HoursPerYear><IsDefault>0</IsDefault><IsPersonal>0</IsPersonal><Name>{name}</Name><ObjectId>{object}</ObjectId>{owner}<Type>{kind}</Type>{}</Calendar>",
        week()
)
}

fn activity(project: u32, wbs: u32, calendar: u32, id: &str, object: u32) -> String {
    format!(
        "<Activity><ActualDuration>0</ActualDuration><ActualLaborCost>0</ActualLaborCost><AtCompletionDuration>16</AtCompletionDuration><CalendarObjectId>{calendar}</CalendarObjectId><DurationType>Fixed Duration and Units</DurationType><ExpectedFinishDate xsi:nil=\"true\" /><FinishDate>2026-11-10T17:00:00</FinishDate><GUID>{{C421F4C1-7162-447F-878A-{object:012}}}</GUID><Id>{id}</Id><Name>Work {id}</Name><ObjectId>{object}</ObjectId><PercentComplete>0</PercentComplete><PercentCompleteType>Duration</PercentCompleteType><PlannedDuration>16</PlannedDuration><PlannedFinishDate>2026-11-10T17:00:00</PlannedFinishDate><PrimaryConstraintType xsi:nil=\"true\" /><ProjectObjectId>{project}</ProjectObjectId><RemainingDuration>16</RemainingDuration><Status>Not Started</Status><Type>Task Dependent</Type><WBSObjectId>{wbs}</WBSObjectId></Activity>"
)
}

fn relationship(object: u32, from: (u32, u32), to: (u32, u32), lag: &str) -> String {
    format!(
        "<Relationship><Lag>{lag}</Lag><ObjectId>{object}</ObjectId><PredecessorActivityObjectId>{}</PredecessorActivityObjectId><PredecessorProjectObjectId>{}</PredecessorProjectObjectId><SuccessorActivityObjectId>{}</SuccessorActivityObjectId><SuccessorProjectObjectId>{}</SuccessorProjectObjectId><Type>Finish to Start</Type></Relationship>",
        from.1, from.0, to.1, to.0
)
}

/// The contents of a Project or BaselineProject: `object` is its ObjectId, `n` picks the other IDs, `extra` adds
/// relationships to other projects.
fn body(object: u32, n: u32, code: &str, baseline: Option<u32>, extra: &str) -> String {
    let (calendar_id, wbs_root, wbs, a, b) = (n * 100 + 39, n * 1000 + 682, n * 1000 + 683, n * 10000 + 5847, n * 10000 + 5848);
    let reference = baseline.map_or(String::new(), |b| format!("<CurrentBaselineProjectObjectId>{b}</CurrentBaselineProjectObjectId>"));
    format!(
        "<ActivityDefaultCalendarObjectId>{calendar_id}</ActivityDefaultCalendarObjectId><ActivityIdIncrement>10</ActivityIdIncrement><ActivityIdPrefix>A</ActivityIdPrefix><ActivityIdSuffix>1000</ActivityIdSuffix><CriticalActivityFloatLimit>0</CriticalActivityFloatLimit><CriticalActivityPathType>Critical Float</CriticalActivityPathType>{reference}<DataDate>2026-11-09T08:00:00</DataDate><GUID>{{64CEBD3C-C7FE-4C21-92D4-{n:012}}}</GUID><Id>{code}</Id><Name>Project {code}</Name><ObjectId>{object}</ObjectId><ParentEPSObjectId>3667</ParentEPSObjectId><PlannedStartDate>2026-11-09T08:00:00</PlannedStartDate><WBSObjectId>{wbs_root}</WBSObjectId>{}<WBS><Code>WORK</Code><Name>Work</Name><ObjectId>{wbs}</ObjectId><ParentObjectId xsi:nil=\"true\" /><ProjectObjectId>{object}</ProjectObjectId><SequenceNumber>1</SequenceNumber></WBS>{}{}{}{extra}<ScheduleOptions><CalculateFloatBasedOnFinishDate>1</CalculateFloatBasedOnFinishDate><ComputeTotalFloatType>Smallest of Start Float and Finish Float</ComputeTotalFloatType><IgnoreOtherProjectRelationships>0</IgnoreOtherProjectRelationships><MakeOpenEndedActivitiesCritical>0</MakeOpenEndedActivitiesCritical><MultipleFloatPathsEnabled>0</MultipleFloatPathsEnabled><OutOfSequenceScheduleType>Retained Logic</OutOfSequenceScheduleType><ProjectObjectId>{object}</ProjectObjectId><RelationshipLagCalendar>Predecessor Activity Calendar</RelationshipLagCalendar><StartToStartLagCalculationType>0</StartToStartLagCalculationType><UseExpectedFinishDates>1</UseExpectedFinishDates></ScheduleOptions>",
        calendar(calendar_id, &format!("{code}-5D"), "Project", Some(object)),
        activity(object, wbs, calendar_id, "A1000", a),
        activity(object, wbs, calendar_id, "A1010", b),
        relationship(n * 1000 + 232, (object, a), (object, b), "0"),
)
}

const A: u32 = 369;
const B: u32 = 470;
const LINK: &str = "5000";

/// A BaselineProject's contents: refapibo.xsd 22.12's BaselineProjectType has no ScheduleOptions (a baseline reads its
fn baseline_body(object: u32, n: u32, code: &str) -> String {
    let body = body(object, n, code, None, "");
    let start = body.find("<ScheduleOptions>").unwrap();
    let end = body.find("</ScheduleOptions>").unwrap() + "</ScheduleOptions>".len();
    format!("{}{}", &body[..start], &body[end..])
}

/// Shared definitions, then both Projects, then both BaselineProjects, as refapibo.xsd orders them. Project B holds the
/// relationship from A's A1010 to its own A1000.
fn packet_with(role_name: &str, link_lag: &str) -> String {
    let link = relationship(5000, (A, 15848), (B, 25847), link_lag);
    let elements = [
        "<Currency><Id>CAD</Id><ObjectId>1</ObjectId></Currency>".to_owned(),
        calendar(600, "Global 5D", "Global", None),
        format!("<Role><Id>ENG</Id><Name>{role_name}</Name><ObjectId>55</ObjectId></Role>"),
        format!("<Project>{}</Project>", body(A, 1, "SYN-A", Some(790), "")),
        format!("<Project>{}</Project>", body(B, 2, "SYN-B", Some(890), &link)),
        format!("<BaselineProject><OriginalProjectObjectId>{A}</OriginalProjectObjectId>{}</BaselineProject>", baseline_body(790, 1, "SYN-A-B1")),
        format!("<BaselineProject><OriginalProjectObjectId>{B}</OriginalProjectObjectId>{}</BaselineProject>", baseline_body(890, 2, "SYN-B-B1")),
    ];
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<APIBusinessObjects xmlns=\"{COMPAT_NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  {}\n</APIBusinessObjects>\n",
        elements.join("\n  ")
)
}

fn packet() -> String {
    packet_with("Engineer", "8")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("xml-packet-contract-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn a_packet_splits_into_parts_with_shared_definitions_and_owned_baselines_and_joins_back_byte_for_byte() {
    let xml = packet();
    let split = packet::split(xml.clone().into_bytes()).unwrap();
    assert_eq!(split.members.len(), 2);
    let codes: Vec<_> = split.members.iter().map(|m| m.project_code.as_str()).collect();
    assert_eq!(codes, ["SYN-A", "SYN-B"]);
    assert_eq!(split.members[0].baseline_object_ids, ["790"]);
    assert_eq!(split.members[1].baseline_object_ids, ["890"]);
    for (member, other) in [(&split.members[0], "SYN-B"), (&split.members[1], "SYN-A")] {
        let text = String::from_utf8(member.bytes.clone()).unwrap();
        for shared in ["<Name>Global 5D</Name>", "<Name>Engineer</Name>", "<Id>CAD</Id>"] {
            assert_eq!(text.matches(shared).count(), 1, "{shared} in {}", member.project_code);
        }
        assert!(!text.contains(&format!("<Id>{other}</Id>")));
        assert_eq!(text.matches("<BaselineProject>").count(), 1);
    }
    assert_eq!(split.links.len(), 1);
    let link = &split.links[0];
    assert_eq!((link.source_id.as_str(), link.relationship_type.as_str()), (LINK, "FS"));
    assert_eq!((link.predecessor.project.as_str(), link.predecessor.activity.as_str()), ("SYN-A", "A1010"));
    assert_eq!((link.successor.project.as_str(), link.successor.activity.as_str()), ("SYN-B", "A1000"));
    assert_eq!(link.lag_hours.minutes(), 480);

    let parts: Vec<_> = split.members.iter().map(|m| (m.project_code.clone(), m.bytes.clone())).collect();
    let (joined, _) = packet::merge(&parts).unwrap();
    assert_eq!(String::from_utf8(joined).unwrap(), xml);

    // A file with one Project is not rewritten.
    let single = split.members[0].bytes.clone();
    assert_eq!(packet::split(single.clone()).unwrap().members[0].bytes, single);
}

#[test]
fn packet_conflicts_and_dangling_references_are_refused() {
    let xml = packet();
    let refused = |text: String| packet::split(text.into_bytes()).err().expect("accepted");
    assert!(refused(xml.replace(&format!("<ObjectId>{B}</ObjectId><ParentEPSObjectId>"), &format!("<ObjectId>{A}</ObjectId><ParentEPSObjectId>"))).contains("share ObjectId"));
    assert!(refused(xml.replace("<Id>SYN-B</Id>", "<Id>syn-a</Id>")).contains("same Id"));
    assert!(refused(xml.replace(&format!("<OriginalProjectObjectId>{B}</OriginalProjectObjectId>"), "<OriginalProjectObjectId>999</OriginalProjectObjectId>")).contains("not a Project of this file"));
    assert!(refused(xml.replace(&format!("<PredecessorProjectObjectId>{A}</PredecessorProjectObjectId><SuccessorActivityObjectId>25847"), "<PredecessorProjectObjectId>999</PredecessorProjectObjectId><SuccessorActivityObjectId>25847")).contains("not in this file"));

    // Two parts whose shared Role differs are not joined.
    let one = packet::split(xml.into_bytes()).unwrap();
    let other = packet::split(packet_with("Engineer (edited)", "8").into_bytes()).unwrap();
    let parts = vec![
        (one.members[0].project_code.clone(), one.members[0].bytes.clone()),
        (other.members[1].project_code.clone(), other.members[1].bytes.clone()),
    ];
    assert!(packet::merge(&parts).unwrap_err().contains("Role ObjectId 55"));
    // The same project twice is refused.
    let twice = vec![
        (one.members[1].project_code.clone(), one.members[1].bytes.clone()),
        ("again".into(), one.members[1].bytes.clone()),
    ];
    assert!(packet::merge(&twice).is_err());
    // A set whose relationship names a project outside it is refused rather than written with a dangling link.
    let dangling = String::from_utf8(one.members[1].bytes.clone()).unwrap().replace(
        &format!("<PredecessorProjectObjectId>{A}</PredecessorProjectObjectId><SuccessorActivityObjectId>25847"),
        "<PredecessorProjectObjectId>999</PredecessorProjectObjectId><SuccessorActivityObjectId>25847",
);
    let outside = vec![
        (one.members[0].project_code.clone(), one.members[0].bytes.clone()),
        (one.members[1].project_code.clone(), dangling.into_bytes()),
    ];
    assert!(packet::merge(&outside).unwrap_err().contains("not in this file"));
}

#[test]
fn each_part_exports_its_own_bytes_and_a_changed_link_is_refused() {
    let previews = xml_import::preview_packet(packet().into_bytes(), ctx()).unwrap();
    assert_eq!(previews.len(), 2);
    let split = packet::split(packet().into_bytes()).unwrap();
    for (preview, member) in previews.iter().zip(&split.members) {
        assert_eq!(preview.document.interproject_relationships, split.links);
        let out = xml_export::export(&preview.document, false).unwrap();
        assert!(out.report.unchanged);
        assert_eq!(out.bytes, member.bytes);
        // Project B's XML holds the relationship; Project A reports it is written by B's XML.
        assert_eq!(out.report.not_written.len(), usize::from(member.project_code == "SYN-A"));
    }
    let mut edited = previews[1].document.clone();
    edited.interproject_relationships[0].lag_hours = sam_domain::schedule::SignedHours::from_minutes(0);
    assert!(xml_export::export(&edited, false).err().expect("exported").contains("changed in SAM"));
    edited.interproject_relationships.clear();
    assert!(xml_export::export(&edited, false).err().expect("exported").contains("removed in SAM"));
    // The single-project preview still refuses a packet.
    assert!(xml_import::preview(packet().into_bytes(), ctx()).is_err());
}

#[test]
fn independent_projects_with_the_same_source_numbers_export_together() {
    let sessions: Vec<_> = ["ONE", "TWO"].into_iter().map(|id| {
        let doc = sam_commands::new_document(id, id, "2027-04-12 08:00").unwrap();
        let mut session = Session::new(doc).unwrap();
        session.execute(sam_commands::Command::UpsertActivity {
            previous_id: None, id: "A1000".into(), name: "Dig".into(), wbs: "ROOT".into(), duration_hours: 8,
        }).unwrap();
        let source = sam_exchange::project_export::export(session.document(), "2027-04-12", "USD").unwrap();
        let preview = sam_exchange::project_import::preview(source.bytes, sam_exchange::TextEncoding::Windows1252, ctx()).unwrap();
        Session::new(preview.document).unwrap()
    }).collect();
    let out = scratch("independent.xml");
    sam_commands::xml_exchange::export_xml_set(&sessions, &out).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(String::from_utf8_lossy(&bytes).matches("<ProjectList>").count(), 1);
    let packet = packet::split(bytes).unwrap();
    assert_eq!(packet.members.len(), 2);
    assert_ne!(packet.members[0].project_object_id, packet.members[1].project_object_id);
    for member in packet.members {
        let text = String::from_utf8(member.bytes).unwrap();
        assert!(text.contains(&format!("<ProjectObjectId>{}</ProjectObjectId>", member.project_object_id)));
    }
}

#[test]
fn both_projects_and_their_baselines_are_reviewed_saved_together_and_export_as_one_file() {
    let path = scratch("packet.db");
    let mut store = Workspace::create(&path).unwrap();
    let members: Vec<_> = xml_import::preview_packet(packet().into_bytes(), ctx()).unwrap()
.into_iter().map(|p| (0, p.document)).collect();
    let plan = obs_import::preview(&store, &members).unwrap().unwrap();
    assert_eq!(plan.projects.len(), 2);
    for project in &plan.projects {
        let baseline = project.baseline.as_ref().unwrap();
        assert_eq!(baseline.capsules.len(), 1);
        assert_eq!(baseline.project_after.as_ref(), Some(&baseline.capsules[0].id));
    }
    // A mismatched Preview writes nothing; the approved one saves both; a repeat is stale.
    assert!(obs_import::commit(&mut store, members.clone(), "wrong").is_err());
    assert!(store.list().unwrap().is_empty());
    obs_import::commit(&mut store, members.clone(), &plan.preview_sha256).unwrap();
    assert!(obs_import::commit(&mut store, members.clone(), &plan.preview_sha256).is_err());
    drop(store);

    let store = Workspace::open(&path).unwrap();
    let sessions: Vec<_> = ["SYN-A", "SYN-B"].iter().map(|id| Session::open(&store, id).unwrap()).collect();
    for session in &sessions {
        assert_eq!(session.state().baselines.len(), 1);
        assert!(session.state().baseline_assignments.contains_key(&BaselineSlot::Project));
        assert_eq!(session.document().interproject_relationships.len(), 1);
    }
    let out = scratch("both.xml");
    let report = sam_commands::xml_exchange::export_xml_set(&sessions, &out).unwrap();
    assert_eq!(report.projects.len(), 2);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), packet());
    // The written file is never replaced.
    assert!(sam_commands::xml_exchange::export_xml_set(&sessions, &out).is_err());
}

/// X9 native layout (gap audit item 12): The standard behaviour writes the far end of a cross-project relationship as a stub Project
/// with only Id, ObjectId and the reached activities (Id, Name, ObjectId, Type), as a standard-written multi-project XML
/// shows (a public multi-project XML sample, V20.12). The stub shape here copies that layout, not its data.
const STUB: u32 = 3872;
const STUB_ACTIVITY: u32 = 91795;

fn stub() -> String {
    format!(
        "<Project><Id>EXT-1</Id><ObjectId>{STUB}</ObjectId><Activity><Id>PD9005</Id><Name>Gate 5</Name><ObjectId>{STUB_ACTIVITY}</ObjectId><Type>Finish Milestone</Type></Activity></Project>"
)
}

fn packet_with_stub(with_b: bool) -> String {
    let reach = relationship(40113, (STUB, STUB_ACTIVITY), (A, 15847), "0");
    let mut elements = vec![
        "<Currency><Id>CAD</Id><ObjectId>1</ObjectId></Currency>".to_owned(),
        calendar(600, "Global 5D", "Global", None),
        stub(),
        format!("<Project>{}</Project>", body(A, 1, "SYN-A", None, &reach)),
    ];
    if with_b {
        elements.push(format!("<Project>{}</Project>", body(B, 2, "SYN-B", None, "")));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<APIBusinessObjects xmlns=\"{COMPAT_NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\n  {}\n</APIBusinessObjects>\n",
        elements.join("\n  ")
)
}

#[test]
fn compat_external_project_stubs_are_references_kept_with_the_project_that_reaches_them() {
    let xml = packet_with_stub(true);
    let split = packet::split(xml.clone().into_bytes()).unwrap();
    let codes: Vec<&str> = split.members.iter().map(|m| m.project_code.as_str()).collect();
    assert_eq!(codes, ["SYN-A", "SYN-B"], "a stub is not a project to import");
    assert_eq!(split.external, ["EXT-1"]);
    assert_eq!(split.links.len(), 1);
    let link = &split.links[0];
    assert_eq!((link.predecessor.project.as_str(), link.predecessor.activity.as_str()), ("EXT-1", "PD9005"));
    assert_eq!((link.successor.project.as_str(), link.successor.activity.as_str()), ("SYN-A", "A1000"));
    let part = |code: &str| String::from_utf8(split.members.iter().find(|m| m.project_code == code).unwrap().bytes.clone()).unwrap();
    assert!(part("SYN-A").contains("<Id>EXT-1</Id>"), "the project that reaches the stub keeps it");
    assert!(!part("SYN-B").contains("<Id>EXT-1</Id>"), "a project that does not reach it does not");

    let previews = xml_import::preview_packet(xml.into_bytes(), ctx()).unwrap();
    assert_eq!(previews.len(), 2);
    let a = previews.iter().find(|p| p.report.project_id == "SYN-A").unwrap();
    assert_eq!(a.document.interproject_relationships.len(), 1);
    Session::new(a.document.clone()).unwrap();

    // One full Project with a stub is read through the packet path, so its link is kept rather than refused.
    let single = packet_with_stub(false);
    let one = packet::split(single.clone().into_bytes()).unwrap();
    assert_eq!((one.members.len(), one.external.len()), (1, 1));
    let previews = xml_import::preview_packet(single.into_bytes(), ctx()).unwrap();
    assert_eq!(previews[0].document.interproject_relationships.len(), 1);

    // The set export writes the stub once, before the full Projects, and reads back as the same packet.
    let parts: Vec<(String, Vec<u8>)> = split.members.iter().map(|m| (m.project_code.clone(), m.bytes.clone())).collect();
    let (joined, _) = packet::merge(&parts).unwrap();
    let text = String::from_utf8(joined.clone()).unwrap();
    assert_eq!(text.matches("<Id>EXT-1</Id>").count(), 1);
    assert!(text.find("<Id>EXT-1</Id>").unwrap() < text.find("<Id>SYN-A</Id>").unwrap());
    let again = packet::split(joined).unwrap();
    assert_eq!((again.members.len(), again.external.clone(), again.links.len()), (2, vec!["EXT-1".to_owned()], 1));
}

/// The real multi-project export named in the gap audit. Set SAM_COMPAT_MULTI_PROJECT_XML to
/// the public multi-project XML sample in reference-samples (a library's own test file). Testing round only.
#[test]
#[ignore]
fn the_compat_written_multi_project_sample_splits_into_its_two_projects_and_two_references() {
    let Ok(path) = std::env::var("SAM_COMPAT_MULTI_PROJECT_XML") else { return };
    let split = packet::split(std::fs::read(path).unwrap()).unwrap();
    let codes: Vec<&str> = split.members.iter().map(|m| m.project_code.as_str()).collect();
    assert_eq!(codes, ["PROD00883", "PROD00499"]);
    assert_eq!(split.external, ["PROD00266", "PROD00228"]);
    assert!(split.links.iter().any(|l| l.predecessor.project == "PROD00228" && l.predecessor.activity == "PD9005"
        && l.successor.project == "PROD00883"));
}
