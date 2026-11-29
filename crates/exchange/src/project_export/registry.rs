//! The XER table order: one line per table, in the order the file writes them.
//! Each builder lives in the module that owns that table family, together with
//! its columns and refusals. A bundle that adds columns edits only its family
//! module. A bundle that adds a table adds one line here.
use super::{accounts, admin, budget_tables, calendars, codes, enterprise_codes, expenses, issue_tables, memo_tables, obs_table, project, relationships, resources, risk_tables, steps, table, task, threshold_tables, udf, wbs, Ctx, Record, period_tables};

type Builder = fn(&Ctx) -> Result<Vec<Record>, String>;

pub(super) const TABLES: &[(&str, Builder)] = &[
    ("CURRTYPE", admin::currtype),
    ("UMEASURE", admin::umeasure),
    ("OBS", obs_table::obs),
    ("PHASE", wbs::phase),
    ("UDFTYPE", udf::udftype),
    ("FINTMPL", period_tables::fintmpl),
    ("FINDATES", period_tables::findates),
    ("PROJECT", project::project),
    ("CALENDAR", calendars::calendar),
    ("SCHEDOPTIONS", project::schedoptions),
    ("PROJWBS", wbs::projwbs),
    ("BUDGCHNG", budget_tables::budgchng),
    ("WBSBUDG", budget_tables::wbsbudg),
    ("ACCOUNT", accounts::account),
    ("COSTTYPE", expenses::categories),
    ("ACTVTYPE", codes::actvtype),
    ("ACTVCODE", codes::actvcode),
    ("PCATTYPE", enterprise_codes::pcattype),
    ("PCATVAL", enterprise_codes::pcatval),
    ("RCATTYPE", enterprise_codes::rcattype),
    ("RCATVAL", enterprise_codes::rcatval),
    ("ROLECATTYPE", enterprise_codes::rolecattype),
    ("ROLECATVAL", enterprise_codes::rolecatval),
    ("ASGNMNTCATTYPE", enterprise_codes::asgnmntcattype),
    ("ASGNMNTCATVAL", enterprise_codes::asgnmntcatval),
    ("MEMOTYPE", memo_tables::memotype),
    ("SHIFT", resources::shift),
    ("SHIFTPER", resources::shiftper),
    ("ROLES", resources::roles),
    ("RSRC", resources::rsrc),
    ("RSRCROLE", resources::rsrcrole),
    ("RSRCRATE", resources::rsrcrate),
    ("ROLERATE", resources::rolerate),
    ("RSRCCURVDATA", resources::rsrccurvdata),
    ("PROJEST", wbs::projest),
    ("TASK", task::task),
    ("TASKFIN", period_tables::taskfin),
    ("TASKPRED", relationships::taskpred),
    ("TASKRSRC", resources::taskrsrc),
    ("PROJCOST", expenses::expenses),
    ("TASKACTV", codes::taskactv),
    ("TASKPROC", steps::taskproc),
    ("WBSMEMO", memo_tables::wbsmemo),
    ("TASKMEMO", memo_tables::taskmemo),
    ("UDFVALUE", udf::udfvalue),
    ("PROJPCAT", enterprise_codes::projpcat),
    ("RSRCRCAT", enterprise_codes::rsrcrcat),
    ("ROLERCAT", enterprise_codes::rolercat),
    ("ASGNMNTACAT", enterprise_codes::asgnmntacat),
    ("TRSRCFIN", period_tables::trsrcfin),
    ("WBSRSRC", period_tables::wbsrsrc),
    ("WBSRSRC_QTY", period_tables::wbsrsrc_qty),
    ("RISKTYPE", risk_tables::risktype),
    ("PROJRISK", risk_tables::prorisk),
    ("TASKRISK", risk_tables::taskrisk),
    ("THRSPARM", threshold_tables::thrsparm),
    ("PROJTHRS", threshold_tables::projthrs),
    ("PROJISSU", issue_tables::projissu),
];

/// Append every table, in registry order, to the XER lines.
pub(super) fn write_tables(ctx: &Ctx, lines: &mut Vec<String>) -> Result<(), String> {
    for (name, build) in TABLES {
        table(lines, name, build(ctx)?);
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn all_registered_project_tables_are_listed_in_the_vendor_map() {
    for (name, _) in TABLES {
        assert!(*name == "FINTMPL" || *name == "WBSRSRC" || crate::xer_structure::is_vendor_table(name), "{name}");
    }
}
