//! The file a project came from, for somebody who may not see everything. A project keeps that file whole (an XER, or SAM's
//! XER-shaped form of an XML), so a server that hides costs has to take them out of it too before it sends the project.
//!
//! Whole tables that are about money lose their rows, amounts elsewhere become 0, and what SAM keeps of an XML in its own words
//! (the original file among it) goes, because nothing in it is sorted by meaning. Everything a schedule is calculated from
//! stays as it was. A file that is not laid out as expected is refused, never sent as it is.
use sam_domain::{privileges::Visibility, sha256, workspace::XerSource};
use std::collections::BTreeSet;

/// Expenses, budgets, funding, cost accounts, and past period actuals (which hold earned value).
const MONEY_TABLES: [&str; 11] = ["PROJCOST", "PROJFUND", "FUNDSRC", "BUDGCHNG", "WBSBUDG", "SPENDPLN", "TASKFIN", "TRSRCFIN", "TASKSUM", "TRSRCSUM", "COSTTYPE"];
const ACCOUNTS: &str = "ACCOUNT";
/// SAM's own tables that repeat parts of the original file as they were.
const AS_IT_WAS: [&str; 3] = [crate::xml_import::XML_TABLE, crate::xml_import::UNKNOWN_TABLE, "SAMMSPDATA"];

/// A column that holds an amount: target_cost, cost_per_qty3, bcwp. Not one that says how a cost is counted (a flag, a type)
/// or how likely one is.
fn is_amount(column: &str) -> bool {
    matches!(column, "bcwp" | "bcws") || ((column.contains("cost") || column.contains("price")) && !["_flag", "_type", "_id", "_prblty"].iter().any(|end| column.ends_with(end)))
}

/// What a threshold is set at and what an issue was raised for. The file has these for costs and dates alike.
fn is_limit(table: &str, column: &str) -> bool { matches!(table, "PROJTHRS" | "PROJISSU") && matches!(column, "lo_parm_value" | "hi_parm_value" | "issue_value") }

fn cells(line: &str) -> Vec<&str> { line.split('\t').collect() }

/// Resources, their prices and what they are assigned to.
const RESOURCE_TABLES: [&str; 12] = ["RSRC", "RSRCRATE", "RSRCROLE", "RSRCCURVDATA", "RSRCRCAT", "RSRCLEVELLIST", "RCATTYPE", "RCATVAL", "TASKRSRC", "TRSRCFIN", "TRSRCSUM", "ROLERATE"];

/// `source` without what `sees` hides: costs, proficiency, resources (all of them where only some are shown, because the file
/// has its own numbers for them). Its checksum is that of what it holds now.
pub fn for_reader(source: &XerSource, sees: &Visibility) -> Result<XerSource, String> {
    let resources = sees.resources && sees.roots.is_all();
    // The marks and names of the format are plain ASCII in either encoding, so the text is cut as bytes stand for themselves.
    let text: String = source.bytes.iter().map(|b| char::from(*b)).collect();
    let body = text.strip_prefix("\u{ef}\u{bb}\u{bf}").unwrap_or(&text);
    if !body.starts_with("ERMHDR") && !body.starts_with("%T\t") {
        return Err("The file this project came from is not laid out as SAM expects, so nothing can be taken out of it.".into());
    }
    let money_fields = money_fields(&text);
    let mut out = String::with_capacity(text.len());
    let (mut table, mut columns, mut in_row): (&str, Vec<&str>, bool) = ("", Vec::new(), true);
    for whole in text.split_inclusive('\n') {
        let line = whole.trim_end_matches(['\n', '\r']);
        let end = &whole[line.len()..];
        if let Some(name) = line.strip_prefix("%T\t") {
            (table, columns, in_row) = (name.trim_end(), Vec::new(), true);
        } else if let Some(names) = line.strip_prefix("%F\t") {
            columns = cells(names);
        } else if let Some(values) = line.strip_prefix("%R\t") {
            let mut row = cells(values);
            let at = |name: &str| columns.iter().position(|column| *column == name);
            let money_field = table == "UDFVALUE" && at("udf_type_id").and_then(|at| row.get(at)).is_some_and(|id| money_fields.contains(id));
            in_row = !(AS_IT_WAS.contains(&table) || (!sees.costs && (MONEY_TABLES.contains(&table) || table == ACCOUNTS || money_field))
                || (!resources && RESOURCE_TABLES.contains(&table)) || (!sees.proficiency && table == "RSRCROLE"));
            if in_row {
                for (value, column) in row.iter_mut().zip(&columns) {
                    if !sees.proficiency && *column == "skill_level" { *value = ""; }
                    if sees.costs { continue; }
                    if *column == "acct_id" || is_limit(table, column) { *value = ""; }
                    else if is_amount(column) && !value.is_empty() { *value = "0"; }
                }
                out.push_str("%R\t");
                out.push_str(&row.join("\t"));
                out.push_str(end);
                continue;
            }
        }
        // A line that begins with no mark goes on with the row before it.
        if (AS_IT_WAS.contains(&table) && !line.starts_with("%E")) || (!in_row && !line.starts_with("%T\t") && !line.starts_with("%F\t") && !line.starts_with("%E")) { continue; }
        out.push_str(whole);
    }
    let bytes: Vec<u8> = out.chars().map(|c| c as u8).collect();
    Ok(XerSource { encoding: source.encoding.clone(), sha256: sha256(&bytes), bytes })
}

