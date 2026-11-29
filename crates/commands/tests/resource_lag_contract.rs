use chrono::{Datelike, NaiveDate, TimeDelta, Timelike};
use sam_commands::{Session, new_document};
use serde_json::{Value, json};

fn apply(s: &mut Session, v: Value) {
    let mut v = v;
    if v["command"] == "link" { v["command"] = json!("add_relationship"); v["relationship_type"] = json!("FS"); v["lag_hours"] = json!(0); }
    if v["command"] == "upsert_activity" { v["command"] = json!("upsert_activity_precise"); }
    if v["command"] == "set_relationship_lag" {
        let relationship = s.document().input.relationships.iter().find(|r| r.predecessor == v["predecessor"].as_str().unwrap() && r.successor == v["successor"].as_str().unwrap()).unwrap();
        v["relationship_type"] = json!(relationship.relationship_type); v["command"] = json!("set_relationship");
    }
    let current = sam_commands::lan::ProjectRevision { revision:s.revision(), state:s.state().clone() };
    if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::resource_network::stage(current, &sam_commands::resource_network::Request { expected_revision:s.revision(), changes:vec![change], schedule:false }).unwrap();
    } else if let Ok(change) = serde_json::from_value(v.clone()) {
        *s = sam_commands::activity_network::stage(current, &sam_commands::activity_network::Request { expected_revision:s.revision(), changes:vec![change], schedule:false }).unwrap();
    } else { s.execute(serde_json::from_value(v).unwrap()).unwrap(); }
}
fn origin() -> chrono::NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 11, 9)
.unwrap()
.and_hms_opt(0, 0, 0)
.unwrap()
}
fn fmt(h: i64) -> String {
    (origin() + TimeDelta::hours(h))
.format("%Y-%m-%d %H:%M")
.to_string()
}
fn slots(shifts: &[(u32, u32)], closed: bool) -> Vec<i64> {
    (-24 * 10..24 * 40)
.filter(|h| {
            let t = origin() + TimeDelta::hours(*h);
            t.weekday().number_from_monday() <= 5
                && !(closed && t.date() == origin().date() + TimeDelta::days(1))
                && shifts.iter().any(|(a, b)| *a <= t.hour() && t.hour() < *b)
        })
.collect()
}
fn shift(ss: &[i64], t: i64, lag: i64) -> i64 {
    match lag.cmp(&0) {
        std::cmp::Ordering::Equal => t,
        std::cmp::Ordering::Greater => {
            ss.iter()
.copied()
.filter(|v| *v >= t)
.nth(lag as usize - 1)
.unwrap()
                + 1
        }
        std::cmp::Ordering::Less => ss
.iter()
.copied()
.rev()
.filter(|v| *v < t)
.nth((-lag) as usize - 1)
.unwrap(),
    }
}
fn forward(ss: &[i64], release: i64, n: usize) -> (i64, i64) {
    let v: Vec<_> = ss
.iter()
.copied()
.filter(|t| *t >= release)
.take(n)
.collect();
    (v[0], v[n - 1] + 1)
}
fn envelope(rows: &[(i64, i64)]) -> (i64, i64) {
    (
        rows.iter().map(|w| w.0).min().unwrap(),
        rows.iter().map(|w| w.1).max().unwrap(),
)
}
// Enumerate actual contiguous working-slot windows for each resource separately.
// This database neither negates lag nor searches a civil cap like the engine.
fn latest(ss: &[i64], n: usize, cap: i64, lag_cal: &[i64], edges: &[(i64, i64)]) -> (i64, i64) {
    ss.windows(n)
.filter_map(|w| {
            let start = w[0];
            let finish = w[n - 1] + 1;
            (start >= 8
                && finish <= cap
                && edges.iter().all(|(s, l)| shift(lag_cal, finish, *l) <= *s))
.then_some((start, finish))
        })
.next_back()
.unwrap()
}
fn build(shifts: &[(u32, u32)], closed: bool, lag: i64) -> Session {
    let mut s = Session::new(new_document("RL", "Resource lag", &fmt(8)).unwrap()).unwrap();
    let mut cal = s.document().input.calendar.clone();
    cal.work_intervals = shifts
.iter()
.map(|(a, b)| [format!("{a:02}:00"), format!("{b:02}:00")])
.collect();
    if closed {
        cal.exceptions =
            vec![json!({"kind":"sam_dated_override_v1","date":"2026-11-10","work_intervals":[]})];
    }
    let mut d = s.document().clone();
    d.input.calendar = cal.clone();
    s = Session::new(d).unwrap();
    for id in ["A", "B", "Z"] {
        apply(
            &mut s,
            json!({"command":"upsert_activity","previous_id":null,"id":id,"name":id,"wbs":"ROOT","duration_hours":if id=="Z" {24} else {3}}),
);
    }
    for (id, a, b, units) in [("AM", 8, 11, "2"), ("PM", 18, 22, "5")] {
        let mut c = cal.clone();
        c.id = id.into();
        c.exceptions.clear();
        c.work_intervals = vec![[format!("{a:02}:00"), format!("{b:02}:00")]];
        for v in [
            json!({"command":"add_calendar","calendar":c}),
            json!({"command":"add_resource","id":id,"name":id,"resource_type":"labor"}),
            json!({"command":"assign_resource_calendar","resource_id":id,"calendar_id":id}),
            json!({"command":"add_resource_assignment","activity_id":"A","resource_id":id,"planned_units_hours":units,"remaining_units_hours":units}),
        ] {
            apply(&mut s, v);
        }
    }
    // The duration type is set before the rates: under the standard table (B05) a Units/Time edit on
    // Fixed Duration & Units recalculates Units, on Fixed Units/Time it recalculates Duration.
    apply(
        &mut s,
        json!({"command":"set_activity_work_type","activity_id":"A","activity_type":"resource_dependent","duration_type":"fixed_units_per_time"}),
);
    for id in s.document().input.activities.iter().find(|a| a.id == "A").unwrap().resources.iter()
.filter_map(|r| r["resource_id"].as_str().map(str::to_owned)).collect::<Vec<_>>() {
        apply(&mut s, json!({"command":"set_assignment_fixed_rate","activity_id":"A","resource_id":id,"units_per_hour":"1"}));
    }
    apply(
        &mut s,
        json!({"command":"add_relationship","predecessor":"A","successor":"B","relationship_type":"FS","lag_hours":lag}),
);
    s
}

