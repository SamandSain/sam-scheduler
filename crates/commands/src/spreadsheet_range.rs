//! Rectangular clipboard exchange for the Usage Spreadsheet.
use crate::{Result, Session, lan::ProjectRevision, resource_network};
use sam_domain::usage_grid::{Bucket, Request, UsageGrid};
use serde::Serialize;

const MAX_CLIPBOARD_BYTES: usize = 256 * 1024;
const MAX_CELLS: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Planned,
    Remaining,
}

impl Measure {
    pub fn label(self) -> &'static str {
        match self {
            Self::Planned => "Planned",
            Self::Remaining => "Remaining",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub row: usize,
    pub measure: Measure,
}

#[derive(Clone, Debug)]
pub struct Rectangle<'a> {
    pub rows: &'a [Line],
    pub first: usize,
    pub width: usize,
}

impl Rectangle<'_> {
    fn check<'a>(&self, grid: &'a UsageGrid, financial: bool) -> Result<&'a [Bucket]> {
        if financial {
            return Err(
                "Range Copy and Range Paste are unavailable with financial periods.".into(),
);
        }
        if self.rows.is_empty()
            || self.width == 0
            || self.rows.len().saturating_mul(self.width) > MAX_CELLS
            || self.rows.iter().any(|line| line.row >= grid.rows.len())
        {
            return Err("Select a nonempty rectangle of at most 10,000 data cells.".into());
        }
        grid.buckets
.get(self.first..self.first.saturating_add(self.width))
.ok_or("Selection is outside the usage buckets.".into())
    }
}

fn parse(text: &str, rows: usize, columns: usize) -> Result<Vec<Vec<Option<String>>>> {
    if text.len() > MAX_CLIPBOARD_BYTES {
        return Err("The clipboard range exceeds 256 KiB.".into());
    }
    let text = text.replace("\r\n", "\n");
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let cells: Vec<Vec<_>> = text
.split('\n')
.map(|row| {
            row.split('\t')
.map(|cell| {
                    let cell = cell.trim();
                    (!cell.is_empty()).then(|| cell.to_owned())
                })
.collect()
        })
.collect();
    if cells.len() != rows || cells.iter().any(|row| row.len() != columns) {
        return Err(format!(
            "Select exactly {rows} rows by {columns} columns in Excel and in SAM. Range sizes must match."
));
    }
    if text.contains('\r') || text.contains('"') {
        return Err(
            "Use plain values copied from Excel without quoted cells or embedded line breaks."
.into(),
);
    }
    Ok(cells)
}

pub fn copy(grid: &UsageGrid, selection: Rectangle<'_>, financial: bool) -> Result<String> {
    selection.check(grid, financial)?;
    let mut lines = Vec::new();
    for line in selection.rows {
        let row = &grid.rows[line.row];
        let values = match line.measure {
            Measure::Planned => &row.planned_units_hours,
            Measure::Remaining => &row.remaining_units_hours,
        };
        let text = values
.get(selection.first..selection.first + selection.width)
.ok_or("Range is outside the usage values.")?;
        let text: Result<Vec<_>> = text
.iter()
.map(|value| sam_engine::usage_range::clipboard_hours(value))
.collect();
        lines.push(text?.join("\t"));
    }
    Ok(lines.join("\r\n"))
}

#[derive(Clone, Debug, Serialize)]
pub struct CellChange {
    pub activity: String,
    pub resource: String,
    pub measure: &'static str,
    pub bucket: String,
    pub before: String,
    pub after: String,
}

pub struct Plan {
    pub request: resource_network::Request,
    pub cells: Vec<CellChange>,
}

