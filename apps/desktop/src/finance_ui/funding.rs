//! Funding Sources tab: funding sources (with a chosen parent) and the one allocation per source.
//! The forms for `Kind::Source` and `Kind::Funding` and the tab's list. Edited by the funding
//! bundles only.
use crate::lang::{tr, trs};
use super::{Draft, Kind, Removal, View, edit_button, money_text, optional, total_text};
use eframe::egui;
use sam_domain::finance::Record;

pub(super) fn labels(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Source => &["Source ID", "Source name", "Parent source", "Enterprise source ID (optional)"],
        Kind::Funding => &["Funding source", "Allocation currency", "Allocation amount", "Share percent (optional)"],
        _ => &[],
    }
}
/// Fields that choose among existing records rather than take typed text.
pub(super) fn is_choice(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Source, 2) | (Kind::Funding, 0))
}
/// Fields that name the record; they stay fixed while an existing record is edited.
pub(super) fn is_key(kind: Kind, i: usize) -> bool {
    matches!((kind, i), (Kind::Source | Kind::Funding, 0))
}
pub(super) fn save_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Source => "Save source",
        _ => "Save allocation",
    }
}
pub(super) fn title(kind: Kind, replace: bool) -> &'static str {
    match (kind, replace) {
        (Kind::Source, false) => "Add funding source",
        (Kind::Source, true) => "Edit funding source",
        (_, false) => "Add project funding allocation",
        (_, true) => "Edit project funding allocation",
    }
}
pub(super) fn hint(kind: Kind) -> &'static str {
    match kind {
        Kind::Source => "A source with child sources or an allocation cannot be removed. The enterprise source ID is optional and names an entry of Admin > Enterprise Funding Sources.",
        _ => "One allocation per source. The amount is kept exactly as typed. A share is optional (above 0, at most 100, up to 4 decimals) and the shares of all allocations may not add to more than 100.",
    }
}
/// The draft fields of an existing source or allocation record; `None` for any other record.
pub(super) fn fields(r: &Record) -> Option<Vec<String>> {
    match r {
        Record::Source { id, name, parent_id, enterprise_id } => {
            Some(vec![id.clone(), name.clone(), parent_id.clone().unwrap_or_default(), enterprise_id.clone().unwrap_or_default()])
        }
        Record::Funding { source_id, amount, share_percent } => {
            Some(vec![source_id.clone(), amount.currency.clone(), amount.amount.clone(), share_percent.clone().unwrap_or_default()])
        }
        _ => None,
    }
}
pub(super) fn record(d: &Draft) -> Result<Record, String> {
    let f = &d.fields;
    Ok(match d.kind {
        Kind::Source => Record::Source { id: f[0].clone(), name: f[1].clone(), parent_id: optional(&f[2]), enterprise_id: optional(&f[3]) },
        _ => Record::Funding {
            source_id: f[0].clone(),
            amount: d.money(1, 2, true)?.expect("required"),
            share_percent: optional(&f[3]),
        },
    })
}
pub(super) fn choice_options(kind: Kind, i: usize, v: &View, own: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    match (kind, i) {
        (Kind::Source, 2) => {
            out.push((String::new(), "(none)".into()));
            for r in &v.records {
                if let Record::Source { id, name, .. } = r
                    && id != own
                {
                    out.push((id.clone(), format!("{id} | {name}")));
                }
            }
        }
        (Kind::Funding, 0) => {
            for r in &v.records {
                if let Record::Source { id, name, .. } = r {
                    out.push((id.clone(), format!("{id} | {name}")));
                }
            }
        }
        _ => {}
    }
    out
}

pub(super) fn list(ui: &mut egui::Ui, v: &View, ok: bool, start: &mut Option<Draft>, removal: &mut Option<Removal>) {
    let sources = v.records.iter().any(|r| matches!(r, Record::Source { .. }));
    ui.horizontal_wrapped(|ui| {
        if edit_button(ui, ok, "Add Funding Source…".into()) {
            *start = Some(Draft::new(Kind::Source, None));
        }
        if edit_button(ui, ok && sources, "Add Allocation…".into()) {
            *start = Some(Draft::new(Kind::Funding, None));
        }
    });
    if !sources {
        crate::list_dialog::empty_note(ui, "No funding sources yet. Choose Add to enter the first source.");
    }
    if let Some(report) = &v.report {
        if sources {
            ui.label(trs(format!("Project funding total: {}", total_text(&report.project_funding))));
            if let Some(total) = &report.project_share_percent {
                ui.label(trs(format!("Project funding shares: {total}%")));
            }
            ui.small(tr("Entered amounts are shown as typed."));
        }
        for row in &report.funding {
            let Some(r) = v.records.iter().find(|r| matches!(r, Record::Source { id, .. } if *id == row.id)) else { continue };
            let Record::Source { id, name, parent_id, enterprise_id } = r else { continue };
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.strong(trs(format!("Source {id} | {name}")));
                if edit_button(ui, ok, format!("Edit source {id}…")) {
                    *start = Some(Draft::new(Kind::Source, Some(r)));
                }
                if edit_button(ui, ok, format!("Remove source {id}…")) {
                    *removal = Some(Removal { key: r.key(), text: format!("funding source {id} | {name}") });
                }
            });
            ui.label(trs(format!("Parent: {}", parent_id.as_deref().unwrap_or("none"))));
            if let Some(e) = enterprise_id {
                ui.label(trs(format!("Enterprise source: {e}")));
            }
            let allocation = v.records.iter().find(|r| matches!(r, Record::Funding { source_id, .. } if source_id == id));
            ui.horizontal_wrapped(|ui| {
                match allocation {
                    Some(a @ Record::Funding { amount, share_percent, .. }) => {
                        ui.label(trs(format!("Allocation: {}", money_text(amount))));
                        if let Some(share) = share_percent {
                            ui.label(trs(format!("Share: {share}%")));
                        }
                        if edit_button(ui, ok, format!("Edit allocation {id}…")) {
                            *start = Some(Draft::new(Kind::Funding, Some(a)));
                        }
                        if edit_button(ui, ok, format!("Remove allocation {id}…")) {
                            *removal = Some(Removal { key: a.key(), text: format!("the allocation of source {id}") });
                        }
                    }
                    _ => {
                        ui.label(tr("Allocation: none"));
                    }
                }
            });
            if row.subtree.item_count > row.direct.item_count {
                ui.label(trs(format!("This source and its child sources: {}", total_text(&row.subtree))));
            }
        }
    }
}
