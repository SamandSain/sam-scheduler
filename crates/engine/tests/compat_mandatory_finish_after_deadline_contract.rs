use sam_domain::schedule::{ProjectSnapshot, ScheduleSettings};

#[test]
fn mandatory_start_whose_finish_exceeds_deadline_uses_deadline_for_late_dates() {
    let v: serde_json::Value = serde_json::from_str(include_str!("fixtures/compat_mandatory_finish_after_deadline.json")).unwrap();
    let p: ProjectSnapshot = serde_json::from_value(v["input"].clone()).unwrap();
    let s: ScheduleSettings = serde_json::from_value(v["settings"].clone()).unwrap();
    let out = sam_engine::compat::calculate(&p, &s).unwrap();
    for (id, start, finish) in [("A1170", "2027-06-28 08:00", "2027-07-02 17:00"), ("A1130", "2027-06-26 12:00", "2027-06-27 18:00")] {
        let a=out.iter().find(|a| a.key.activity==id).unwrap();
        assert_eq!(a.values["late_start_date"],start,"{id} start");
        assert_eq!(a.values["late_end_date"],finish,"{id} finish");
    }
}
