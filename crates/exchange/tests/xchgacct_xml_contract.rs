//! xchgacct: XML both ways for cost accounts, resources, roles, curves, units of measure, notebook topics, resource
//! assignments (CostAccountObjectId, RateType, curves), expenses (CostAccountObjectId) and project / WBS notes, and
//! activity code colours.
//!
//! The writer is held to the 25.12 release's own output: each fixture pair is one the 25.12 release export of the same project in XER and
//! xv-curves). SAM writes XML from the standard XER and every element of the kinds below must equal the standard, field for field, except
//! the seconds of an effective date (the standard database holds them, the XER does not).
//! The reader tests build XML in the shape of 25.12 release's exports. Written with the work; run once at the end of the
//! whole build.
use sam_exchange::{TextEncoding, XerDocument, compat_xml, project_import::ImportContext, xml::COMPAT_NAMESPACE, xml_import};
use std::collections::BTreeMap;

type Element = BTreeMap<String, String>;

fn unescape(t: &str) -> String {
    let t = t.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")).map_or_else(|| t.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&"), str::to_owned);
    t
}

/// The elements `name` at indentation `depth` (two spaces a level) of standard-formatted XML, each as field -> text ("NIL"
/// for nil); a nested element's leaves are "Parent/Child".
fn elements(xml: &str, name: &str, depth: usize) -> Vec<Element> {
    let lines: Vec<&str> = xml.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    let (open, close) = (format!("{}<{name}>", "  ".repeat(depth)), format!("{}</{name}>", "  ".repeat(depth)));
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i] != open {
            i += 1;
            continue;
        }
        let mut e = Element::new();
        i += 1;
        let mut parent: Option<String> = None;
        while i < lines.len() && lines[i] != close {
            let line = lines[i].trim_start();
            let indent = (lines[i].len() - line.len()) / 2;
            if let Some(p) = &parent {
                if line == format!("</{p}>") {
                    parent = None;
                    i += 1;
                    continue;
                }
            }
            let key = |field: &str| match &parent {
                Some(p) if indent > depth + 1 => format!("{p}/{field}"),
                _ => field.to_owned(),
            };
            if let Some(rest) = line.strip_prefix('<') {
                let tag: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                if rest[tag.len()..].starts_with(" xsi:nil=\"true\" />") {
                    e.insert(key(&tag), "NIL".into());
                } else if rest[tag.len()..].starts_with(" />") {
                    e.insert(key(&tag), String::new());
                } else if rest[tag.len()..] == *">" && indent == depth + 1 {
                    parent = Some(tag);
                } else {
                    let after = &rest[tag.len() + 1..];
                    let end = format!("</{tag}>");
                    let mut text = after.to_owned();
                    while !text.ends_with(&end) && i + 1 < lines.len() {
                        i += 1;
                        text.push('\n');
                        text.push_str(lines[i]);
                    }
                    e.insert(key(&tag), unescape(text.trim_end_matches(&end)));
                }
            }
            i += 1;
        }
        out.push(e);
        i += 1;
    }
    out
}

