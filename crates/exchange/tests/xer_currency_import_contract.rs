//! import exactly as expected). A file whose base currency is not the database's has every money value divided by the
//! database's rate for the file's base currency, kept to 4 decimals (rounded half up), and the reading then names the
//! database's base; evidence in crates/exchange/src/xer_currency_import.rs. Written at the end of the build, run with the
//! end tests.
use sam_exchange::{TextEncoding, XerDocument, project_import::{GlobalData, with_global_data}};

/// A one-assignment file whose base currency is `base` (header and rate-1 row), with a resource rate, an expense, the
/// project's default price, WBS money and two user fields (one cost-type, one plain number).
fn file(version: &str, base: &str, other_rate: &str) -> Vec<u8> {
    let other = if base == "USD" { "CAD" } else { "USD" };
    format!(
        "ERMHDR\t{version}\t2026-11-23\tProject\tadmin\tSAM\tdbxDatabaseNoName\tProject Management\t{base}\r\n\
%T\tCURRTYPE\r\n\
%F\tcurr_id\tdecimal_digit_cnt\tcurr_symbol\tdecimal_symbol\tdigit_group_symbol\tpos_curr_fmt_type\tneg_curr_fmt_type\tcurr_type\tcurr_short_name\tgroup_digit_cnt\tbase_exch_rate\r\n\
%R\t1\t2\t$\t.\t,\t#1.1\t(#1.1)\tBase\t{base}\t3\t1\r\n\
%R\t2\t2\t$\t.\t,\t#1.1\t(#1.1)\tOther\t{other}\t3\t{other_rate}\r\n\
%R\t3\t2\tE\t.\t,\t#1.1\t(#1.1)\tEuro\tEUR\t3\t0.68\r\n\
%T\tUDFTYPE\r\n\
%F\tudf_type_id\ttable_name\tudf_type_name\tudf_type_label\tlogical_data_type\r\n\
%R\t800\tTASK\tuser_field_800\tCost UDF\tFT_MONEY\r\n\
%R\t801\tTASK\tuser_field_801\tNumber UDF\tFT_FLOAT_2_DECIMALS\r\n\
%T\tPROJECT\r\n\
%F\tproj_id\tproj_short_name\tdef_cost_per_qty\r\n\
%R\t1\tFX\t50.2500\r\n\
%T\tPROJWBS\r\n\
%F\twbs_id\tproj_id\tproj_node_flag\twbs_short_name\torig_cost\tindep_remain_total_cost\r\n\
%R\t200\t1\tY\tFX\t20000\t3500.5\r\n\
%T\tRSRCRATE\r\n\
%F\trsrc_rate_id\trsrc_id\tcost_per_qty\tcost_per_qty2\tstart_date\r\n\
%R\t70\t5\t80\t81.5\t\r\n\
%T\tTASKRSRC\r\n\
%F\ttaskrsrc_id\ttask_id\tproj_id\trsrc_id\tcost_per_qty\ttarget_cost\tact_reg_cost\tact_ot_cost\tremain_cost\tact_this_per_cost\r\n\
%R\t1\t10\t1\t5\t80.0000\t252439.0700\t0.0000\t0\t757317.2100\t\r\n\
%T\tPROJCOST\r\n\
%F\tcost_item_id\ttask_id\tproj_id\tcost_name\ttarget_cost\tact_cost\tremain_cost\tcost_per_qty\ttarget_qty\r\n\
%R\t90\t10\t1\tPermit\t150.00\t0\t150.00\t150\t1\r\n\
%T\tUDFVALUE\r\n\
%F\tudf_type_id\tfk_id\tproj_id\tudf_number\r\n\
%R\t800\t10\t1\t4321.5\r\n\
%R\t801\t10\t1\t4321.5\r\n\
%E\r\n"
)
.into_bytes()
}

fn read(raw: Vec<u8>) -> (XerDocument, Vec<String>) {
    XerDocument::parse_as_compat_loads(raw, TextEncoding::Windows1252).expect("the file reads")
}

fn cell(doc: &XerDocument, table: &str, row: usize, field: &str) -> String {
    let t = doc.table(table).expect("table");
    t.rows[row][t.field(field).expect("field")].clone()
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_owned(), b.to_owned())
}

/// The reading written back as an XER file (what a working source of a multi-project file holds).
fn written(doc: &XerDocument) -> Vec<u8> {
    let mut text = doc.header.join("\t") + "\r\n";
    for t in &doc.tables {
        text += &format!("%T\t{}\r\n%F\t{}\r\n", t.name, t.fields.join("\t"));
        for row in &t.rows {
            text += &format!("%R\t{}\r\n", row.join("\t"));
        }
    }
    (text + "%E\r\n").into_bytes()
}