/// The user defined fields that hold an amount.
fn money_fields(text: &str) -> BTreeSet<&str> {
    let (mut found, mut inside, mut columns) = (BTreeSet::new(), false, Vec::new());
    for line in text.lines() {
        if let Some(name) = line.strip_prefix("%T\t") { inside = name.trim_end() == "UDFTYPE"; }
        else if !inside { continue; }
        else if let Some(names) = line.strip_prefix("%F\t") { columns = cells(names); }
        else if let Some(values) = line.strip_prefix("%R\t") {
            let row = cells(values);
            let value = |name: &str| columns.iter().position(|column| *column == name).and_then(|at| row.get(at)).copied();
            if value("logical_data_type") == Some("FT_MONEY") && let Some(id) = value("udf_type_id") { found.insert(id); }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn without_costs(source: &XerSource) -> Result<XerSource, String> { for_reader(source, &Visibility { costs: false, ..Visibility::full() }) }
    fn source(text: &str) -> XerSource { XerSource { encoding: "windows1252".into(), sha256: sha256(text.as_bytes()), bytes: text.as_bytes().to_vec() } }

    #[test]
    fn amounts_go_and_the_schedule_stays() {
        let file = "ERMHDR\t22.12\t2027-01-04\r\n%T\tACCOUNT\r\n%F\tacct_id\tacct_name\r\n%R\t7\tSteel\r\n%T\tUDFTYPE\r\n%F\tudf_type_id\tudf_type_name\tlogical_data_type\r\n%R\t1\tBonus\tFT_MONEY\r\n%R\t2\tArea\tFT_TEXT\r\n\
            %T\tTASKRSRC\r\n%F\ttaskrsrc_id\tacct_id\ttarget_qty\ttarget_cost\tcost_per_qty\tcost_qty_link_flag\tcost_per_qty_source_type\r\n%R\t1\t7\t80\t4000.55\t50.01\tY\tST_Rsrc\r\n%R\t2\t\t8\t\t\tN\tST_Custom\r\n\
            %T\tPROJCOST\r\n%F\tcost_item_id\tcost_name\ttarget_cost\r\n%R\t1\tCrane\t777.77\r\nhire\r\n%T\tTASK\r\n%F\ttask_id\ttarget_drtn_hr_cnt\r\n%R\t9\t80\r\n\
            %T\tUDFVALUE\r\n%F\tudf_type_id\tudf_number\tudf_text\r\n%R\t1\t123.45\t\r\n%R\t2\t\tEast\r\n%E\r\n";
        let shown = without_costs(&source(file)).unwrap();
        let text = String::from_utf8(shown.bytes.clone()).unwrap();
        assert_eq!(shown.sha256, sha256(&shown.bytes));
        for hidden in ["4000", "50.01", "777", "Crane", "hire", "123.45", "Steel"] { assert!(!text.contains(hidden), "{hidden}: {text}"); }
        for kept in ["%R\t1\t\t80\t0\t0\tY\tST_Rsrc\r\n", "%R\t2\t\t8\t\t\tN\tST_Custom\r\n", "%T\tTASK\r\n%F\ttask_id\ttarget_drtn_hr_cnt\r\n%R\t9\t80\r\n", "%R\t2\t\tEast\r\n", "%T\tPROJCOST\r\n%F\t", "%E\r\n"] {
            assert!(text.contains(kept), "{kept:?}: {text}");
        }
        assert_eq!(without_costs(&shown).unwrap().bytes, shown.bytes, "nothing is left to take out");
    }

    #[test]
    fn letters_of_either_encoding_come_back_as_they_were_and_another_file_is_refused() {
        let mut bytes = b"ERMHDR\t22.12\r\n%T\tTASK\r\n%F\ttask_name\r\n%R\tB\xe9ton\r\n%E\r\n".to_vec();
        let kept = without_costs(&XerSource { encoding: "windows1252".into(), sha256: sha256(&bytes), bytes: bytes.clone() }).unwrap();
        assert_eq!(kept.bytes, bytes);
        bytes = "ERMHDR\t22.12\r\n%T\tTASK\r\n%F\ttask_name\r\n%R\tBéton 混凝土\r\n%E\r\n".as_bytes().to_vec();
        assert_eq!(without_costs(&XerSource { encoding: "utf8".into(), sha256: sha256(&bytes), bytes: bytes.clone() }).unwrap().bytes, bytes);
        assert!(without_costs(&source("<?xml version=\"1.0\"?><PlannedLaborCost>5</PlannedLaborCost>")).is_err());
    }

    #[test]
    fn hidden_resources_and_proficiency_go_too() {
        let file = "ERMHDR\t22.12\r\n%T\tRSRC\r\n%F\trsrc_id\trsrc_name\r\n%R\t1\tAnn Smith\r\n%T\tRSRCROLE\r\n%F\trsrc_id\tskill_level\r\n%R\t1\t3\r\n%T\tTASKRSRC\r\n%F\trsrc_id\tskill_level\ttarget_cost\r\n%R\t1\t3\t55.5\r\n%E\r\n";
        let shown = |sees: &Visibility| String::from_utf8(for_reader(&source(file), sees).unwrap().bytes).unwrap();
        let no_resources = shown(&Visibility { resources: false, ..Visibility::full() });
        assert!(!no_resources.contains("Ann") && !no_resources.contains("%R"), "{no_resources}");
        let no_levels = shown(&Visibility { proficiency: false, ..Visibility::full() });
        assert!(no_levels.contains("Ann Smith") && no_levels.contains("%R\t1\t\t55.5\r\n") && !no_levels.contains("%R\t1\t3"), "{no_levels}");
    }

    #[test]
    fn an_xmls_own_words_do_not_stay() {
        let file = format!("ERMHDR\t22.12\r\n%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%T\t{}\r\n%F\txml_sha256\txml_bytes\txml_base64\r\n%R\tab\t2\tQUJD\r\n%T\tTASK\r\n%F\ttask_id\r\n%R\t9\r\n%T\t{}\r\n%F\tpath\ttext\r\n%R\tProject\t<PlannedLaborCost>7171\r\nmore</PlannedLaborCost>\r\n%E\r\n", crate::xml_import::XML_TABLE, crate::xml_import::UNKNOWN_TABLE);
        let text = String::from_utf8(without_costs(&source(&file)).unwrap().bytes).unwrap();
        assert!(!text.contains("QUJD") && !text.contains("SAMXML") && !text.contains("7171") && !text.contains("more") && text.ends_with("%T\tPROJECT\r\n%F\tproj_id\r\n%R\t1\r\n%T\tTASK\r\n%F\ttask_id\r\n%R\t9\r\n%E\r\n"), "{text}");
    }
}
