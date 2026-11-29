//! schemacov5 contracts (written with the work, run once at the end of the whole build): the Project's ActivityStep,
//! ActivityExpense and ActivityNote elements and the root ExpenseCategory elements of a 25.12 release XML file are read into
//! TASKPROC, PROJCOST, TASKMEMO and COSTTYPE, so the XER form of an XML-origin project carries them.
use sam_exchange::{TextEncoding, XerDocument, project_import::ImportContext, xml_import};

fn ctx() -> ImportContext {
    ImportContext { automatic_scheduling: false, level_during_scheduling: false, recalculate_assignment_costs: false, admin_use_assigned_calendar_conversions: true }
}

fn first_id_after(text: &str, marker: &str) -> String {
    let start = text.find(marker).unwrap_or_else(|| panic!("{marker} missing"));
    let rest = &text[start..];
    let a = rest.find("<ObjectId>").unwrap() + "<ObjectId>".len();
    let b = rest[a..].find("</ObjectId>").unwrap();
    rest[a..a + b].to_owned()
}

#[test]
fn steps_expenses_and_activity_notes_of_compat_xml_reach_the_xer_form() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct/capdb-rich-core-v2.compat-25.12.xml");
    let text = sam_exchange::xml_namespace::expand(&String::from_utf8(std::fs::read(path).unwrap()).unwrap());
    let project = first_id_after(&text, "<Project>");
    let activity = first_id_after(&text, "<Activity>");
    let root_extra = "<ExpenseCategory><Name>Travel</Name><ObjectId>9101</ObjectId><SequenceNumber>1</SequenceNumber></ExpenseCategory>\
        <NotebookTopic><AvailableForActivity>1</AvailableForActivity><AvailableForEPS>0</AvailableForEPS><AvailableForProject>0</AvailableForProject>\
        <AvailableForWBS>0</AvailableForWBS><Name>Scope</Name><ObjectId>9102</ObjectId><SequenceNumber>9</SequenceNumber></NotebookTopic>";
    let project_extra = format!(
        "<ActivityStep><ActivityObjectId>{activity}</ActivityObjectId><Description>Check the slab</Description><IsCompleted>1</IsCompleted>\
         <Name>Slab</Name><ObjectId>9103</ObjectId><PercentComplete>0.5</PercentComplete><ProjectObjectId>{project}</ProjectObjectId>\
         <SequenceNumber>2</SequenceNumber><Weight>3</Weight></ActivityStep>\
         <ActivityExpense><AccrualType>End of Activity</AccrualType><ActivityObjectId>{activity}</ActivityObjectId><ActualCost>10</ActualCost>\
         <AutoComputeActuals>0</AutoComputeActuals><ExpenseCategoryObjectId>9101</ExpenseCategoryObjectId><ExpenseItem>Flights</ExpenseItem>\
         <ObjectId>9104</ObjectId><PlannedCost>40</PlannedCost><PlannedUnits>2</PlannedUnits><PricePerUnit>20</PricePerUnit>\
         <ProjectObjectId>{project}</ProjectObjectId><RemainingCost>30</RemainingCost><Vendor>Air</Vendor></ActivityExpense>\
         <ActivityNote><ActivityObjectId>{activity}</ActivityObjectId><Note>Pour on Monday</Note><NotebookTopicObjectId>9102</NotebookTopicObjectId>\
         <ObjectId>9105</ObjectId><ProjectObjectId>{project}</ProjectObjectId></ActivityNote>"
);
    let at_root = text.find("<Project>").unwrap();
    let mut edited = text.clone();
    edited.insert_str(at_root, root_extra);
    let end = edited.rfind("</Project>").unwrap();
    edited.insert_str(end, &project_extra);
    let imported = xml_import::preview(edited.into_bytes(), ctx()).unwrap();
    let source = imported.document.source_xer.as_ref().unwrap();
    let form = xml_import::xer_form_of_source(source, &imported.document.input.project.data_date).unwrap().unwrap();
    let xer = XerDocument::parse(form.bytes.clone(), TextEncoding::parse(&form.encoding).unwrap()).unwrap();
    let cell = |table: &str, column: &str, id_column: &str, id: &str| {
        let t = xer.table(table).unwrap_or_else(|e| panic!("{table}: {e}"));
        let (c, i) = (t.field(column).unwrap(), t.field(id_column).unwrap());
        t.rows.iter().find(|r| r[i] == id).unwrap_or_else(|| panic!("{table} {id} missing"))[c].clone()
    };
    assert_eq!(cell("COSTTYPE", "cost_type", "cost_type_id", "9101"), "Travel");
    assert_eq!(cell("TASKPROC", "proc_name", "proc_id", "9103"), "Slab");
    assert_eq!(cell("TASKPROC", "complete_pct", "proc_id", "9103"), "50");
    assert_eq!(cell("TASKPROC", "complete_flag", "proc_id", "9103"), "Y");
    assert_eq!(cell("TASKPROC", "proc_wt", "proc_id", "9103"), "3");
    assert_eq!(cell("TASKPROC", "task_id", "proc_id", "9103"), activity);
    assert_eq!(cell("PROJCOST", "cost_name", "cost_item_id", "9104"), "Flights");
    assert_eq!(cell("PROJCOST", "cost_load_type", "cost_item_id", "9104"), "CL_End");
    assert_eq!(cell("PROJCOST", "cost_type_id", "cost_item_id", "9104"), "9101");
    assert_eq!(cell("PROJCOST", "target_cost", "cost_item_id", "9104"), "40");
    assert_eq!(cell("PROJCOST", "vendor_name", "cost_item_id", "9104"), "Air");
    assert_eq!(cell("TASKMEMO", "task_memo", "memo_id", "9105"), "Pour on Monday");
    assert_eq!(cell("TASKMEMO", "memo_type_id", "memo_id", "9105"), "9102");
}

