//! ADMINISTRATION-015 part 3: SAM's currency dictionary in XER (CURRTYPE and UMEASURE), written and read.
//! Column order and value forms are the ones the 22.12 release wrote in the retained re-exports
//!. Compiled by the gate; run at the end of the whole build.
#[allow(dead_code)] mod reviewed_seed { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-support/reviewed_seed.rs")); }
use sam_commands::{Command, Session, currencies as cur, new_document};
use sam_domain::{
    costs::Money,
    currencies::{Appearance, Change, Currency, Dictionary, Saved, Unit},
    resource_details::{Edit, Record},
};
use sam_exchange::{TextEncoding, XerDocument, currency_import, project_export};
use serde_json::json;

fn unit(abbreviation: &str, name: &str) -> Unit {
    Unit { abbreviation: abbreviation.into(), name: name.into() }
}
/// CAD is the base; the third currency has its own Appearance to show that nothing is defaulted on the way.
fn dictionary(units: Vec<Unit>) -> Dictionary {
    let mut gbp = Currency::new("U.K.", "British Pound", "GBP", "0.501762");
    gbp.appearance = Appearance {
        decimal_symbol: ",".into(),
        decimal_places: 3,
        digit_grouping_symbol: ".".into(),
        positive_format: "1.1 $".into(),
        negative_format: "-1.1 $".into(),
    };
    Dictionary {
        base: "CAD".into(),
        currencies: vec![Currency::new("CAD", "Canadian Dollar", "C$", "1"), Currency::new("EUR", "EURO", "EUR", "0.739088"), gbp],
        units,
    }
}
fn project(material_unit: &str) -> Session {
    let mut s = Session::new(new_document("CURXER", "Currency XER", "2095-02-10 17:00").unwrap()).unwrap();
    reviewed_seed::run(&mut s, json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"Task","wbs":"ROOT","duration_hours":16}));
    reviewed_seed::run(&mut s, json!({"command":"add_resource","id":"M","name":"Sand","resource_type":"material"}));
    // Resource details are reviewed data: seeded through the desktop's Preview and Confirm.
    reviewed_seed::run(&mut s, serde_json::to_value(Command::EditResourceDetails {
        edit: Edit::Save {
            record: Record::Material {
                resource_id: "M".into(),
                base_unit: material_unit.into(),
                units: vec![],
                price_per_base_unit: Some(Money { currency: "CAD".into(), amount: "4".into() }),
            },
            replace: false,
        },
    })
.unwrap());
    s
}
fn table<'a>(xer: &'a XerDocument, name: &str) -> &'a sam_exchange::Table {
    xer.table(name).unwrap()
}
fn export(s: &Session, d: &Dictionary) -> Result<Vec<u8>, String> {
    project_export::export_with_dictionary(s.document(), "2095-02-10", &d.base, d).map(|e| e.bytes)
}

#[test]
fn the_dictionary_is_written_as_currtype_in_compat_columns_with_the_base_first() {
    let bytes = export(&project("m3"), &dictionary(vec![])).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(bytes, TextEncoding::Windows1252).unwrap();
    let t = table(&xer, "CURRTYPE");
    assert_eq!(
        t.fields.join(" "),
        "curr_id decimal_digit_cnt curr_symbol decimal_symbol digit_group_symbol pos_curr_fmt_type neg_curr_fmt_type curr_type curr_short_name group_digit_cnt base_exch_rate"
);
    let rows: Vec<String> = t.rows.iter().map(|r| r.join("|")).collect();
    assert_eq!(rows[0], "1|2|C$|.|,|#1.1|(#1.1)|Canadian Dollar|CAD|3|1");
    assert_eq!(rows[1], "2|2|EUR|.|,|#1.1|(#1.1)|EURO|EUR|3|0.739088");
    assert_eq!(rows[2], "3|3|GBP|,|.|1.1 #|-1.1 #|British Pound|U.K.|3|0.501762");
    // The resource's currency is the base row.
    let rsrc = table(&xer, "RSRC");
    assert_eq!(rsrc.rows[0][rsrc.field("curr_id").unwrap()], "1");
}

#[test]
fn an_empty_unit_list_keeps_the_units_the_materials_use_and_a_listed_unit_list_replaces_them() {
    let derived = export(&project("m3"), &dictionary(vec![])).unwrap();
    let (xer, _) = XerDocument::parse_as_compat_loads(derived, TextEncoding::Windows1252).unwrap();
    assert_eq!(table(&xer, "UMEASURE").rows.len(), 1);
    let listed = dictionary(vec![unit("kg", "Kilogram"), unit("M3", "Cubic metre"), unit("hr", "Hour")]);
    let (xer, _) = XerDocument::parse_as_compat_loads(export(&project("m3"), &listed).unwrap(), TextEncoding::Windows1252).unwrap();
    let u = table(&xer, "UMEASURE");
    assert_eq!(u.fields.join(" "), "unit_id seq_num unit_name unit_abbrev");
    let rows: Vec<String> = u.rows.iter().map(|r| r.join("|")).collect();
    assert_eq!(rows, ["1|1|Kilogram|kg", "2|2|Cubic metre|M3", "3|3|Hour|hr"]);
    // The material's unit_id is its place in the list (m3 matches M3 ignoring letter case).
    let rsrc = table(&xer, "RSRC");
    assert_eq!(rsrc.rows[0][rsrc.field("unit_id").unwrap()], "2");
}