#[test]
fn a_cad_file_read_into_the_new_usd_database_has_its_money_divided_by_the_databases_cad_rate() {
    // The new USD database's CAD row has 1.10573 (database_seed); the file's own USD rate (0.75) is not used.
    let (doc, notes) = with_global_data(&GlobalData::compat_new_database(), || read(file("25.12", "CAD", "0.75")));
    assert_eq!(cell(&doc, "TASKRSRC", 0, "target_cost"), "228300.8239");
    assert_eq!(cell(&doc, "TASKRSRC", 0, "remain_cost"), "684902.4717");
    assert_eq!(cell(&doc, "TASKRSRC", 0, "cost_per_qty"), "72.3504");
    // A zero and a blank stay as the file writes them.
    assert_eq!((cell(&doc, "TASKRSRC", 0, "act_reg_cost"), cell(&doc, "TASKRSRC", 0, "act_ot_cost")), pair("0.0000", "0"));
    assert_eq!(cell(&doc, "TASKRSRC", 0, "act_this_per_cost"), "");
    // Every other money column of the standard XER (checked against the expected result by the FXC capture).
    assert_eq!(cell(&doc, "PROJECT", 0, "def_cost_per_qty"), "45.4451");
    assert_eq!((cell(&doc, "PROJWBS", 0, "orig_cost"), cell(&doc, "PROJWBS", 0, "indep_remain_total_cost")), pair("18087.5982", "3165.7819"));
    assert_eq!((cell(&doc, "RSRCRATE", 0, "cost_per_qty"), cell(&doc, "RSRCRATE", 0, "cost_per_qty2")), pair("72.3504", "73.7070"));
    assert_eq!((cell(&doc, "PROJCOST", 0, "target_cost"), cell(&doc, "PROJCOST", 0, "remain_cost")), pair("135.6570", "135.6570"));
    assert_eq!((cell(&doc, "PROJCOST", 0, "cost_per_qty"), cell(&doc, "PROJCOST", 0, "act_cost")), pair("135.6570", "0"));
    // Quantities are not money.
    assert_eq!(cell(&doc, "PROJCOST", 0, "target_qty"), "1");
    // A cost-type user field stays as the file has it (the 25.12 release, fxc-05: 4321.5, 99.99 and 7777.77 unchanged).
    assert_eq!(cell(&doc, "UDFVALUE", 0, "udf_number"), "4321.5");
    // The reading names the database's base: the header, and each currency at the database's rate (EUR, which the
    // database holds at 0.739088).
    assert_eq!(doc.header[8], "USD");
    let rates: Vec<(String, String)> = (0..3).map(|n| (cell(&doc, "CURRTYPE", n, "curr_short_name"), cell(&doc, "CURRTYPE", n, "base_exch_rate"))).collect();
    assert_eq!(rates, [pair("CAD", "1.10573"), pair("USD", "1"), pair("EUR", "0.739088")]);
    assert!(notes.iter().any(|n| n.contains("converted from the file's base currency CAD") && n.contains("1.10573")), "{notes:?}");
}

#[test]
fn a_converted_reading_written_back_reads_unconverted() {
    // A project of a multi-project file is written from the converted reading and read again: never divided twice.
    with_global_data(&GlobalData::compat_new_database(), || {
        let (doc, _) = read(file("25.12", "CAD", "0.75"));
        let (again, notes) = read(written(&doc));
        assert_eq!(cell(&again, "TASKRSRC", 0, "target_cost"), "228300.8239");
        assert!(!notes.iter().any(|n| n.contains("converted")), "{notes:?}");
    });
}

#[test]
fn nothing_is_converted_for_the_databases_own_base_without_a_database_or_on_compat_22_12_rules() {
    let unchanged = |doc: &XerDocument| cell(doc, "TASKRSRC", 0, "target_cost") == "252439.0700" && cell(doc, "RSRCRATE", 0, "cost_per_qty") == "80";
    let (doc, notes) = with_global_data(&GlobalData::compat_new_database(), || read(file("25.12", "USD", "1.10573")));
    assert!(unchanged(&doc) && !notes.iter().any(|n| n.contains("converted")), "{notes:?}");
    // tfR2: since reviewfix F16-5 a read with no database in scope follows the standard new database, as the import did (it used to
    // keep the money untouched), so the two reads agree.
    let (doc, _) = read(file("25.12", "CAD", "0.75"));
    let (with, _) = with_global_data(&GlobalData::compat_new_database(), || read(file("25.12", "CAD", "0.75")));
    assert_eq!(cell(&doc, "TASKRSRC", 0, "target_cost"), cell(&with, "TASKRSRC", 0, "target_cost"), "no database");
    assert_eq!(cell(&doc, "RSRCRATE", 0, "cost_per_qty"), cell(&with, "RSRCRATE", 0, "cost_per_qty"), "no database");
    assert_eq!(doc.header[8], with.header[8], "no database");
    // A 22.12 stamp follows the 22.12 release's rules, where the conversion is not captured.
    let (doc, _) = with_global_data(&GlobalData::compat_new_database(), || read(file("22.12", "CAD", "0.75")));
    assert!(unchanged(&doc), "22.12");
}

#[test]
fn a_base_currency_the_database_lacks_keeps_the_files_money_with_a_note() {
    let (doc, notes) = with_global_data(&GlobalData::compat_new_database(), || read(file("25.12", "XYZ", "0.75")));
    assert_eq!(cell(&doc, "TASKRSRC", 0, "target_cost"), "252439.0700");
    assert_eq!(doc.header[8], "XYZ");
    assert!(notes.iter().any(|n| n.contains("XYZ is not a currency of the database")), "{notes:?}");
}

#[test]
fn a_file_with_two_rate_one_rows_follows_its_header() {
    // Public files (coverage pub-compat-viewer-terminal-building-airport, header EGP; pub-xer-checker-expressway-project,
    // header OMR) carry a USD row at rate 1 beside their own base; the 25.12 release and 22.12 kept their money.
    let (doc, notes) = with_global_data(&GlobalData::compat_new_database(), || read(file("25.12", "OMR", "1")));
    assert_eq!(cell(&doc, "TASKRSRC", 0, "target_cost"), "252439.0700");
    assert!(notes.iter().any(|n| n.contains("OMR is not a currency of the database")), "{notes:?}");
}