#[test]
fn a_step_naming_an_unknown_activity_is_a_note_not_a_refusal() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct/capdb-rich-core-v2.compat-25.12.xml");
    let text = sam_exchange::xml_namespace::expand(&String::from_utf8(std::fs::read(path).unwrap()).unwrap());
    let project = first_id_after(&text, "<Project>");
    let mut edited = text.clone();
    let end = edited.rfind("</Project>").unwrap();
    edited.insert_str(
        end,
        &format!("<ActivityStep><ActivityObjectId>999999999</ActivityObjectId><Name>Orphan</Name><ObjectId>9201</ObjectId><ProjectObjectId>{project}</ProjectObjectId></ActivityStep>"),
);
    let imported = xml_import::preview(edited.into_bytes(), ctx()).unwrap();
    assert!(imported.report.notes.iter().any(|n| n.contains("ActivityStep 9201") && n.contains("names no activity")));
}

#[test]
fn documents_work_products_and_milestones_of_compat_xml_reach_the_xer_form() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct/capdb-rich-core-v2.compat-25.12.xml");
    let text = sam_exchange::xml_namespace::expand(&String::from_utf8(std::fs::read(path).unwrap()).unwrap());
    let project = first_id_after(&text, "<Project>");
    let activity = first_id_after(&text, "<Activity>");
    let wbs_root = {
        let start = text.find("<Project>").unwrap();
        let rest = &text[start..];
        let a = rest.find("<WBSObjectId>").unwrap() + "<WBSObjectId>".len();
        rest[a..a + rest[a..].find("</WBSObjectId>").unwrap()].to_owned()
    };
    let root_extra = "<DocumentCategory><Name>NPI</Name><ObjectId>9301</ObjectId><SequenceNumber>2</SequenceNumber></DocumentCategory>";
    let project_extra = format!(
        "<WBSMilestone><IsCompleted>0</IsCompleted><Name>Gate 1</Name><ObjectId>9302</ObjectId><ProjectObjectId>{project}</ProjectObjectId>\
         <SequenceNumber>0</SequenceNumber><WBSObjectId xsi:nil=\"true\" /><Weight>1</Weight></WBSMilestone>\
         <Document><Deliverable>1</Deliverable><DocumentCategoryObjectId>9301</DocumentCategoryObjectId><DocumentType>DM_Local</DocumentType>\
         <GUID>{{D7DB7965-E08A-C24D-ABA5-DEB2824CDCF8}}</GUID><ObjectId>9303</ObjectId><ProjectObjectId>{project}</ProjectObjectId>\
         <ReferenceNumber>DOC-1</ReferenceNumber><RevisionDate>2008-05-09T00:00:00</RevisionDate><SequenceNumber>2</SequenceNumber>\
         <Title>NPI Documents</Title><Version>1</Version></Document>\
         <ProjectDocument><ActivityObjectId>{activity}</ActivityObjectId><DocumentObjectId>9303</DocumentObjectId><IsWorkProduct>1</IsWorkProduct>\
         <ObjectId>9304</ObjectId><ProjectObjectId>{project}</ProjectObjectId><WBSObjectId>{wbs_root}</WBSObjectId></ProjectDocument>"
);
    let mut edited = text.clone();
    let at_root = edited.find("<Project>").unwrap();
    edited.insert_str(at_root, root_extra);
    let end = edited.rfind("</Project>").unwrap();
    edited.insert_str(end, &project_extra);
    let imported = xml_import::preview(edited.into_bytes(), ctx()).unwrap();
    let source = imported.document.source_xer.as_ref().unwrap();
    let form = xml_import::xer_form_of_source(source, &imported.document.input.project.data_date).unwrap().unwrap();
    let xer = XerDocument::parse(form.bytes.clone(), TextEncoding::parse(&form.encoding).unwrap()).unwrap();
    let cell = |table: &str, column: &str, id_column: &str, id: &str| {
        let t = xer.table(table).unwrap_or_else(|e| panic!("{table}: {e}"));
        let (c, i) = (t.field(column).unwrap(), t.field(id_column).unwrap());
        t.rows.iter().find(|r| r[i] == id).unwrap_or_else(|| panic!("{table} {id} missing"))[c].clone()
    };
    assert_eq!(cell("DOCCATG", "doc_catg_name", "doc_catg_id", "9301"), "NPI");
    assert_eq!(cell("DOCUMENT", "doc_name", "doc_id", "9303"), "NPI Documents");
    assert_eq!(cell("DOCUMENT", "doc_short_name", "doc_id", "9303"), "DOC-1");
    assert_eq!(cell("DOCUMENT", "deliv_flag", "doc_id", "9303"), "Y");
    assert_eq!(cell("DOCUMENT", "doc_catg_id", "doc_id", "9303"), "9301");
    assert_eq!(cell("DOCUMENT", "version_name", "doc_id", "9303"), "1");
    assert_eq!(cell("TASKDOC", "doc_id", "taskdoc_id", "9304"), "9303");
    assert_eq!(cell("TASKDOC", "wp_flag", "taskdoc_id", "9304"), "Y");
    assert_eq!(cell("TASKDOC", "task_id", "taskdoc_id", "9304"), activity);
    assert_eq!(cell("WBSSTEP", "step_name", "wbs_step_id", "9302"), "Gate 1");
    assert_eq!(cell("WBSSTEP", "wbs_id", "wbs_step_id", "9302"), wbs_root);
}