#[test]
fn an_export_in_a_non_base_currency_or_with_an_unlisted_material_unit_is_refused() {
    let d = dictionary(vec![]);
    let e = project_export::export_with_dictionary(project("m3").document(), "2095-02-10", "EUR", &d).err().unwrap();
    assert!(e.contains("base currency CAD"), "{e}");
    let e = export(&project("sack"), &dictionary(vec![unit("kg", "Kilogram")])).unwrap_err();
    assert!(e.contains("sack") && e.contains("units of measure"), "{e}");
}

#[test]
fn what_is_written_reads_back_as_the_same_dictionary() {
    let d = dictionary(vec![unit("kg", "Kilogram"), unit("M3", "Cubic metre")]);
    let bytes = export(&project("M3"), &d).unwrap();
    let read = currency_import::dictionary_from_bytes(bytes, TextEncoding::Windows1252).unwrap();
    assert_eq!(read.dictionary, d);
}

const COMPAT_CURRTYPE: &str = "ERMHDR\t22.12\t2026-11-19\tProject\tadmin\tadmin\tPMDB\tProject Management\tCAD\r\n%T\tCURRTYPE\r\n\
%F\tcurr_id\tdecimal_digit_cnt\tcurr_symbol\tdecimal_symbol\tdigit_group_symbol\tpos_curr_fmt_type\tneg_curr_fmt_type\tcurr_type\tcurr_short_name\tgroup_digit_cnt\tbase_exch_rate\r\n\
%R\t1\t2\tC$\t.\t,\t#1.1\t(#1.1)\tCanadian Dollar\tCAD\t3\t1\r\n\
%R\t10\t2\t$\t.\t,\t#1.1\t(#1.1)\tArgentine Peso\tARS\t3\t3.077\r\n\
%R\t14\t2\tGBP\t.\t,\t#1.1\t(#1.1)\tBritish Pound\tU.K.\t3\t0.501762\r\n\
%T\tUMEASURE\r\n%F\tunit_id\tseq_num\tunit_name\tunit_abbrev\r\n%R\t7\t2\tCubic metre\tm3\r\n%R\t6\t1\tKilogram\tkg\r\n%E\r\n";

#[test]
fn compat_own_currtype_and_umeasure_are_read_in_compat_order() {
    let read = currency_import::dictionary_from_bytes(COMPAT_CURRTYPE.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap();
    let d = read.dictionary;
    assert_eq!(d.base, "CAD");
    assert_eq!(d.currencies.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["CAD", "ARS", "U.K."]);
    assert_eq!(d.currencies[1].exchange_rate, "3.077");
    assert_eq!(d.currencies[1].appearance, Appearance::default());
    // Units are in seq_num order, not file order.
    assert_eq!(d.units, vec![unit("kg", "Kilogram"), unit("m3", "Cubic metre")]);
}

#[test]
fn a_xer_that_names_no_single_base_or_a_format_sam_lacks_is_refused() {
    let two_bases = COMPAT_CURRTYPE.replace("3.077", "1");
    let e = currency_import::dictionary_from_bytes(two_bases.into_bytes(), TextEncoding::Windows1252).unwrap_err();
    assert!(e.contains("Several currencies") && e.contains("CAD") && e.contains("ARS"), "{e}");
    let no_base = COMPAT_CURRTYPE.replacen("\t3\t1\r\n", "\t3\t2\r\n", 1);
    assert!(currency_import::dictionary_from_bytes(no_base.into_bytes(), TextEncoding::Windows1252).unwrap_err().contains("exchange rate 1"));
    let odd_format = COMPAT_CURRTYPE.replacen("(#1.1)", "<#1.1>", 1);
    let e = currency_import::dictionary_from_bytes(odd_format.into_bytes(), TextEncoding::Windows1252).unwrap_err();
    assert!(e.contains("negative currency format"), "{e}");
    // A file with tables but no CURRTYPE (a file with no table at all is refused by the XER parser first).
    let no_table = "ERMHDR\t22.12\t2026-11-19\tProject\tadmin\tadmin\tPMDB\tProject Management\tCAD\r\n%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%E\r\n";
    assert!(currency_import::dictionary_from_bytes(no_table.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap_err().contains("CURRTYPE"));
}

#[test]
fn reading_an_xer_makes_a_reviewed_change_against_the_saved_revision_and_saves_nothing() {
    let saved = Saved { revision: 4, dictionary: dictionary(vec![]) };
    let (request, notes) = cur::request_from_xer(&saved, COMPAT_CURRTYPE.as_bytes().to_vec(), TextEncoding::Windows1252).unwrap();
    assert_eq!(request.change.expected_revision, 4);
    let _: &Change = &request.change;
    assert!(notes[0].contains("3 currencies") && notes[0].contains("base CAD"), "{notes:?}");
    let preview = cur::preview_against(&saved, &request).unwrap();
    assert!(!preview.lines.is_empty(), "the XER differs from the saved dictionary, so Preview names changes");
    assert_eq!(preview.before, saved);
    assert_eq!(preview.after.revision, 5);
}