pub fn paste(
    session: &Session,
    request: &Request,
    grid: &UsageGrid,
    selection: Rectangle<'_>,
    financial: bool,
    tsv: &str,
) -> Result<Plan> {
    let buckets = selection.check(grid, financial)?;
    if session.dirty() {
        return Err(
            "Commit or discard pending project changes before previewing the range.".into(),
);
    }
    let current = crate::usage_grid::report(session.document(), request)?;
    if &current != grid {
        return Err(
            "Usage spreadsheet inputs changed. Refresh and select the destination cells again."
.into(),
);
    }
    let cells = parse(tsv, selection.rows.len(), selection.width)?;
    let mut edits = Vec::new();
    let mut unique = std::collections::BTreeSet::new();
    for (line, cells) in selection.rows.iter().zip(cells) {
        let row = &grid.rows[line.row];
        let planned = line.measure == Measure::Planned;
        let activity = row
.activity_id
.as_ref()
.ok_or("Resource totals and grouping rows are read-only.")?;
        if !unique.insert((activity, &row.resource_id, planned)) {
            return Err("The destination repeats an assignment and measure.".into());
        }
        edits.push(sam_engine::usage_range::AssignmentEdit {
            activity: activity.clone(),
            resource: row.resource_id.clone(),
            planned,
            cells,
        });
    }
    let changes = sam_engine::usage_range::edits(session.document(), request, buckets, &edits)?
.into_iter()
.map(|edit| resource_network::Change::EditResourceDistribution { edit })
.collect::<Vec<_>>();
    if changes.is_empty() {
        return Err("The range produces no changes.".into());
    }
    let distribution = resource_network::Request {
        expected_revision: session.revision(),
        changes,
        schedule: false,
    };
    let staged = resource_network::stage_distribution(
        ProjectRevision {
            revision: session.revision(),
            state: session.state().clone(),
        },
        &distribution,
)?;
    let after = crate::usage_grid::report(staged.document(), request)?;
    if after.buckets != grid.buckets || after.rows.len() != grid.rows.len() {
        return Err("The resulting usage grid moved; nothing was staged.".into());
    }
    let mut cells = Vec::new();
    for line in selection.rows {
        let before = &grid.rows[line.row];
        let changed = &after.rows[line.row];
        if before.activity_id != changed.activity_id || before.resource_id != changed.resource_id {
            return Err("The resulting assignment moved; nothing was staged.".into());
        }
        let before_values = if line.measure == Measure::Planned {
            &before.planned_units_hours
        } else {
            &before.remaining_units_hours
        };
        let after_values = if line.measure == Measure::Planned {
            &changed.planned_units_hours
        } else {
            &changed.remaining_units_hours
        };
        for (offset, bucket) in buckets.iter().enumerate() {
            let col = selection.first + offset;
            if before_values[col] != after_values[col] {
                cells.push(CellChange {
                    activity: before.activity_id.clone().unwrap(),
                    resource: before.resource_id.clone(),
                    measure: line.measure.label(),
                    bucket: bucket.label.clone(),
                    before: before_values[col].clone(),
                    after: after_values[col].clone(),
                });
            }
        }
    }
    if cells.is_empty() {
        return Err("The range produces no changes.".into());
    }
    Ok(Plan {
        request: distribution,
        cells,
    })
}

pub fn stage_local(
    session: &Session,
    request: &resource_network::Request,
) -> Result<(Session, resource_network::Preview)> {
    if session.dirty() {
        return Err("Commit or discard project changes before saving a range.".into());
    }
    let current = ProjectRevision {
        revision: session.revision(),
        state: session.state().clone(),
    };
    let staged = resource_network::stage_distribution(current, request)?;
    let preview = resource_network::preview_distribution(&staged)?;
    Ok((staged, preview))
}

#[cfg(feature = "local-store")]
pub fn commit_local(
    store: &mut sam_storage::Workspace,
    project: &str,
    approval: &crate::lan::PreviewCommit<resource_network::Request>,
) -> Result<i64> {
    let saved = Session::open(store, project)?;
    let (mut staged, result) = stage_local(&saved, &approval.request)?;
    if result.preview_sha256 != approval.preview_sha256 {
        return Err("The distribution result changed since Preview. Nothing was saved.".into());
    }
    staged.save(store)
}
