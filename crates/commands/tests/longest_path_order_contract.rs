//! The longest path is listed in its logical order (invented data): the relationships between its activities decide, ties
//! go by the remaining early start, the early finish, then the Activity ID, and a loop falls back to the date order.
use sam_commands::path_order::{PathItem, order_path};
use sam_domain::schedule::{Relationship, SignedHours};

fn item(id: &str, start: &str, finish: &str) -> PathItem {
    PathItem { id: id.into(), remaining_start: start.into(), finish: finish.into() }
}

fn link(p: &str, s: &str, kind: &str) -> Relationship {
    Relationship { predecessor: p.into(), successor: s.into(), relationship_type: kind.into(), lag_hours: SignedHours::ZERO }
}

fn ids(items: &[PathItem], order: Vec<usize>) -> Vec<String> {
    order.into_iter().map(|i| items[i].id.clone()).collect()
}

#[test]
fn a_driver_that_has_not_started_comes_before_the_started_activity_it_drives() {
    // BA-P1-10 is under way (out of sequence) and A1010, not started, drives it. Its remaining start is later than the
    // driver's, so the logic and the dates agree once the actual start is left out.
    let items = vec![item("BA-P1-10", "2027-02-10 08:00", "2027-03-01 17:00"), item("A1010", "2027-02-01 08:00", "2027-02-09 17:00"), item("A1020", "2027-03-02 08:00", "2027-03-10 17:00")];
    let rels = vec![link("A1010", "BA-P1-10", "FS"), link("BA-P1-10", "A1020", "FS")];
    assert_eq!(ids(&items, order_path(&items, &rels)), ["A1010", "BA-P1-10", "A1020"]);
    // Even when the dates say otherwise, the relationship wins.
    let odd = vec![item("BA-P1-10", "2027-01-05 08:00", "2027-01-06 17:00"), item("A1010", "2027-02-01 08:00", "2027-02-09 17:00")];
    assert_eq!(ids(&odd, order_path(&odd, &[link("A1010", "BA-P1-10", "FS")])), ["A1010", "BA-P1-10"]);
}

#[test]
fn branches_with_equal_dates_go_by_finish_then_activity_id() {
    let items = vec![
        item("A300", "2027-02-01 08:00", "2027-02-05 17:00"),
        item("A200", "2027-02-01 08:00", "2027-02-05 17:00"),
        item("A250", "2027-02-01 08:00", "2027-02-03 17:00"),
        item("A100", "2027-01-20 08:00", "2027-01-31 17:00"),
        item("A400", "2027-02-08 08:00", "2027-02-09 17:00"),
    ];
    let rels = vec![link("A100", "A200", "FS"), link("A100", "A250", "FS"), link("A100", "A300", "FS"), link("A200", "A400", "FS"), link("A250", "A400", "FS"), link("A300", "A400", "FS")];
    assert_eq!(ids(&items, order_path(&items, &rels)), ["A100", "A250", "A200", "A300", "A400"]);
}

#[test]
fn start_to_start_and_finish_to_finish_links_order_the_path() {
    // A SS link puts the predecessor first although the successor's dates are earlier; a FF link likewise.
    let items = vec![item("B20", "2027-03-01 08:00", "2027-03-20 17:00"), item("B10", "2027-03-05 08:00", "2027-03-25 17:00"), item("B30", "2027-03-02 08:00", "2027-03-30 17:00"), item("B40", "2027-03-01 08:00", "2027-04-05 17:00")];
    let rels = vec![link("B10", "B20", "SS"), link("B20", "B30", "FF"), link("B30", "B40", "FF")];
    assert_eq!(ids(&items, order_path(&items, &rels)), ["B10", "B20", "B30", "B40"]);
}

#[test]
fn a_loop_falls_back_to_dates_without_hanging_and_keeps_every_activity_once() {
    let items = vec![
        item("C10", "2027-04-01 08:00", "2027-04-02 17:00"),
        item("C20", "2027-04-03 08:00", "2027-04-04 17:00"),
        item("C30", "2027-04-05 08:00", "2027-04-06 17:00"),
        item("C40", "2027-04-07 08:00", "2027-04-08 17:00"),
    ];
    // C20 -> C30 -> C20 is a loop; C10 leads in and C40 follows out; a link to itself and a link to an activity off the path are ignored.
    let rels = vec![link("C10", "C20", "FS"), link("C20", "C30", "FS"), link("C30", "C20", "FS"), link("C30", "C40", "FS"), link("C40", "C40", "FS"), link("C10", "OFF", "FS")];
    let order = ids(&items, order_path(&items, &rels));
    assert_eq!(order, ["C10", "C20", "C30", "C40"]);
    let mut sorted = order.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 4);
    assert!(order_path(&[], &[]).is_empty());
}
