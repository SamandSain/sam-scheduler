//! The standard project data map, used only for structural checks and deletion scope.
const DATABASE: &str = include_str!("xer_vendor_structure.tsv");

fn vendor_tables() -> impl Iterator<Item = (&'static str, &'static str)> {
    DATABASE.lines().filter_map(|line| line.split_once('\t'))
}

pub(crate) fn is_vendor_table(name: &str) -> bool {
    vendor_tables().any(|(table, _)| table == name)
}

pub(crate) fn is_vendor_column(table: &str, column: &str) -> bool {
    vendor_tables()
.find(|(name, _)| *name == table)
.is_some_and(|(_, fields)| fields.split_whitespace().any(|field| field == column))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    #[test]
    fn vendor_project_tables_and_calculated_columns_have_explicit_structure() {
        let mut tables = BTreeSet::new();
        for (table, fields) in super::vendor_tables() {
            assert!(tables.insert(table), "Repeated table {table}");
            let unique: BTreeSet<_> = fields.split_whitespace().collect();
            assert_eq!(unique.len(), fields.split_whitespace().count(), "{table}");
            assert!(!unique.is_empty(), "{table}");
        }
        assert_eq!(tables.len(), 72);
        for (table, needed) in [
            ("PROJECT", "proj_id scd_end_date"),
            (
                "TASK",
                "task_id task_code early_start_date early_end_date late_start_date late_end_date total_float_hr_cnt free_float_hr_cnt remain_drtn_hr_cnt target_drtn_hr_cnt target_start_date target_end_date act_start_date act_end_date restart_date reend_date rem_late_start_date rem_late_end_date driving_path_flag float_path float_path_order",
),
            (
                "TASKRSRC",
                "task_id taskrsrc_id rsrc_id restart_date reend_date rem_late_start_date rem_late_end_date target_qty_per_hr remain_qty_per_hr",
),
            (
                "TASKPRED",
                "task_pred_id task_id pred_task_id proj_id pred_proj_id pred_type lag_hr_cnt comments",
),
        ] {
            let fields = super::vendor_tables()
.find(|(name, _)| *name == table)
.unwrap()
.1;
            for field in needed.split_whitespace() {
                assert!(
                    fields.split_whitespace().any(|f| f == field),
                    "{table}.{field}"
);
            }
        }
    }
}
