use sam_exchange::{
    TextEncoding, XerDocument,
    resource_import::{self, Cell, DecimalText},
};

const ORIGINAL: &[u8] = include_bytes!("../../../tests/fixtures/resources/inspection.xer");

fn parse(text: &str) -> XerDocument {
    XerDocument::parse(text.as_bytes().to_vec(), TextEncoding::Utf8).unwrap()
}

#[test]
fn exact_values_unknown_fields_and_original_bytes_survive_inspection() {
    let xer = XerDocument::parse(ORIGINAL.to_vec(), TextEncoding::Utf8).unwrap();
    let result = resource_import::project(&xer);
    assert!(!result.has_errors(), "{:?}", result.diagnostics);
    assert_eq!(
        (
            result.resources.len(),
            result.rates.len(),
            result.assignments.len()
),
        (2, 3, 2)
);
    assert_eq!(result.resources[0].rsrc_id, Cell::Value("001".into()));
    assert_eq!(
        result.resources[0].rsrc_name,
        Cell::Value("Équipe originale".into())
);
    assert_eq!(
        result.resources[0].rsrc_type,
        Cell::Value("UNVERIFIED_KIND".into())
);
    assert_eq!(
        result.rates[0].cost_per_qty,
        Cell::Value(DecimalText::parse("+000123.450000000000000000000000001").unwrap())
);
    assert_eq!(result.rates[1].cost_per_qty.as_decimal(), Some("-0.0000"));
    assert_eq!(
        result.rates[2].cost_per_qty.as_decimal(),
        Some("99999999999999999999999999999999999999.01")
);
    assert_eq!(
        result.assignments[0].target_qty.as_decimal(),
        Some("0.125000")
);
    assert_eq!(
        result.resources[0].unknown_columns["future_decimal"],
        "7.00000000000000000001"
);
    assert_eq!(result.resources[1].unknown_columns["future_decimal"], "");
    assert_eq!(
        result.assignments[0].unknown_columns["future_assignment"],
        "literal:??"
);
    assert_eq!(result.unprojected_tables["FUTURE_TABLE"], 1);
    assert!(
        result.diagnostics.iter().any(
            |d| d.code == "unprojected_column" && d.column.as_deref() == Some("future_decimal")
)
);
    assert_eq!(xer.original_bytes(), ORIGINAL);
    assert_eq!(result.source_sha256, sam_domain::sha256(ORIGINAL));
    let json = serde_json::to_value(&result).unwrap();
    assert_eq!(
        json["rates"][0]["cost_per_qty"]["value"],
        "+000123.450000000000000000000000001"
);
    assert!(result.warning.contains("No cost calculation"));
}

trait DecimalCell {
    fn as_decimal(&self) -> Option<&str>;
}
impl DecimalCell for Cell<DecimalText> {
    fn as_decimal(&self) -> Option<&str> {
        match self {
            Cell::Value(value) => Some(value.as_str()),
            _ => None,
        }
    }
}

#[test]
fn missing_blank_and_malformed_numbers_are_distinct_and_never_zeroed() {
    let xer = parse(
        "ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\tdef_qty_per_hr\tot_factor\n%R\t1\t\t1e3\n%T\tRSRCRATE\n%F\trsrc_rate_id\trsrc_id\tcost_per_qty\n%R\tA\t1\tNaN\n%E\n",
);
    let result = resource_import::project(&xer);
    assert_eq!(result.resources[0].def_qty_per_hr, Cell::Empty);
    assert_eq!(result.resources[0].ot_factor, Cell::Invalid("1e3".into()));
    assert_eq!(result.rates[0].cost_per_qty, Cell::Invalid("NaN".into()));
    assert_eq!(result.rates[0].cost_per_qty2, Cell::Missing);
    assert_eq!(
        result
.diagnostics
.iter()
.filter(|d| d.code == "invalid_decimal")
.count(),
        2
);
    assert!(result.has_errors());
    for raw in [
        " 1", "1 ", "1e3", ".1", "1.", "1.2.3", "NaN", "inf", "--2", "", "+", "١٢",
    ] {
        assert!(DecimalText::parse(raw).is_err(), "{raw}");
    }
    for raw in [
        "0",
        "-0",
        "+01",
        "1.0",
        "-000.001",
        "123456789012345678901234567890.001",
    ] {
        assert_eq!(DecimalText::parse(raw).unwrap().as_str(), raw);
    }
}

