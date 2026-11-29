//! The standard keyboard and window behaviour that SAM lacked:
//!
//!   dialogs.rs already closes on Escape). [`escape_closes`] gives the same key to SAM's tool windows drawn as
//!   `egui::Window` (Chart Box Template, Chart Font and Colors, Check Schedule Thresholds, Issue Navigator, Issue
//!   History, Monitor Thresholds, Notify).
//! - Tools > Disable Auto-Reorganization (Shift+F12, the standard Tools toolbar): while it is on, an edit does not move the
//!   Activities rows to where their new values group and sort them; the rows keep their places until it is turned off
//!   (or the layout itself changes). [`Reorganization`] keeps the order and [`keep_order`] applies it.
use crate::gantt::Row;
use eframe::egui;
use std::collections::{BTreeMap, BTreeSet};

/// True once when Escape is pressed and `layer` (a tool window's) is the topmost window, no modal dialog and no
/// drop-down is open; the key is consumed.
pub(crate) fn escape_closes(ctx: &egui::Context, layer: egui::LayerId) -> bool {
    if ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) {
        return false;
    }
    let top = ctx.memory(|m| m.areas().top_layer_id(layer.order));
    top == Some(layer) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The Activities rows' order kept while Disable Auto-Reorganization is on.
#[derive(Default)]
pub struct Reorganization {
    /// Disable Auto-Reorganization is checked.
    pub disabled: bool,
    project: String,
    /// The layout the order was taken under: a changed layout (columns, grouping, sorting, filters) reorganizes.
    layout: String,
    order: Vec<String>,
}

impl Reorganization {
    /// Shift+F12: turn the switch over. Turning it off forgets the kept order, so the next refresh reorganizes.
    pub fn toggle(&mut self) {
        self.disabled = !self.disabled;
        self.order.clear();
        self.layout.clear();
    }

    /// Called after the rows are built: keep the earlier order, or take it now when there is none for this project
    /// and layout.
    pub fn apply(&mut self, project: &str, layout: &str, items: &mut Vec<Row>) {
        if !self.disabled {
            return;
        }
        if self.order.is_empty() || self.project != project || self.layout != layout {
            self.project = project.to_owned();
            self.layout = layout.to_owned();
            self.order = items.iter().map(|r| r.id.clone()).collect();
            return;
        }
        keep_order(items, &self.order);
        self.order = items.iter().map(|r| r.id.clone()).collect();
    }
}

/// Puts `items` in the order of `order`: a row that was there keeps its place, a row that is new goes after the row
/// it follows in the newly organized list (at the top when it is first), and a row no longer there is dropped.
pub fn keep_order(items: &mut Vec<Row>, order: &[String]) {
    let known: BTreeSet<&str> = order.iter().map(String::as_str).collect();
    let mut by_id: BTreeMap<String, Row> = BTreeMap::new();
    // New rows by the ID of the kept row they follow ("" for the top).
    let mut after: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    let mut previous = String::new();
    for row in std::mem::take(items) {
        if known.contains(row.id.as_str()) {
            previous = row.id.clone();
            by_id.entry(row.id.clone()).or_insert(row);
        } else {
            after.entry(previous.clone()).or_default().push(row);
        }
    }
    if let Some(top) = after.remove("") {
        items.extend(top);
    }
    for id in order {
        if let Some(row) = by_id.remove(id) {
            items.push(row);
            if let Some(new) = after.remove(id) {
                items.extend(new);
            }
        }
    }
    // A new row whose predecessor left the list goes last.
    for (_, rest) in after {
        items.extend(rest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> Row {
        Row {
            estimates: BTreeMap::new(),
            id: id.into(),
            name: id.into(),
            duration: String::new(),
            start: String::new(),
            finish: String::new(),
            group: id.starts_with("grp:"),
            depth: 0,
            critical: false,
            milestone: false,
            actual_start: false,
            actual_finish: false,
            remaining_start: String::new(),
            total_float: crate::gantt::FloatValue::Hidden,
        }
    }
    fn ids(items: &[Row]) -> Vec<&str> {
        items.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn an_edited_row_keeps_its_place_and_a_new_row_follows_its_neighbour() {
        let order: Vec<String> = ["grp:a", "A1", "A2", "grp:b", "B1"].map(String::from).to_vec();
        // After an edit, A2 sorts under group b, and N1 is new after A1.
        let mut items: Vec<Row> = ["grp:a", "A1", "N1", "grp:b", "A2", "B1"].map(row).to_vec();
        keep_order(&mut items, &order);
        assert_eq!(ids(&items), ["grp:a", "A1", "N1", "A2", "grp:b", "B1"]);
        // A deleted row is dropped; a new first row stays first.
        let mut items: Vec<Row> = ["N0", "grp:a", "A2", "grp:b", "B1"].map(row).to_vec();
        keep_order(&mut items, &order);
        assert_eq!(ids(&items), ["N0", "grp:a", "A2", "grp:b", "B1"]);
    }

    #[test]
    fn the_switch_keeps_the_order_until_it_is_turned_off_or_the_layout_changes() {
        let mut r = Reorganization::default();
        let mut items: Vec<Row> = ["A", "B", "C"].map(row).to_vec();
        r.apply("P", "L", &mut items);
        assert_eq!(ids(&items), ["A", "B", "C"], "off: rows untouched");
        r.toggle();
        assert!(r.disabled);
        r.apply("P", "L", &mut items); // takes the order
        let mut resorted: Vec<Row> = ["C", "A", "B"].map(row).to_vec();
        r.apply("P", "L", &mut resorted);
        assert_eq!(ids(&resorted), ["A", "B", "C"], "on: the earlier order is kept");
        let mut relaid: Vec<Row> = ["C", "A", "B"].map(row).to_vec();
        r.apply("P", "L2", &mut relaid);
        assert_eq!(ids(&relaid), ["C", "A", "B"], "a new layout reorganizes and is kept from then on");
        r.toggle();
        assert!(!r.disabled);
        let mut after: Vec<Row> = ["B", "C", "A"].map(row).to_vec();
        r.apply("P", "L2", &mut after);
        assert_eq!(ids(&after), ["B", "C", "A"], "off again: reorganized");
    }
}