#[test]
fn resource_lag_matches_independently_enumerated_windows() {
    let mut count = 0;
    for shifts in [vec![(8, 12), (13, 17)], vec![(9, 11), (14, 16)]] {
        for closed in [false, true] {
            for lag in [-9, -2, -1, 0, 1, 3, 9] {
                let cal = slots(&shifts, closed);
                let am = slots(&[(8, 11)], false);
                let pm = slots(&[(18, 22)], false);
                let ew = [forward(&am, 8, 2), forward(&pm, 8, 5)];
                let a = envelope(&ew);
                let b = forward(&cal, 8.max(shift(&cal, a.1, lag)), 3);
                let z = forward(&cal, 8, 24);
                let cap = b.1.max(z.1).max(a.1);
                let bl = latest(&cal, 3, cap, &cal, &[]);
                let zl = latest(&cal, 24, cap, &cal, &[]);
                let lw = [
                    latest(&am, 2, cap, &cal, &[(bl.0, lag)]),
                    latest(&pm, 5, cap, &cal, &[(bl.0, lag)]),
                ];
                let al = envelope(&lw);
                let af = envelope(&[
                    latest(&am, 2, cap, &cal, &[(b.0, lag)]),
                    latest(&pm, 5, cap, &cal, &[(b.0, lag)]),
                ]);
                let mut s = build(&shifts, closed, lag);
                let original = json!(s.document());
                s.schedule().unwrap();
                assert_eq!(original, json!(s.document()));
                let hours = |x, y| cal.iter().filter(|t| x <= **t && **t < y).count() as i64;
                for (id, e, l, f) in [("A", a, al, af), ("B", b, bl, bl), ("Z", z, zl, zl)] {
                    let row = s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == id)
.unwrap();
                    // Total float follows the project's option, Finish Float on a new project (late
                    // finish less early finish in the activity calendar's work time); SAM's retired
                    // own rule took the smaller of start and finish float.
                    let total = hours(e.1, l.1);
                    let free = hours(e.0, f.0).min(hours(e.1, f.1));
                    assert!(free >= 0 && free <= total);
                    for (field, expected) in [
                        ("early_start_date", fmt(e.0)),
                        ("early_end_date", fmt(e.1)),
                        ("late_start_date", fmt(l.0)),
                        ("late_end_date", fmt(l.1)),
                        ("remain_drtn_hr_cnt", hours(e.0, e.1).to_string()),
                        ("total_float_hr_cnt", total.to_string()),
                        ("free_float_hr_cnt", free.to_string()),
                    ] {
                        assert_eq!(
                            row.values[field], expected,
                            "{id} {field} lag={lag} closed={closed} shifts={shifts:?}"
);
                    }
                    if id == "A" {
                        let actual: Vec<sam_domain::assignments::ResourceLateWindow> =
                            serde_json::from_str(
                                &row.values[sam_domain::assignments::LATE_WINDOW_FIELD],
)
.unwrap();
                        for (j, w) in actual.iter().enumerate() {
                            assert_eq!(w.late_start, fmt(lw[j].0));
                            assert_eq!(w.late_finish, fmt(lw[j].1));
                        }
                    }
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 28);
}

#[test]
fn resource_lag_uses_predecessor_calendar_for_two_different_successors() {
    let cal = slots(&[(8, 12), (13, 17)], true);
    let bcal = slots(&[(9, 11), (14, 16)], false);
    let am = slots(&[(8, 11)], false);
    let pm = slots(&[(18, 22)], false);
    let a = envelope(&[forward(&am, 8, 2), forward(&pm, 8, 5)]);
    let b = forward(&bcal, 8.max(shift(&cal, a.1, 3)), 3);
    let c = forward(&cal, 8.max(shift(&cal, a.1, -2)), 4);
    let z = forward(&cal, 8, 24);
    assert_ne!(
        b.0,
        forward(&bcal, 8.max(shift(&bcal, a.1, 3)), 3).0,
        "This fixture must detect shifting on the successor calendar"
);
    let cap = [a.1, b.1, c.1, z.1].into_iter().max().unwrap();
    let bl = latest(&bcal, 3, cap, &bcal, &[]);
    let cl = latest(&cal, 4, cap, &cal, &[]);
    let zl = latest(&cal, 24, cap, &cal, &[]);
    let al = envelope(&[
        latest(&am, 2, cap, &cal, &[(bl.0, 3), (cl.0, -2)]),
        latest(&pm, 5, cap, &cal, &[(bl.0, 3), (cl.0, -2)]),
    ]);
    let af = envelope(&[
        latest(&am, 2, cap, &cal, &[(b.0, 3), (c.0, -2)]),
        latest(&pm, 5, cap, &cal, &[(b.0, 3), (c.0, -2)]),
    ]);
    let mut s = build(&[(8, 12), (13, 17)], true, 3);
    let mut bc = s.document().input.calendar.clone();
    bc.id = "BC".into();
    bc.exceptions.clear();
    bc.work_intervals = vec![
        ["09:00".into(), "11:00".into()],
        ["14:00".into(), "16:00".into()],
    ];
    for v in [
        json!({"command":"add_calendar","calendar":bc}),
        json!({"command":"assign_activity_calendar","activity_id":"B","calendar_id":"BC"}),
        json!({"command":"upsert_activity","previous_id":null,"id":"C","name":"Other successor","wbs":"ROOT","duration_hours":4}),
        json!({"command":"add_relationship","predecessor":"A","successor":"C","relationship_type":"FS","lag_hours":-2}),
    ] {
        apply(&mut s, v);
    }
    s.schedule().unwrap();
    for (id, e, l, f, ss) in [
        ("A", a, al, af, &cal),
        ("B", b, bl, bl, &bcal),
        ("C", c, cl, cl, &cal),
        ("Z", z, zl, zl, &cal),
    ] {
        let row = s
.state()
.calculation
.as_ref()
.unwrap()
.activities
.iter()
.find(|r| r.key.activity == id)
.unwrap();
        let hours = |x, y| ss.iter().filter(|t| x <= **t && **t < y).count();
        for (field, value) in [
            ("early_start_date", fmt(e.0)),
            ("early_end_date", fmt(e.1)),
            ("late_start_date", fmt(l.0)),
            ("late_end_date", fmt(l.1)),
            ("remain_drtn_hr_cnt", hours(e.0, e.1).to_string()),
            // Finish Float, the new project's total float option.
            ("total_float_hr_cnt", hours(e.1, l.1).to_string()),
            (
                "free_float_hr_cnt",
                hours(e.0, f.0).min(hours(e.1, f.1)).to_string(),
),
        ] {
            assert_eq!(row.values[field], value, "{id} {field}");
        }
    }
}

#[test]
fn resource_lag_edits_invalidate_and_undo_restores_checked_cache() {
    let mut s = build(&[(8, 12), (13, 17)], true, 3);
    s.schedule().unwrap();
    let before = json!(s.state());
    apply(
        &mut s,
        json!({"command":"set_relationship_lag","predecessor":"A","successor":"B","lag_hours":-3}),
);
    assert!(s.state().calculation.is_none());
    assert!(s.undo());
    assert_eq!(json!(s.state()), before);
    assert!(s.redo());
    s.schedule().unwrap();
    apply(
        &mut s,
        json!({"command":"set_relationship","predecessor":"A","successor":"B","relationship_type":"SS","lag_hours":-3}),
);
    // Run 7 E3: an SS link takes the passes instead of SAM's bounded FS-only placement, so the
    // Schedule is no longer refused; it keeps the inputs and its result is not the compatibility path.
    let input = json!(s.document());
    s.schedule_at(&fmt(9)).unwrap();
    assert_eq!(json!(s.document().input.relationships), input["input"]["relationships"]);
    // r19: the field also carries the relationship-conflict diagnostic of the passes (Run 7 E1); what must not appear is the
    // old bounded engine's text (whole-hour signed FS); the passes add their own notes to the same field.
    assert!(s.state().calculation.as_ref().unwrap().activities.iter()
.all(|r| r.values.get(sam_engine::SCHEDULE_COMPATIBILITY_FIELD).is_none_or(|text| !text.contains("whole-hour signed FS"))));
}
