//! Every XER table and column the standard behaviour writes, with the releases that write it.
//!
//! Guide (Project) 22 to 26, the standard 22.12 and 25.12 export layouts (`xer_layout.rs`), the database
//! schemas 22.12 to 25.12, and the table and column headers of every standard-written XER file the project holds (public the standard behaviour
//! (`project_import::compat_format_tests`) checks that every table and column listed here has a handling, so a file the standard behaviour wrote
//! never meets SAM's "unmodeled" Schedule blockers for the standard data; a table or column no release writes still does.
use sam_domain::compat_version::{P22_12, Release};

const FORMAT: &str = include_str!("xer_compat_format.tsv");

/// One table and column: the releases whose XER files or guide carry it, and the database releases
/// whose schema has it (both as the list writes them, "16.2,19.12,22.12").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatRow {
    pub table: &'static str,
    pub column: &'static str,
    pub releases: &'static str,
    pub database_releases: &'static str,
}

/// Every table and column of the list, in table and column order.
pub fn rows() -> impl Iterator<Item = FormatRow> {
    FORMAT.lines().filter(|line| !line.is_empty() && !line.starts_with('#')).filter_map(|line| {
        let mut parts = line.split('\t');
        Some(FormatRow {
            table: parts.next()?,
            column: parts.next()?,
            releases: parts.next().unwrap_or(""),
            database_releases: parts.next().unwrap_or(""),
        })
    })
}

/// The row of `table`.`column`, or `None` when no release writes it.
pub fn row(table: &str, column: &str) -> Option<FormatRow> {
    rows().find(|row| row.table == table && row.column == column)
}

/// Whether some release writes `table` in an XER file.
pub fn is_compat_table(table: &str) -> bool {
    rows().any(|row| row.table == table)
}

fn releases(list: &str) -> impl Iterator<Item = Option<Release>> + '_ {
    list.split(',').filter(|r| !r.is_empty()).map(Release::parse)
}

/// Whether only releases before 22.12 write `table`.`column` and the 22.12 release and later databases do not have it: The standard behaviour
/// 22.12 and later drop such a column when they import a file that holds it, so it cannot move their results.
pub fn older_release_only(table: &str, column: &str) -> bool {
    row(table, column).is_some_and(|row| {
        !row.releases.is_empty()
            && releases(row.releases).all(|r| r.is_some_and(|r| r < P22_12))
            && releases(row.database_releases).all(|r| r.is_some_and(|r| r < P22_12))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_well_formed_and_names_compat_s_own_columns() {
        let mut seen = std::collections::BTreeSet::new();
        for row in rows() {
            assert!(!row.table.is_empty() && !row.column.is_empty(), "{row:?}");
            assert!(seen.insert((row.table, row.column)), "repeated {}.{}", row.table, row.column);
            assert!(releases(row.releases).chain(releases(row.database_releases)).all(|r| r.is_some()), "{row:?}");
        }
        // The 25.12 release's own export layout and the 16.2 release's PROJECT and TASK columns are in it.
        for (table, column) in [("PROJECT", "base_proj_id2"), ("TASK", "crt_path_num"), ("TASK", "cbs_id"), ("TASKPRED", "arls")] {
            assert!(row(table, column).is_some(), "{table}.{column}");
        }
        assert!(older_release_only("TASK", "cbs_id"));
        // In the 22.12 release database, so the 22.12 release can read it: not an older-release-only column.
        assert!(!older_release_only("TASK", "control_updates_flag"));
        assert!(!older_release_only("TASK", "task_code"));
        assert!(is_compat_table("TRSRCFIN") && !is_compat_table("PRIVATE_UNKNOWN"));
    }
}