#[test]
fn thresholds_and_overhead_codes_of_compat_xml_reach_the_xer_form_with_compat_spellings() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/xchgacct/capdb-rich-core-v2.compat-25.12.xml");
    let text = sam_exchange::xml_namespace::expand(&String::from_utf8(std::fs::read(path).unwrap()).unwrap());
    let project = first_id_after(&text, "<Project>");
    let wbs_root = {
        let start = text.find("<Project>").unwrap();
        let rest = &text[start..];
        let a = rest.find("<WBSObjectId>").unwrap() + "<WBSObjectId>".len();
        rest[a..a + rest[a..].find("</WBSObjectId>").unwrap()].to_owned()
    };
    let root_extra = "<ThresholdParameter><Name>CPI - Cost Performance Index (ratio)</Name><ObjectId>9401</ObjectId>\
        <Type>CPI - Cost Performance Index (Ratio)</Type></ThresholdParameter>\
        <OverheadCode><Description>Vacation</Description><Name>VAC</Name><ObjectId>9402</ObjectId><SequenceNumber>1</SequenceNumber></OverheadCode>";
    let project_extra = format!(
        "<ProjectThreshold><DetailToMonitor>WBS</DetailToMonitor><IssuePriority>Normal</IssuePriority><LowerThreshold>-40</LowerThreshold>\
         <ObjectId>9403</ObjectId><ProjectObjectId>{project}</ProjectObjectId><Status>Enabled</Status>\
         <ThresholdParameterObjectId>9401</ThresholdParameterObjectId><WBSObjectId>{wbs_root}</WBSObjectId></ProjectThreshold>"
);
    let mut edited = text.clone();
    let at_root = edited.find("<Project>").unwrap();
    edited.insert_str(at_root, root_extra);
    let end = edited.rfind("</Project>").unwrap();
    edited.insert_str(end, &project_extra);
    let imported = xml_import::preview(edited.into_bytes(), ctx()).unwrap();
    let source = imported.document.source_xer.as_ref().unwrap();
    let form = xml_import::xer_form_of_source(source, &imported.document.input.project.data_date).unwrap().unwrap();
    let xer = XerDocument::parse(form.bytes.clone(), TextEncoding::parse(&form.encoding).unwrap()).unwrap();
    let cell = |table: &str, column: &str, id_column: &str, id: &str| {
        let t = xer.table(table).unwrap_or_else(|e| panic!("{table}: {e}"));
        let (c, i) = (t.field(column).unwrap(), t.field(id_column).unwrap());
        t.rows.iter().find(|r| r[i] == id).unwrap_or_else(|| panic!("{table} {id} missing"))[c].clone()
    };
    assert_eq!(cell("PROJTHRS", "status_code", "thresh_id", "9403"), "TS_Enable");
    assert_eq!(cell("PROJTHRS", "priority_type", "thresh_id", "9403"), "PT_Normal");
    assert_eq!(cell("PROJTHRS", "thresh_type", "thresh_id", "9403"), "TM_WBS");
    assert_eq!(cell("PROJTHRS", "lo_parm_value", "thresh_id", "9403"), "-40");
    assert_eq!(cell("THRSPARM", "thresh_parm_type", "thresh_parm_id", "9401"), "TH_Ratio");
    assert_eq!(cell("NONWORK", "nonwork_code", "nonwork_type_id", "9402"), "VAC");
    assert_eq!(cell("NONWORK", "nonwork_type", "nonwork_type_id", "9402"), "Vacation");
}
