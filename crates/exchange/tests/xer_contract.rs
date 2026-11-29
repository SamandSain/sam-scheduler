use sam_exchange::{TextEncoding, XerDocument};
fn parse(s: &str) -> Result<XerDocument, String> {
    XerDocument::parse(s.as_bytes().to_vec(), TextEncoding::Utf8)
}

#[test]
fn preserves_unknown_records_empty_cells_and_exact_line_endings() {
    let raw = b"ERMHDR\t22.12\r\n%T\tFUTURE\r\n%F\tid\tvalue\r\n%R\t1\t\r\n%E\r\n";
    let doc = XerDocument::parse(raw.to_vec(), TextEncoding::Utf8).unwrap();
    assert_eq!(doc.original_bytes(), raw);
    assert_eq!(doc.tables[0].rows[0][1], "");
    assert_eq!(doc.inspect().opaque_tables, vec!["FUTURE"]);
}
#[test]
fn refuses_truncation_ragged_rows_duplicate_headers_and_trailing_records() {
    for s in [
        "",
        "ERMHDR\t22.12\n%T\tTASK\n%F\tid\n",
        "ERMHDR\t22.12\n%T\tTASK\n%F\tid\tx\n%R\t1\n%E",
        "ERMHDR\t22.12\n%T\tTASK\n%F\tid\tid\n%E",
        "ERMHDR\t22.12\n%T\tTASK\n%F\tid\n%E\n%R\t1",
        "ERMHDR\t22.12\n%T\tTASK\n%E",
    ] {
        assert!(parse(s).is_err(), "{s}");
    }
}
#[test]
fn encoding_is_explicit_and_never_lossy() {
    let raw = b"ERMHDR\t22.12\n%T\tUNKNOWN\n%F\tname\n%R\tCaf\xe9\n%E".to_vec();
    assert!(XerDocument::parse(raw.clone(), TextEncoding::Utf8).is_err());
    let doc = XerDocument::parse(raw.clone(), TextEncoding::Windows1252).unwrap();
    assert_eq!(doc.tables[0].rows[0][0], "Café");
    assert_eq!(doc.original_bytes(), raw);
}
#[test]
fn never_projects_missing_result_fields_as_empty_values() {
    let doc = parse("ERMHDR\t22.12\n%T\tPROJECT\n%F\tproj_id\tproj_short_name\n%R\t1\tP\n%T\tTASK\n%F\tproj_id\ttask_code\n%R\t1\tA\n%E").unwrap();
    assert!(
        doc.task_results(b"input", b"settings", "22.12.0.45756")
.unwrap_err()
.contains("early_start_date")
);
}
