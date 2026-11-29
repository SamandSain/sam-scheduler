use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}
fn reject(s: &mut Session, v: Value) {
    let before = json!(s.state());
    if let Ok(c) = serde_json::from_value(v) {
        assert!(s.execute(c).is_err());
    }
    assert_eq!(json!(s.state()), before);
}
fn value(v: Value, replace: bool) -> Value {
    json!({"command":"set_activity_field_number","activity_id":"A","field_id":"COUNT","number":v,"replace":replace})
}
fn setup() -> Session {
    let mut s =
        Session::new(new_document("DEV-NUMBER", "Numbers", "2196-03-05 08:00").unwrap()).unwrap();
    apply(
        &mut s,
        json!({"command":"upsert_activity","previous_id":null,"id":"A","name":"A","wbs":"ROOT","duration_hours":8}),
);
    apply(
        &mut s,
        json!({"command":"save_activity_number_field","id":"COUNT","name":"Count","replace":false}),
);
    s.schedule().unwrap();
    s
}
#[test]
fn number_exact_grammar_and_native_validation() {
    let mut s = setup();
    for (i, n) in [
        "0.00",
        "-0.01",
        "90071992547409.93",
        "-92233720368547758.08",
        "92233720368547758.07",
    ]
.iter()
.enumerate()
    {
        apply(&mut s, value(json!(n), i > 0));
        assert_eq!(s.document().activity_udf_values[0]["number"], *n);
    }
    for v in [
        json!(""),
        json!("+1"),
        json!("-0"),
        json!("01"),
        json!("-01"),
        json!(" 1"),
        json!("1 "),
        json!("1.0"),
        json!("1"),
        json!("1.000"),
        json!("-0.00"),
        json!("01.00"),
        json!("+1.00"),
        json!("1,00"),
        json!(".01"),
        json!("1."),
        json!("0.0\u{FF11}"),
        json!("1e3"),
        json!("١"),
        json!("92233720368547758.08"),
        json!("-92233720368547758.09"),
        json!(0),
        json!(1.0),
        json!(null),
        json!({"1":null}),
    ] {
        reject(&mut s, value(v.clone(), true));
        let mut d = s.document().clone();
        d.activity_udf_values[0]["number"] = v;
        assert!(Session::new(d).is_err());
    }
    let mut d = s.document().clone();
    d.activity_udf_values[0]["extra"] = json!(1);
    assert!(Session::new(d).is_err());
    let mut d = s.document().clone();
    d.activity_udf_definitions[0]["data_type"] = json!({"number":null});
    assert!(Session::new(d).is_err());
    let mut d = s.document().clone();
    d.activity_udf_values[0]["kind"] = json!({"sam_activity_udf_number_v1":null});
    let raw = json!(&d);
    let mut opaque = Session::new(d).unwrap();
    reject(&mut opaque, value(json!("2.00"), true));
    assert_eq!(json!(opaque.document()), raw);
    assert!(sam_commands::activity_custom_fields(opaque.document()).is_err());
}
#[test]
fn number_state_history_and_typed_guards() {
    let mut s = setup();
    apply(
        &mut s,
        json!({"command":"save_activity_text_field","id":"TEXT","name":"Text","replace":false}),
);
    apply(
        &mut s,
        json!({"command":"set_activity_field_text","activity_id":"A","field_id":"TEXT","text":"  人  ","replace":false}),
);
    apply(
        &mut s,
        json!({"command":"save_activity_indicator_field","id":"COLOR","name":"Color","replace":false}),
);
    apply(
        &mut s,
        json!({"command":"set_activity_field_indicator","activity_id":"A","field_id":"COLOR","color":"green","replace":false}),
);
    let path = std::env::temp_dir().join(format!(
        "number-{}-{}.db",
        std::process::id(),
        std::time::SystemTime::now()
.duration_since(std::time::UNIX_EPOCH)
.unwrap()
.as_nanos()
));
    let mut w = sam_storage::Workspace::create(&path).unwrap();
    s.save(&mut w).unwrap();
    let base = s.capture_baseline("Before number").unwrap();
    s.save(&mut w).unwrap();
    let before = json!(s.state());
    let rev = s.revision();
    let bytes = w.revision_payload("DEV-NUMBER", rev).unwrap();
    apply(&mut s, value(json!("0.00"), false));
    let assigned = json!(s.state());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    assert_eq!(json!(s.state()), assigned);
    for c in [
        value(json!("1.00"), false),
        json!({"command":"save_activity_text_field","id":"COUNT","name":"Count","replace":true}),
        json!({"command":"save_activity_number_field","id":"TEXT","name":"Text","replace":true}),
        json!({"command":"set_activity_field_text","activity_id":"A","field_id":"COUNT","text":"1","replace":true}),
        json!({"command":"clear_activity_field_text","activity_id":"A","field_id":"COUNT"}),
        json!({"command":"clear_activity_field_number","activity_id":"A","field_id":"COLOR"}),
        json!({"command":"remove_activity_number_field","id":"COUNT"}),
        json!({"command":"remove_activity_indicator_field","id":"COUNT"}),
        json!({"command":"delete_activity","id":"A"}),
    ] {
        reject(&mut s, c);
    }
    assert_eq!(json!(s.document().input), before["document"]["input"]);
    assert_eq!(json!(s.state().calculation), before["calculation"]);
    assert_eq!(
        json!(s.state().baselines[&base]),
        before["baselines"][&base]
);
    assert_eq!(
        s.document().activity_udf_values[..2],
        before["document"]["activity_udf_values"]
.as_array()
.unwrap()[..]
);
    s.save(&mut w).unwrap();
    let mut stale = Session::open(&w, "DEV-NUMBER").unwrap();
    apply(&mut s, value(json!("-2.00"), true));
    s.save(&mut w).unwrap();
    apply(&mut stale, value(json!("3.00"), true));
    assert!(stale.save(&mut w).is_err());
    assert_eq!(w.revision_payload("DEV-NUMBER", rev).unwrap(), bytes);
    assert_eq!(
        json!(Session::open(&w, "DEV-NUMBER").unwrap().document()),
        json!(s.document())
);
    apply(
        &mut s,
        json!({"command":"clear_activity_field_number","activity_id":"A","field_id":"COUNT"}),
);
    apply(
        &mut s,
        json!({"command":"remove_activity_number_field","id":"COUNT"}),
);
    assert_eq!(s.document().activity_udf_values.len(), 2);
}
