//! Trace Driving Path: the driving chain back to work under way and forward to the project finish, near-driving work by its relative float,
//! and what the trace says in words.
use sam_commands::{Session, driving_path::{Request, Step, trace}, new_document};
use serde_json::json;

fn exec(s: &mut Session, v: serde_json::Value) {
    s.execute(serde_json::from_value(v).unwrap()).unwrap();
}

/// On 8-hour days from Monday 7 June 2027: DELIVERY 10 days under way with 5 left; RAILS 2 days after it; SLAB 2 days then CURE 3 days,
/// also before RAILS; PUMPS 3 days after RAILS; GROUT 1 day, start-to-start 2 days after PUMPS starts; END the last milestone.
fn station() -> Session {
    let mut s = Session::new(new_document("NYPS", "Pump station", "2027-06-07 08:00").unwrap()).unwrap();
    for (id, hours) in [("DELIVERY", 80), ("SLAB", 16), ("CURE", 16), ("RAILS", 16), ("PUMPS", 24), ("GROUT", 8), ("PAINT", 8), ("END", 0)] {
        let kind = if id == "END" { "finish_milestone" } else { "task_dependent" };
        exec(&mut s, json!({"command":"upsert_activity_precise","previous_id":null,"id":id,"name":format!("Work {id}"),"wbs":"ROOT","duration_hours":hours,"activity_type":kind}));
    }
    for (a, b, kind, lag) in [
        ("DELIVERY", "RAILS", "FS", 0), ("SLAB", "CURE", "FS", 0), ("CURE", "RAILS", "FS", 0), ("RAILS", "PUMPS", "FS", 0),
        ("PUMPS", "GROUT", "SS", 16), ("PUMPS", "END", "FS", 0), ("GROUT", "END", "FS", 0), ("RAILS", "PAINT", "FS", 0), ("PAINT", "END", "FS", 0),
    ] {
        exec(&mut s, json!({"command":"add_relationship","predecessor":a,"successor":b,"relationship_type":kind,"lag_hours":lag}));
    }
    exec(&mut s, json!({"command":"activity_progress","id":"DELIVERY","status":"in_progress","actual_start":"2027-06-01 08:00","actual_finish":null,"remaining_duration_hours":40}));
    s.schedule().unwrap();
    s
}

fn ask(s: &Session, id: &str, days: i64) -> sam_commands::driving_path::Trace {
    trace(s.state(), &Request { activity_id: id.into(), back: true, forward: true, near_minutes: days * 480 }).unwrap()
}

fn row(s: &Step) -> (String, u32, i64) {
    (s.id.clone(), s.level, s.relative_float_minutes / 480)
}

#[test]
fn the_chain_runs_back_to_the_work_under_way_and_forward_to_the_finish() {
    let s = station();
    let t = ask(&s, "PUMPS", 0);
    assert_eq!(t.back.iter().map(row).collect::<Vec<_>>(), [("RAILS".into(), 1, 0), ("DELIVERY".into(), 2, 0)]);
    assert_eq!(t.back[1].note.as_deref(), Some("under way since 2027-06-01 08:00: the path starts here"));
    assert!(t.back[0].note.is_none());
    // GROUT starts 2 days into PUMPS and takes the third: both finish on the last day.
    let forward: Vec<_> = t.forward.iter().map(row).collect();
    assert!(forward.contains(&("END".into(), 1, 0)) || forward.contains(&("END".into(), 2, 0)), "{forward:?}");
    assert!(forward.contains(&("GROUT".into(), 1, 0)), "{forward:?}");
    assert_eq!(t.in_short, "PUMPS is driven by DELIVERY Work DELIVERY through RAILS, and it drives the project finish.");
}

#[test]
fn near_driving_work_shows_how_far_it_is_from_driving() {
    let s = station();
    // DELIVERY has 5 days left; SLAB and CURE take 4, so they are a day from driving RAILS.
    let t = ask(&s, "PUMPS", 5);
    let back: Vec<_> = t.back.iter().map(row).collect();
    assert_eq!(back, [("RAILS".into(), 1, 0), ("DELIVERY".into(), 2, 0), ("CURE".into(), 2, 1), ("SLAB".into(), 3, 1)]);
    assert_eq!(t.back[3].note.as_deref(), Some("it starts at the data date"));
    // From RAILS: PAINT ends two days before PUMPS does.
    let from = ask(&s, "RAILS", 5);
    assert!(from.forward.iter().any(|x| row(x) == ("PAINT".into(), 1, 0)), "PAINT starts as soon as RAILS ends");
    let alone = ask(&s, "SLAB", 0);
    assert!(alone.back.is_empty() && alone.in_short.starts_with("No relationship drives SLAB: it starts at the data date"), "{}", alone.in_short);
}

#[test]
fn it_says_why_it_cannot_trace_and_prints_a_page() {
    let mut s = station();
    let t = ask(&s, "PUMPS", 5);
    let page = sam_commands::driving_path::page(&t, "Pump station", "2027-06-07 08:00", "22-Dec-26", &|m| format!("{}d", m / 480), &|d| d.get(..10).unwrap_or(d).to_owned());
    assert_eq!(page.table.rows.len(), 2 + t.back.len() + t.forward.len());
    exec(&mut s, json!({"command":"activity_progress","id":"DELIVERY","status":"completed","actual_start":"2027-06-01 08:00","actual_finish":"2027-06-04 16:00","remaining_duration_hours":0}));
    let ask = |s: &Session, id: &str| trace(s.state(), &Request { activity_id: id.into(), back: true, forward: true, near_minutes: 0 }).unwrap_err();
    assert!(ask(&s, "DELIVERY").contains("is complete"));
    assert!(ask(&s, "PUMPS").contains("Schedule the project first"));
}