fn fixture(name: &str) -> Vec<u8> {
    {
        let bytes = std::fs::read(format!("{}/tests/fixtures/xchgacct/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap_or_else(|e| panic!("{name}: {e}"));
        if name.ends_with(".xml") { sam_exchange::xml_namespace::expand_bytes(&bytes) } else { bytes }
    }
}

/// SAM's XML from the standard XER of the pair, and the standard XML.
fn pair(stem: &str) -> (String, String) {
    let xer = XerDocument::parse(fixture(&format!("{stem}.compat-25.12.xer")), TextEncoding::Windows1252).unwrap();
    let code = xer.table("PROJECT").map(|t| t.rows[0][t.field("proj_short_name").unwrap()].clone()).unwrap();
    let ours = String::from_utf8(compat_xml::from_xer(&xer, &code).unwrap().bytes).unwrap();
    let compat = String::from_utf8(fixture(&format!("{stem}.compat-25.12.xml"))).unwrap();
    (ours, compat.trim_start_matches('\u{feff}').to_owned())
}

/// Every element of `name` has SAM's twin (same key), with the same fields and values.
fn same(stem: &str, ours: &str, compat: &str, name: &str, depth: usize, key: &[&str]) -> usize {
    let strip = |list: Vec<Element>| -> Vec<Element> {
        list.into_iter().map(|e| e.into_iter().filter(|(k, _)| !(k == "Code" || k == "UDF" || k.starts_with("Code/") || k.starts_with("UDF/"))).collect()).collect()
    };
    let theirs = strip(elements(compat, name, depth));
    let mine = strip(elements(ours, name, depth));
    let k = |e: &Element| key.iter().map(|f| e.get(*f).cloned().unwrap_or_default()).collect::<Vec<_>>();
    assert_eq!(mine.len(), theirs.len(), "{stem}: {name} count");
    for t in &theirs {
        let m = mine.iter().find(|m| k(m) == k(t)).unwrap_or_else(|| panic!("{stem}: {name} {:?} is not written", k(t)));
        assert_eq!(m.keys().collect::<Vec<_>>(), t.keys().collect::<Vec<_>>(), "{stem}: {name} {:?} fields", k(t));
        for (field, value) in t {
            let mine = &m[field];
            if field.ends_with("EffectiveDate") {
                assert_eq!(mine.get(..16), value.get(..16), "{stem}: {name} {:?} {field}", k(t));
            } else {
                assert_eq!(mine, value, "{stem}: {name} {:?} {field}", k(t));
            }
        }
    }
    theirs.len()
}

#[test]
fn the_writer_gives_reference_own_elements_for_reference_own_xer() {
    let id = &["ObjectId"];
    let (ours, compat) = pair("apply-actuals");
    assert_eq!(same("apply-actuals", &ours, &compat, "CostAccount", 1, id), 2);
    same("apply-actuals", &ours, &compat, "Resource", 1, id);
    same("apply-actuals", &ours, &compat, "ResourceRate", 1, id);
    assert_eq!(same("apply-actuals", &ours, &compat, "ResourceAssignment", 2, id), 8);
    assert_eq!(same("apply-actuals", &ours, &compat, "ActivityExpense", 2, id), 6);
    assert!(ours.contains("<CostAccountObjectId>744</CostAccountObjectId>"), "an assignment's cost account is written");

    let (ours, compat) = pair("capdb-rich-core-v2");
    for name in ["CostAccount", "NotebookTopic", "Role", "RoleRateNew", "RoleRate", "RoleLimit", "Resource", "ResourceRate", "UnitOfMeasure"] {
        same("capdb", &ours, &compat, name, 1, id);
    }
    same("capdb", &ours, &compat, "ResourceRole", 1, &["ResourceObjectId", "RoleObjectId"]);
    same("capdb", &ours, &compat, "ResourceAssignment", 2, id);
    same("capdb", &ours, &compat, "ActivityExpense", 2, id);
    assert_eq!(same("capdb", &ours, &compat, "ProjectNote", 2, id), 2, "the project's notebook topics, WBSObjectId nil");
    // Activity code colours: The standard `#RRGGBB` for the XER's `RRGGBB`.
    let colour = |xml: &str| elements(xml, "ActivityCode", 1).into_iter().map(|e| (e["ObjectId"].clone(), e.get("Color").cloned())).collect::<BTreeMap<_, _>>();
    assert_eq!(colour(&ours), colour(&compat));
    assert!(ours.contains("<Color>#0000FF</Color>"));

    let (ours, compat) = pair("xv-curves");
    assert_eq!(same("xv-curves", &ours, &compat, "ResourceCurve", 1, id), 3);
    same("xv-curves", &ours, &compat, "ResourceAssignment", 2, id);
    assert!(ours.contains("<ResourceCurveObjectId>23</ResourceCurveObjectId>"));
}

#[test]
fn the_root_and_project_orders_are_reference() {
    const ROOT: &[&str] = &[
        "ProjectList", "DisplayCurrency", "UnitOfMeasure", "CostAccount", "Currency", "UDFType", "ExpenseCategory", "NotebookTopic",
        "WBSCategory", "OBS", "Calendar", "ResourceCurve", "Role", "RoleRateNew", "RoleRate", "RoleLimit", "Resource", "ResourceRate",
        "ActivityCodeType", "ActivityCode", "FinancialPeriodTemplate", "ResourceRole", "Project",
    ];
    const PROJECT: &[&str] = &[
        "Calendar", "WBS", "ProjectNote", "ActivityCodeType", "ActivityCode", "Activity", "ResourceAssignment", "ActivityExpense",
        "ActivityNote", "ActivityStep", "Relationship", "ScheduleOptions",
    ];
    // The names of `known` in the order of their first element at `depth`.
    let order = |xml: &str, depth: usize, known: &[&str]| {
        let indent = "  ".repeat(depth);
        let mut seen: Vec<String> = Vec::new();
        for line in xml.split('\n').map(|l| l.trim_end_matches('\r')) {
            if let Some(tag) = line.strip_prefix(&format!("{indent}<")).and_then(|r| r.strip_suffix('>')) {
                if known.contains(&tag) && !seen.iter().any(|t| t == tag) {
                    seen.push(tag.to_owned());
                }
            }
        }
        seen
    };
    for (stem, depth, known) in [("capdb-rich-core-v2", 1, ROOT), ("capdb-rich-core-v2", 2, PROJECT), ("apply-actuals", 1, ROOT), ("apply-actuals", 2, PROJECT), ("xv-curves", 1, ROOT)] {
        let (ours, compat) = pair(stem);
        let (mine, theirs) = (order(&ours, depth, known), order(&compat, depth, known));
        let common = |list: &[String], other: &[String]| list.iter().filter(|t| other.contains(t)).cloned().collect::<Vec<_>>();
        assert_eq!(common(&mine, &theirs), common(&theirs, &mine), "{stem} order at depth {depth}");
    }
}

#[test]
fn role_rate_new_is_left_out_for_a_release_before_23_1() {
    let xer = XerDocument::parse(fixture("capdb-rich-core-v2.compat-25.12.xer"), TextEncoding::Windows1252).unwrap();
    let code = xer.table("PROJECT").map(|t| t.rows[0][t.field("proj_short_name").unwrap()].clone()).unwrap();
    let written = compat_xml::from_xer(&xer, &code).unwrap();
    assert!(String::from_utf8_lossy(&written.bytes).contains("<RoleRateNew>"));
    let (older, _) = compat_xml::for_release(written, Some(sam_domain::compat_version::Release::new(22, 12)));
    let text = String::from_utf8(older.bytes).unwrap();
    assert!(!text.contains("<RoleRateNew>"));
    assert!(text.contains("<RoleRate>") && text.contains("<RoleLimit>"));
}

// Reader: a standard-shaped XML file with every record of this piece.

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn week() -> String {
    let mut w = String::from("      <StandardWorkWeek>\n");
    for day in ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"] {
        w.push_str(&format!("        <StandardWorkHours>\n          <DayOfWeek>{day}</DayOfWeek>\n"));
        if day == "Sunday" || day == "Saturday" {
            w.push_str("          <WorkTime xsi:nil=\"true\" />\n");
        } else {
            w.push_str("          <WorkTime>\n            <Start>08:00:00</Start>\n            <Finish>16:59:00</Finish>\n          </WorkTime>\n");
        }
        w.push_str("        </StandardWorkHours>\n");
    }
    w.push_str("      </StandardWorkWeek>\n");
    w
}

fn activity(id: &str, object: u32, hours: &str) -> String {
    format!("    <Activity>
      <CalendarObjectId>639</CalendarObjectId>
      <DurationType>Fixed Duration and Units</DurationType>
      <Id>{id}</Id>
      <Name>Work {id}</Name>
      <ObjectId>{object}</ObjectId>
      <PercentCompleteType>Duration</PercentCompleteType>
      <PlannedDuration>{hours}</PlannedDuration>
      <ProjectObjectId>369</ProjectObjectId>
      <RemainingDuration>{hours}</RemainingDuration>
      <Status>Not Started</Status>
      <Type>Task Dependent</Type>
      <WBSObjectId>3683</WBSObjectId>
    </Activity>
")
}

/// `root` goes before Currency, `parts` before ScheduleOptions, `assignment` into the assignment element.
fn file(root: &str, parts: &str, assignment: &str) -> String {
    format!("<?xml version=\"1.0\" encoding=\"utf-8\"?>
<APIBusinessObjects xmlns=\"{COMPAT_NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">
{root}  <Currency>
    <ExchangeRate>1</ExchangeRate>
    <Id>CAD</Id>
    <ObjectId>1</ObjectId>
  </Currency>
  <Resource>
    <AutoComputeActuals>1</AutoComputeActuals>
    <CalculateCostFromUnits>1</CalculateCostFromUnits>
    <CurrencyObjectId>1</CurrencyObjectId>
    <DefaultUnitsPerTime>1</DefaultUnitsPerTime>
    <EmailAddress xsi:nil=\"true\" />
    <Id>ENG</Id>
    <IsActive>1</IsActive>
    <IsOverTimeAllowed>0</IsOverTimeAllowed>
    <Name>Engineer</Name>
    <ObjectId>501</ObjectId>
    <OvertimeFactor>1</OvertimeFactor>
    <ParentObjectId xsi:nil=\"true\" />
    <ResourceType>Labor</ResourceType>
    <UserObjectId xsi:nil=\"true\" />
  </Resource>
  <ResourceRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>601</ObjectId>
    <PricePerUnit>50</PricePerUnit>
    <PricePerUnit2>55</PricePerUnit2>
    <PricePerUnit3>0</PricePerUnit3>
    <PricePerUnit4>0</PricePerUnit4>
    <PricePerUnit5>0</PricePerUnit5>
    <ResourceObjectId>501</ResourceObjectId>
    <ShiftPeriodObjectId xsi:nil=\"true\" />
  </ResourceRate>
  <Project>
    <ActivityDefaultCalendarObjectId>639</ActivityDefaultCalendarObjectId>
    <ActivityIdIncrement>10</ActivityIdIncrement>
    <ActivityIdPrefix>A</ActivityIdPrefix>
    <ActivityIdSuffix>1000</ActivityIdSuffix>
    <CriticalActivityFloatLimit>0</CriticalActivityFloatLimit>
    <CriticalActivityPathType>Critical Float</CriticalActivityPathType>
    <DataDate>2026-11-09T08:00:00</DataDate>
    <Id><![CDATA[ACC-XML]]></Id>
    <Name><![CDATA[Cost accounts in XML]]></Name>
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
      <Name>ACC-5D</Name>
      <ObjectId>639</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <Type>Project</Type>
{week}    </Calendar>
    <WBS>
      <Code>WORK</Code>
      <Name>Work</Name>
      <ObjectId>3683</ObjectId>
      <ParentObjectId xsi:nil=\"true\" />
      <ProjectObjectId>369</ProjectObjectId>
      <SequenceNumber>1</SequenceNumber>
    </WBS>
{a1}{a2}    <ResourceAssignment>
      <ActivityObjectId>35847</ActivityObjectId>
      <DrivingActivityDatesFlag>1</DrivingActivityDatesFlag>
      <IsCostUnitsLinked>1</IsCostUnitsLinked>
      <ObjectId>701</ObjectId>
      <PlannedCost>880</PlannedCost>
      <PlannedUnits>16</PlannedUnits>
      <PlannedUnitsPerTime>1</PlannedUnitsPerTime>
      <PricePerUnit>55</PricePerUnit>
      <Proficiency>3 - Skilled</Proficiency>
      <ProjectObjectId>369</ProjectObjectId>
      <RateSource>Resource</RateSource>
      <RemainingCost>880</RemainingCost>
      <RemainingUnits>16</RemainingUnits>
      <RemainingUnitsPerTime>1</RemainingUnitsPerTime>
      <ResourceObjectId>501</ResourceObjectId>
      <ResourceType>Labor</ResourceType>
{assignment}    </ResourceAssignment>
{parts}    <ScheduleOptions>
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
", week = week(), a1 = activity("A1000", 35847, "16"), a2 = activity("A1010", 35848, "8"))
}

const ROOT: &str = "  <CostAccount>
    <Description xsi:nil=\"true\" />
    <Id>C</Id>
    <Name>Construction</Name>
    <ObjectId>743</ObjectId>
    <ParentObjectId xsi:nil=\"true\" />
    <SequenceNumber>0</SequenceNumber>
  </CostAccount>
  <CostAccount>
    <Description>\u{feff}Site materials</Description>
    <Id>C.M</Id>
    <Name>Materials</Name>
    <ObjectId>744</ObjectId>
    <ParentObjectId>743</ParentObjectId>
    <SequenceNumber>1</SequenceNumber>
  </CostAccount>
  <NotebookTopic>
    <AvailableForActivity>1</AvailableForActivity>
    <AvailableForEPS>1</AvailableForEPS>
    <AvailableForProject>1</AvailableForProject>
    <AvailableForWBS>1</AvailableForWBS>
    <Name>Scope</Name>
    <ObjectId>43</ObjectId>
    <SequenceNumber>215</SequenceNumber>
  </NotebookTopic>
  <ResourceCurve>
    <Name>Back Loaded</Name>
    <ObjectId>23</ObjectId>
    <Values>
      <Value0>0</Value0>
      <Value5>3.5</Value5>
      <Value10>3.5</Value10>
      <Value15>3.5</Value15>
      <Value20>3.5</Value20>
      <Value25>3.5</Value25>
      <Value30>3.5</Value30>
      <Value35>3.5</Value35>
      <Value40>3.5</Value40>
      <Value45>3.5</Value45>
      <Value50>3.5</Value50>
      <Value55>6.5</Value55>
      <Value60>6.5</Value60>
      <Value65>6.5</Value65>
      <Value70>6.5</Value70>
      <Value75>6.5</Value75>
      <Value80>6.5</Value80>
      <Value85>6.5</Value85>
      <Value90>6.5</Value90>
      <Value95>6.5</Value95>
      <Value100>6.5</Value100>
    </Values>
  </ResourceCurve>
";

const PARTS: &str = "    <ProjectNote>
      <Note>\u{feff}&lt;HTML&gt;&lt;BODY&gt;&lt;P&gt;Whole site scope&lt;/P&gt;&lt;/BODY&gt;&lt;/HTML&gt;</Note>
      <NotebookTopicObjectId>43</NotebookTopicObjectId>
      <ObjectId>12</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <WBSObjectId xsi:nil=\"true\" />
    </ProjectNote>
    <ProjectNote>
      <Note>\u{feff}&lt;HTML&gt;&lt;BODY&gt;&lt;P&gt;Work area
second line&lt;/P&gt;&lt;/BODY&gt;&lt;/HTML&gt;</Note>
      <NotebookTopicObjectId>43</NotebookTopicObjectId>
      <ObjectId>13</ObjectId>
      <ProjectObjectId>369</ProjectObjectId>
      <WBSObjectId>3683</WBSObjectId>
    </ProjectNote>
    <ActivityExpense>
      <ActivityObjectId>35847</ActivityObjectId>
      <CostAccountObjectId>743</CostAccountObjectId>
      <ExpenseItem>Expense 1</ExpenseItem>
      <ObjectId>753</ObjectId>
    </ActivityExpense>
    <ActivityExpense>
      <ActivityObjectId>35848</ActivityObjectId>
      <CostAccountObjectId>999</CostAccountObjectId>
      <ExpenseItem>Expense 2</ExpenseItem>
      <ObjectId>754</ObjectId>
    </ActivityExpense>
    <ActivityNote>
      <ActivityObjectId>35847</ActivityObjectId>
      <ObjectId>1</ObjectId>
    </ActivityNote>
    <ActivityNote>
      <ActivityObjectId>35848</ActivityObjectId>
      <ObjectId>2</ObjectId>
    </ActivityNote>
";

fn slot(p: &xml_import::XmlPreview) -> XerDocument {
    let source = p.document.source_xer.as_ref().unwrap();
    XerDocument::parse(source.bytes.clone(), TextEncoding::parse(&source.encoding).unwrap()).unwrap()
}

fn cell(x: &XerDocument, table: &str, row: usize, field: &str) -> String {
    let t = x.table(table).unwrap_or_else(|e| panic!("{table}: {e}"));
    t.rows[row][t.field(field).unwrap()].clone()
}

#[test]
fn cost_accounts_curves_topics_notes_and_the_assignment_links_are_read() {
    let xml = file(ROOT, PARTS, "      <CostAccountObjectId>744</CostAccountObjectId>
      <PlannedLag>8</PlannedLag>
      <RateType>Price / Unit 2</RateType>
      <ResourceCurveObjectId>23</ResourceCurveObjectId>
");
    let p = xml_import::preview(xml.into_bytes(), ctx()).unwrap_or_else(|e| panic!("{e}"));
    let x = slot(&p);
    assert_eq!(x.table("ACCOUNT").unwrap().rows.len(), 2);
    assert_eq!(cell(&x, "ACCOUNT", 1, "acct_short_name"), "C.M");
    assert_eq!(cell(&x, "ACCOUNT", 1, "parent_acct_id"), "743");
    assert_eq!(cell(&x, "ACCOUNT", 1, "acct_descr"), "Site materials");
    assert_eq!(cell(&x, "TASKRSRC", 0, "acct_id"), "744");
    assert_eq!(cell(&x, "TASKRSRC", 0, "curv_id"), "23");
    assert_eq!(cell(&x, "TASKRSRC", 0, "rate_type"), "COST_PER_QTY2");
    assert_eq!(cell(&x, "TASKRSRC", 0, "target_lag_drtn_hr_cnt"), "8");
    assert_eq!(cell(&x, "RSRCRATE", 0, "cost_per_qty2"), "55");
    assert_eq!(cell(&x, "RSRC", 0, "ot_factor"), "1");
    assert_eq!(cell(&x, "RSRCCURVDATA", 0, "pct_usage_20"), "6.5");
    assert_eq!(cell(&x, "MEMOTYPE", 0, "memo_type"), "Scope");
    let memos = x.table("WBSMEMO").unwrap();
    assert_eq!(memos.rows.len(), 2);
    assert_eq!(cell(&x, "WBSMEMO", 0, "wbs_id"), "3682", "the project's own note sits on its root WBS element");
    assert_eq!(cell(&x, "WBSMEMO", 1, "wbs_id"), "3683");
    assert!(!cell(&x, "WBSMEMO", 1, "wbs_memo").contains('\n'), "an XER cell holds no line break");
    // The notebooks reach the project as an XER import gives them.
    let record = p.document.project_record.as_ref().expect("project record with the notebooks");
    assert_eq!(record.options.notebook.len(), 1);
    assert_eq!(record.options.wbs_notebook.len(), 1);
    // The expense naming an account the file lacks is a note, not a refusal; repeated expenses and notes are kept.
    assert!(p.report.notes.iter().any(|n| n.contains("ActivityExpense 754") && n.contains("999")), "{:?}", p.report.notes);
    // schemacov5: expenses and activity notes are read into PROJCOST and TASKMEMO now, so none is left only in the original bytes.
    assert_eq!(p.report.retained_elements.get("Project/ActivityExpense"), None);
    assert_eq!(p.report.retained_elements.get("Project/ActivityNote"), None);
    assert!(p.report.interpreted_elements.iter().any(|e| e == "Project/ActivityExpense/ExpenseItem"), "{:?}", p.report.interpreted_elements);
}

#[test]
fn a_missing_account_or_curve_is_a_note_not_a_refusal() {
    let xml = file("", "", "      <CostAccountObjectId>999</CostAccountObjectId>
      <ResourceCurveObjectId>77</ResourceCurveObjectId>
");
    let p = xml_import::preview(xml.into_bytes(), ctx()).unwrap_or_else(|e| panic!("{e}"));
    let x = slot(&p);
    assert_eq!(cell(&x, "TASKRSRC", 0, "acct_id"), "");
    assert_eq!(cell(&x, "TASKRSRC", 0, "curv_id"), "");
    assert!(p.report.notes.iter().any(|n| n.contains("CostAccountObjectId 999")), "{:?}", p.report.notes);
    assert!(p.report.notes.iter().any(|n| n.contains("ResourceCurveObjectId 77")), "{:?}", p.report.notes);
}

#[test]
fn compat_25_12_dated_role_rates_and_role_rate_new_are_read() {
    let roles = "  <Role>
    <CalculateCostFromUnits>1</CalculateCostFromUnits>
    <Id>ENG</Id>
    <Name>Engineering</Name>
    <ObjectId>334</ObjectId>
    <ParentObjectId xsi:nil=\"true\" />
    <Responsibilities xsi:nil=\"true\" />
    <SequenceNumber>0</SequenceNumber>
  </Role>
  <RoleRateNew>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>103</ObjectId>
    <PricePerUnit>70</PricePerUnit>
    <PricePerUnit2>75</PricePerUnit2>
    <PricePerUnit3>0</PricePerUnit3>
    <PricePerUnit4>0</PricePerUnit4>
    <PricePerUnit5>0</PricePerUnit5>
    <RoleObjectId>334</RoleObjectId>
  </RoleRateNew>
  <RoleRate>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>103</ObjectId>
    <PricePerUnit>70</PricePerUnit>
    <PricePerUnit2>75</PricePerUnit2>
    <PricePerUnit3>0</PricePerUnit3>
    <PricePerUnit4>0</PricePerUnit4>
    <PricePerUnit5>0</PricePerUnit5>
    <RoleObjectId>334</RoleObjectId>
  </RoleRate>
  <RoleRate>
    <EffectiveDate>2026-06-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>2</MaxUnitsPerTime>
    <ObjectId>104</ObjectId>
    <PricePerUnit>80</PricePerUnit>
    <PricePerUnit2>0</PricePerUnit2>
    <PricePerUnit3>0</PricePerUnit3>
    <PricePerUnit4>0</PricePerUnit4>
    <PricePerUnit5>0</PricePerUnit5>
    <RoleObjectId>334</RoleObjectId>
  </RoleRate>
  <RoleLimit>
    <EffectiveDate>2026-01-01T00:00:00</EffectiveDate>
    <MaxUnitsPerTime>1</MaxUnitsPerTime>
    <ObjectId>103</ObjectId>
    <RoleObjectId>334</RoleObjectId>
  </RoleLimit>
";
    let p = xml_import::preview(file(roles, "", "").into_bytes(), ctx()).unwrap_or_else(|e| panic!("{e}"));
    let x = slot(&p);
    let rates = x.table("ROLERATE").unwrap();
    assert_eq!(rates.rows.len(), 2, "one row per dated rate");
    assert_eq!(cell(&x, "ROLERATE", 1, "start_date"), "2026-06-01 00:00");
    assert_eq!(cell(&x, "ROLERATE", 1, "cost_per_qty"), "80");
    assert_eq!(p.report.retained_elements.get("RoleRateNew"), Some(&1));
}

#[test]
fn an_activity_code_colour_is_read_into_the_xer_colour_cell() {
    let codes = "  <ActivityCodeType>
    <IsSecureCode>0</IsSecureCode>
    <Length>10</Length>
    <Name>Zone</Name>
    <ObjectId>205</ObjectId>
    <Scope>Global</Scope>
    <SequenceNumber>0</SequenceNumber>
  </ActivityCodeType>
  <ActivityCode>
    <CodeTypeObjectId>205</CodeTypeObjectId>
    <CodeValue>ZA</CodeValue>
    <Color>#0000ff</Color>
    <Description>Zone A</Description>
    <ObjectId>3174</ObjectId>
    <ParentObjectId xsi:nil=\"true\" />
    <SequenceNumber>0</SequenceNumber>
  </ActivityCode>
";
    let xml = file("", "", "").replacen("  <Project>\n", &format!("{codes}  <Project>\n"), 1);
    let p = xml_import::preview(xml.into_bytes(), ctx()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(cell(&slot(&p), "ACTVCODE", 0, "color"), "0000FF");
}