#[test]
fn duplicate_ids_dangling_links_and_project_mismatch_do_not_drop_rows() {
    let xer = parse(
        "ERMHDR\t22.12\n%T\tPROJECT\n%F\tproj_id\n%R\tP\n%R\tQ\n%T\tTASK\n%F\ttask_id\tproj_id\n%R\tT\tQ\n%T\tRSRC\n%F\trsrc_id\n%R\tR\n%R\tR\n%T\tRSRCRATE\n%F\trsrc_rate_id\trsrc_id\n%R\tRATE\tNOPE\n%R\tRATE\tR\n%T\tTASKRSRC\n%F\ttaskrsrc_id\tproj_id\ttask_id\trsrc_id\n%R\tA\tP\tT\tR\n%R\tA\tP\tMISSING\tR\n%E\n",
);
    let result = resource_import::project(&xer);
    assert_eq!(
        (
            result.resources.len(),
            result.rates.len(),
            result.assignments.len()
),
        (2, 2, 2)
);
    for code in [
        "duplicate_identity",
        "dangling_reference",
        "ambiguous_reference",
        "assignment_project_mismatch",
    ] {
        assert!(result.diagnostics.iter().any(|d| d.code == code), "{code}");
    }
    assert_eq!(
        result
.diagnostics
.iter()
.filter(|d| d.code == "duplicate_identity")
.count(),
        3
);
    assert!(result.has_errors());
}

#[test]
fn unavailable_reference_context_is_not_a_false_dangling_id() {
    let xer = parse("ERMHDR\t22.12\n%T\tRSRCRATE\n%F\trsrc_rate_id\trsrc_id\n%R\tA\tR\n%E\n");
    let result = resource_import::project(&xer);
    assert!(!result.has_errors());
    assert_eq!(result.diagnostics[0].code, "reference_table_absent");
    let xer = parse(
        "ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_id\n%T\tRSRCRATE\n%F\trsrc_rate_id\trsrc_id\n%R\tA\tR\n%E\n",
);
    let result = resource_import::project(&xer);
    assert!(result.has_errors());
    assert_eq!(result.diagnostics[0].code, "dangling_reference");
}

#[test]
fn missing_schema_blank_identity_and_role_only_assignment_are_explicit() {
    let xer = parse(
        "ERMHDR\t22.12\n%T\tRSRC\n%F\trsrc_name\n%T\tTASKRSRC\n%F\ttaskrsrc_id\tproj_id\ttask_id\trole_id\n%R\t\tP\tT\tROLE\n%E\n",
);
    let result = resource_import::project(&xer);
    assert!(
        result
.diagnostics
.iter()
.any(|d| d.code == "missing_column" && d.table == "RSRC")
);
    assert!(
        result
.diagnostics
.iter()
.any(|d| d.code == "empty_identity" && d.row == Some(1))
);
    assert!(
        !result
.diagnostics
.iter()
.any(|d| d.code == "assignment_target_unspecified")
);
    assert_eq!(result.assignments[0].rsrc_id, Cell::Missing);
    assert_eq!(result.assignments[0].role_id, Cell::Value("ROLE".into()));
}

#[test]
fn resource_free_source_and_unknown_version_remain_readable() {
    let raw = include_bytes!("../../../tests/fixtures/synthetic/original.xer");
    let xer = XerDocument::parse(raw.to_vec(), TextEncoding::Utf8).unwrap();
    let result = resource_import::project(&xer);
    assert!(
        result.resources.is_empty() && result.rates.is_empty() && result.assignments.is_empty()
);
    assert!(!result.has_errors());
    assert_eq!(xer.original_bytes(), raw);
    let xer = parse("ERMHDR\t99.99\n%T\tRSRC\n%F\trsrc_id\n%R\t1\n%E\n");
    let result = resource_import::project(&xer);
    assert_eq!(result.resources.len(), 1);
    assert!(
        result
.diagnostics
.iter()
.any(|d| d.code == "unverified_version")
);
}

#[test]
fn windows1252_and_crlf_are_preserved_without_text_loss() {
    let raw = b"ERMHDR\t22.12\r\n%T\tRSRC\r\n%F\trsrc_id\trsrc_name\tfuture\r\n%R\t1\tCaf\xe9\t\r\n%E\r\n";
    let xer = XerDocument::parse(raw.to_vec(), TextEncoding::Windows1252).unwrap();
    let result = resource_import::project(&xer);
    assert_eq!(result.resources[0].rsrc_name, Cell::Value("Café".into()));
    assert_eq!(result.resources[0].unknown_columns["future"], "");
    assert_eq!(xer.original_bytes(), raw);
}
