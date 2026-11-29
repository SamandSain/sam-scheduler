//! WBS resource quantities by financial period from an XER: WBSRSRC_QTY joined to WBSRSRC.
//!
//! Source: The standard XER Data Map Guide lists WBSRSRC_QTY with seven columns and no parent key; the 26.4 database schema
//! so the join, the meaning of the two financial buckets (`fin_dates_id1/2`, `fin_qty1/2`), the date spelling and
//! zero versus blank are all unverified. A bucket that cannot be joined or read is never
//! typed and never dropped silently: the retained XER keeps it byte for byte, and `notes` count it.
//!
//! The result is finance records the caller saves through the reviewed finance Preview and Commit. They hold planned
//! quantities only: assignment actuals, spreads and calculations are untouched.
use crate::XerDocument;
use sam_domain::finance::{Record, WbsQtyRow};
use std::collections::BTreeMap;

pub struct Imported {
    pub records: Vec<Record>,
    pub notes: Vec<String>,
}

fn plain_id(text: &str) -> bool {
    !text.is_empty() && text.len() <= 40 && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// `YYYY-MM-DD` from a date cell written `YYYY-MM-DD` or `YYYY-MM-DD 00:00`; anything else is not typed.
fn day(text: &str) -> Option<String> {
    let text = text.trim();
    let date = match text.split_once(' ') {
        None => text,
        Some((d, "00:00")) | Some((d, "00:00:00")) => d,
        Some(_) => return None,
    };
    let parsed = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    (parsed.format("%Y-%m-%d").to_string() == date).then(|| date.to_owned())
}

fn lookup(xer: &XerDocument, table: &str, key: &str, value: &str) -> BTreeMap<String, String> {
    let Ok(t) = xer.table(table) else { return BTreeMap::new() };
    let (Ok(k), Ok(v)) = (t.field(key), t.field(value)) else { return BTreeMap::new() };
    t.rows.iter().map(|r| (r[k].clone(), r[v].clone())).collect()
}

/// Read WBSRSRC_QTY of `xer` as SAM finance records, one per WBS and resource (or role).
pub fn from_xer(xer: &XerDocument) -> Result<Imported, String> {
    let table = xer.table("WBSRSRC_QTY").map_err(|_| "The XER file holds no WBSRSRC_QTY table.".to_string())?;
    let at = |name: &str| table.fields.iter().position(|f| f == name);
    let wbs_names = lookup(xer, "PROJWBS", "wbs_id", "wbs_short_name");
    let resources = lookup(xer, "RSRC", "rsrc_id", "rsrc_short_name");
    let roles = lookup(xer, "ROLES", "role_id", "role_short_name");
    // wbsrsrc_id -> (wbs short name, resource short name, role short name), when WBSRSRC gives the join.
    let mut joins: BTreeMap<String, (String, String, String)> = BTreeMap::new();
    if let Ok(t) = xer.table("WBSRSRC") {
        if let (Ok(id), Ok(wbs)) = (t.field("wbsrsrc_id"), t.field("wbs_id")) {
            let (rsrc, role) = (t.field("rsrc_id").ok(), t.field("role_id").ok());
            let cell = |row: &Vec<String>, i: Option<usize>| i.and_then(|i| row.get(i)).cloned().unwrap_or_default();
            for row in &t.rows {
                joins.insert(
                    row[id].clone(),
                    (
                        wbs_names.get(&row[wbs]).cloned().unwrap_or_default(),
                        resources.get(&cell(row, rsrc)).cloned().unwrap_or_default(),
                        roles.get(&cell(row, role)).cloned().unwrap_or_default(),
),
);
            }
        }
    }
    let mut grouped: BTreeMap<(String, Option<String>, Option<String>), Vec<WbsQtyRow>> = BTreeMap::new();
    let mut opaque = 0usize;
    for row in &table.rows {
        let cell = |name: &str| at(name).and_then(|i| row.get(i)).map_or("", |s| s.trim());
        let typed = (|| {
            let (wbs, rsrc, role) = joins.get(cell("wbsrsrc_id"))?;
            if !plain_id(wbs) || (plain_id(rsrc) == plain_id(role)) {
                return None;
            }
            let bucket = WbsQtyRow {
                week_start: day(cell("week_start"))?,
                month_start: day(cell("month_start"))?,
                qty: {
                    sam_domain::costs::decimal(cell("qty")).ok()?;
                    cell("qty").to_owned()
                },
                qty1: Some(cell("fin_qty1")).filter(|q| !q.is_empty() && sam_domain::costs::decimal(q).is_ok()).map(str::to_owned),
                qty2: Some(cell("fin_qty2")).filter(|q| !q.is_empty() && sam_domain::costs::decimal(q).is_ok()).map(str::to_owned),
                period_id1: None,
                period_id2: None,
                // Every cell as written, so the file's own IDs and any unfamiliar column survive.
                source: table.fields.iter().enumerate().map(|(i, f)| (f.clone(), row.get(i).cloned().unwrap_or_default())).collect(),
            };
            Some((wbs.clone(), plain_id(rsrc).then(|| rsrc.clone()), plain_id(role).then(|| role.clone()), bucket))
        })();
        match typed {
            Some((wbs, rsrc, role, bucket)) => grouped.entry((wbs, rsrc, role)).or_default().push(bucket),
            None => opaque += 1,
        }
    }
    let mut notes = Vec::new();
    if opaque > 0 {
        notes.push(format!(
            "{opaque} WBSRSRC_QTY row(s) could not be joined to a WBS and one resource or role, or have a blank or unreadable quantity or an unreadable bucket date; they are not typed here and stay in the retained XER."
));
    }
    if grouped.values().flatten().any(|b| b.qty1.is_some() || b.qty2.is_some()) {
        notes.push("fin_qty1/fin_qty2 are kept with their fin_dates_id1/2 as written; linking them to SAM financial periods is not done on import (the meaning of the two buckets is unverified).".into());
    }
    let records = grouped
.into_iter()
.map(|((wbs_id, resource_id, role_id), rows)| Record::WbsResourceQty { wbs_id, resource_id, role_id, rows })
.collect();
    Ok(Imported { records, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextEncoding;

    fn xer_of(extra: &str) -> XerDocument {
        let text = format!("ERMHDR\t22.12\t2026-11-19\tProject\tx\tx\tdb\tx\tUSD\r\n{extra}%E\r\n");
        XerDocument::parse(text.into_bytes(), TextEncoding::Utf8).unwrap()
    }

    const JOIN: &str = "%T\tPROJWBS\r\n%F\twbs_id\twbs_short_name\r\n%R\t10\tW1\r\n%R\t11\tW2\r\n\
        %T\tRSRC\r\n%F\trsrc_id\trsrc_short_name\r\n%R\t7\tPAT\r\n%R\t8\tLEE\r\n\
        %T\tWBSRSRC\r\n%F\twbsrsrc_id\twbs_id\trsrc_id\trole_id\r\n%R\t1\t10\t7\t\r\n%R\t2\t10\t8\t\r\n%R\t3\t11\t7\t\r\n";

    #[test]
    fn buckets_group_by_wbs_and_resource_and_keep_both_financial_buckets() {
        let file = format!("{JOIN}%T\tWBSRSRC_QTY\r\n%F\twbsrsrc_id\tweek_start\tmonth_start\tqty\tfin_dates_id1\tfin_qty1\tfin_dates_id2\tfin_qty2\textra\r\n\
            %R\t1\t2026-03-02 00:00\t2026-03-01 00:00\t12.5\t9001\t8\t9002\t4.5\tx\r\n\
            %R\t1\t2026-03-09 00:00\t2026-03-01 00:00\t10\t\t\t\t\t\r\n\
            %R\t2\t2026-03-02 00:00\t2026-03-01 00:00\t3\t\t\t\t\t\r\n");
        let got = from_xer(&xer_of(&file)).unwrap();
        assert_eq!(got.records.len(), 2);
        let Record::WbsResourceQty { wbs_id, resource_id, rows, .. } = &got.records[0] else { panic!() };
        assert_eq!((wbs_id.as_str(), resource_id.as_deref(), rows.len()), ("W1", Some("LEE"), 1));
        let Record::WbsResourceQty { rows, .. } = &got.records[1] else { panic!() };
        assert_eq!((rows[0].qty.as_str(), rows[0].qty1.as_deref(), rows[0].qty2.as_deref()), ("12.5", Some("8"), Some("4.5")));
        assert_eq!((rows[0].source["fin_dates_id1"].as_str(), rows[0].source["extra"].as_str()), ("9001", "x"));
    }

    #[test]
    fn an_unjoined_or_blank_bucket_is_counted_and_never_typed() {
        let file = format!("{JOIN}%T\tWBSRSRC_QTY\r\n%F\twbsrsrc_id\tweek_start\tmonth_start\tqty\r\n\
            %R\t99\t2026-03-02 00:00\t2026-03-01 00:00\t1\r\n%R\t1\t2026-03-02 00:00\t2026-03-01 00:00\t\r\n%R\t1\t2026-03-02 09:30\t2026-03-01 00:00\t1\r\n");
        let got = from_xer(&xer_of(&file)).unwrap();
        assert!(got.records.is_empty());
        assert!(got.notes[0].starts_with("3 WBSRSRC_QTY"));
        assert!(from_xer(&xer_of("%T\tCURRTYPE\r\n%F\tcurr_id\r\n%R\t1\r\n")).is_err());
    }
}
