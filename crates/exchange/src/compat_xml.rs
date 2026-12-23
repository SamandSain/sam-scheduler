//! The 25.12 release XML (XML, APIBusinessObjects, the V25.12 namespace) written
//! from a standard-form XER: SAM's own XER export of the project (calculated after Schedule, otherwise
//! inputs), so every value is the one SAM writes to XER and the XML adds only the standard XML rules
//!.
//!
//! Every rule below was derived from the 25.12 release's own XER and XML exports of the same scheduled
//! cases were not read). Converting the standard XER with these rules gives the standard XML element for element
//! in all 204, except values the standard database makes (the Project GUID issues on each import, the
//! seconds of DateAdded the XER does not carry) and the last of 15 digits of Duration % Complete on
//! 17 of 5,474 activities (the standard floating-point path); 8 files are byte-identical and the rest differ
//! only in the standard collection order, which follows its database and no rule these files show.
//!
//! - Document: UTF-8 without a byte order mark, CRLF lines, two-space indent, no newline after the
//!   root. Root order: ProjectList, DisplayCurrency, Currency, OBS, non-project calendars,
//!   FinancialPeriodTemplate, Project. A Project holds its project calendars, WBS, Activity,
//!   Relationship and ScheduleOptions in that order, each collection in XER (ObjectId) order.
//! - Fields: every field of an element in ordinal (ASCII) order, sub-elements after them. An empty
//!   value is `xsi:nil="true"` for dates, references and numbers the standard behaviour leaves unset, `<X />` for empty
//!   text. The top-level Project's Id and Name are CDATA; text escapes &, < and >.
//! - Values: dates `YYYY-MM-DDTHH:MM:SS`; flags 1/0; numbers at 15 significant digits; ObjectIds are
//!   the XER IDs; GUIDs are the XER base64 GUID in the standard `{XXXXXXXX-...}` form; codes as the standard names.
//! - Calendars: Sunday to Saturday StandardWorkHours, each shift a WorkTime whose Finish is one
//!   minute before the XER finish (18:00 is 17:59:00, midnight 23:59:00), a nonworking day
//!   `<WorkTime xsi:nil="true" />`; HolidayOrExceptions only when there are exceptions, in file order.
//! - Activity durations the standard behaviour computes for XML: Actual Duration is the working time on the activity's
//!   calendar from Actual Start to Actual Finish, or to the Data Date while in progress (to the
//!   remaining start when the activity started at or after the Data Date); At Completion Duration
//!   from Start (actual or remaining) to Finish (actual or remaining). Where the start is not on a
//!   half hour and the end is on a half hour at a shift start or in nonworking time, counts the
//!   start's part-hour too.
//!   Duration % Complete is (Planned - Remaining) / Planned within 0..1, a zero-duration activity
//!   1 when complete; Units % Complete is actual over at-completion units, a zero-unit activity 1
//!   when complete (labor) and 0 (nonlabor). Labor and nonlabor costs are sums of the activity's
//!   assignment rows by resource type: no captured case has assignments, so they are unverified.
//!
//! Resources, rates, roles, curves, units of measure, cost accounts, expense categories, notebook topics, resource
//! assignments, expenses and project / WBS notes are written as the 25.12 release writes them (xchgacct, `resources.rs`, from
//! The 25.12 release's own XER and XML export pairs). Tables no captured XML carries (project and resource codes, user fields and
//! the like) are not written; `Written::not_written` names them.
//!
//! Activity steps: TASKPROC rows are written as the standard ActivityStep elements after the
//! activities and before the relationships (XML's Project order: Activity, ResourceAssignment,
//! ActivityExpense, ActivityNote, ActivityStep, Relationship), so a step's description reaches the standard behaviour.
//! No XML export with steps has been captured yet (reference cases): the field names are the standard API
//! names for ActivityStep, written in this writer's ordinal order; Description carries the proc_descr
//! memo (the standard HTML) as text and PercentComplete XML's 0..1 fraction of complete_pct.
//!
//! Risks (gapsF2b): with the project's risks given (`from_xer_with_risks`), each PRORISK row is written as the standard Risk
//! element and each activity link as an ActivityRisk, after the relationships (the schema's Project order: Relationship,
//!..., Risk, ActivityRisk). The fields are RiskType's of refapibo 22.12 (`risk_xml.rs`): levels are written by the standard
//! label (Very High... Negligible) when the scoring matrix's label is one of them, texts are cut to the schema's
//! lengths (named in `not_written`). No XML export with risks has been captured yet (reference cases).
//!
//! Activity codes: ACTVTYPE, ACTVCODE and TASKACTV are written as the standard ActivityCodeType, ActivityCode and each
//! Activity's Code children, in the places XML schema gives them (refapibo.xsd, copy in
//! calendars, Project types and values in the Project after its WBS and before its activities. Scope is Global, EPS
//! (with EPSObjectId, the XER proj_id of the EPS node) or Project (with ProjectObjectId); the field names are the ones
//! SAM's XML import reads (xml_import/codes.rs), each element's fields in this writer's ordinal order. No XML
//! export with activity codes has been captured yet (reference cases): fields the standard behaviour adds (CodeTypeName, CodeTypeScope, dates
//! and users) are not written. A value's colour is written as `#RRGGBB` (xchgacct; the 25.12 release's export shows it).
use crate::{Table, XerDocument, project_import::calendar, xer_calculated::compat_number};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use sam_domain::schedule::DatedCalendarOverride;
use std::collections::{BTreeMap, BTreeSet};

/// Resources, roles, curves, cost accounts, assignments, expenses and notebook topics (xchgacct).
mod resources;

type Result<T> = std::result::Result<T, String>;
type Row = BTreeMap<String, String>;

pub const NAMESPACE: &str = concat!(crate::xml_ns_prefix!(), "25.12/API/BusinessObjects");
pub const PROFILE: &str = "xml-25.12-from-xer-v1";

/// The XML and what it leaves out.
pub struct Written {
    pub bytes: Vec<u8>,
    pub not_written: Vec<String>,
}

/// TASK columns the writer reads (schemacov): a populated TASK column outside this list is named in `not_written`.
const TASK_READ: &[&str] = &["act_end_date","act_equip_qty","act_ot_cost","act_reg_cost","act_start_date","act_this_per_cost","act_work_qty","actv_code_type","actv_code_type_id","actv_code_type_scope","actv_short_len","auto_compute_act_flag","clndr_id","complete_pct_type","cstr_date","cstr_date2","cstr_type","cstr_type2","duration_type","est_wt","expect_end_date","external_early_start_date","external_late_end_date","guid","phys_complete_pct","priority_type","proj_id","reend_date","rem_late_end_date","rem_late_start_date","remain_cost","remain_drtn_hr_cnt","remain_equip_qty","remain_work_qty","restart_date","resume_date","rev_fdbk_flag","risk_type","risk_type_id","rsrc_id","rsrc_type","seq_num","status_code","super_flag","suspend_date","target_cost","target_drtn_hr_cnt","target_end_date","target_start_date","task_code","task_id","task_name","task_type","wbs_id"];

/// The tables this writer turns into XML; any other table with rows is named in `not_written`.
const WRITTEN: &[&str] = &[
    "CURRTYPE", "FINTMPL", "OBS", "PROJECT", "CALENDAR", "SCHEDOPTIONS", "PROJWBS", "TASK", "TASKPRED", "TASKPROC", "ACTVTYPE", "ACTVCODE",
    "TASKACTV",
];

/// XML's Scope label of an XER actv_code_type_scope.
fn code_scope(scope: &str) -> &'static str {
    match scope {
        "AS_Global" => "Global",
        "AS_EPS" => "EPS",
        _ => "Project",
    }
}

/// An ActivityCodeType element's fields.
fn code_type_fields(t: &Row, pid: &str) -> BTreeMap<&'static str, V> {
    let scope = code_scope(g(t, "actv_code_type_scope"));
    let mut fields = BTreeMap::from([
        ("IsSecureCode", flag(match g(t, "super_flag") { "" => "N", v => v })),
        ("Length", opt(g(t, "actv_short_len"))),
        ("Name", text(g(t, "actv_code_type"))),
        ("ObjectId", text(g(t, "actv_code_type_id"))),
        ("Scope", text(scope)),
        ("SequenceNumber", opt(g(t, "seq_num"))),
    ]);
    match scope {
        "EPS" => {
            fields.insert("EPSObjectId", opt(g(t, "proj_id")));
        }
        "Project" => {
            fields.insert("ProjectObjectId", text(pid));
        }
        _ => {}
    }
    fields
}

/// An ActivityCode (code value) element's fields.
fn code_value_fields(v: &Row) -> BTreeMap<&'static str, V> {
    BTreeMap::from([
        ("CodeTypeObjectId", text(g(v, "actv_code_type_id"))),
        ("CodeValue", text(g(v, "short_name"))),
        // The standard XML colour is `#RRGGBB` for the XER's `RRGGBB`, nil when
        // the value has none (xchgacct).
        ("Color", match g(v, "color") { "" => V::Nil, c => text(&format!("#{}", c.trim_start_matches('#').to_ascii_uppercase())) }),
        ("Description", text(g(v, "actv_code_name"))),
        ("ObjectId", text(g(v, "actv_code_id"))),
        ("ParentObjectId", opt(g(v, "parent_actv_code_id"))),
        ("SequenceNumber", opt(g(v, "seq_num"))),
    ])
}

enum V {
    Nil,
    Text(String),
    CData(String),
}

/// The key a row of `rows` carries for its table, so `g` can record which columns the writer looked at (schemacov3).
const TABLE_TAG: &str = "\u{1}table";

thread_local! {
    /// Table -> columns the writer read since the last `from_xer` began.
    static READ_COLUMNS: std::cell::RefCell<std::collections::HashMap<String, std::collections::HashSet<String>>> = Default::default();
}

fn g<'a>(row: &'a Row, field: &str) -> &'a str {
    if let Some(table) = row.get(TABLE_TAG) {
        READ_COLUMNS.with(|read| {
            let mut read = read.borrow_mut();
            let columns = read.entry(table.clone()).or_default();
            if !columns.contains(field) {
                columns.insert(field.to_owned());
            }
        });
    }
    row.get(field).map(String::as_str).unwrap_or("")
}

fn rows(xer: &XerDocument, name: &str) -> Vec<Row> {
    xer.table(name)
.map(|t| {
            t.rows
.iter()
.map(|r| {
                    let mut row: Row = t.fields.iter().cloned().zip(r.iter().cloned()).collect();
                    row.insert(TABLE_TAG.to_owned(), name.to_owned());
                    row
                })
.collect()
        })
.unwrap_or_default()
}

/// A note per table the writer looked at naming the columns that hold a value in the XER and that it never read (so the
/// XML has no element for them here), by table in file order. A populated column is named, never dropped without a word
/// (schemacov3).
fn unread_column_notes(xer: &XerDocument, skip: &[&str]) -> Vec<String> {
    READ_COLUMNS.with(|read| {
        let read = read.borrow();
        xer.tables
.iter()
.filter(|table| !skip.contains(&table.name.as_str()))
.filter_map(|table| {
                let columns = read.get(&table.name)?;
                let unread: Vec<&str> = table
.fields
.iter()
.enumerate()
.filter(|(i, field)| !columns.contains(field.as_str()) && table.rows.iter().any(|r| r.get(*i).is_some_and(|v| !v.is_empty())))
.map(|(_, field)| field.as_str())
.collect();
                (!unread.is_empty()).then(|| {
                    format!("{}: columns with values the XML has no element for here, so they are not written: {}.", table.name, unread.join(", "))
                })
            })
.collect()
    })
}

fn text(v: &str) -> V {
    V::Text(v.to_owned())
}
fn opt(v: &str) -> V {
    if v.is_empty() { V::Nil } else { text(v) }
}
fn date(v: &str) -> V {
    if v.is_empty() { V::Nil } else { V::Text(format!("{}:00", v.replacen(' ', "T", 1))) }
}
/// A date the standard behaviour writes as empty text rather than nil (Activity Start and Finish).
fn date_or_empty(v: &str) -> V {
    if v.is_empty() { text("") } else { date(v) }
}
fn flag(v: &str) -> V {
    match v {
        "Y" => text("1"),
        "N" => text("0"),
        "" => V::Nil,
        other => text(other),
    }
}
fn number(x: f64) -> V {
    V::Text(compat_number(x))
}
/// A number cell; `empty` is what the standard behaviour writes for a blank cell.
fn num(v: &str, empty: V) -> V {
    if v.is_empty() {
        return empty;
    }
    v.parse::<f64>().ok().filter(|x| x.is_finite()).map_or_else(|| text(v), number)
}
/// Hours written as a whole number of minutes (at most six decimals), the only form SAM's own XML reader admits for a
/// duration; a value finer than a minute is rounded to the nearest minute.
fn whole_minutes(v: &str) -> V {
    let hours = value(v);
    text(&sam_domain::work_time::format_minutes((hours * 60.0).round() as i64))
}
fn value(v: &str) -> f64 {
    v.parse::<f64>().ok().filter(|x| x.is_finite()).unwrap_or(0.0)
}
fn choice(map: &[(&str, &str)], v: &str) -> V {
    if v.is_empty() {
        return V::Nil;
    }
    text(map.iter().find(|(code, _)| *code == v).map_or(v, |(_, name)| name))
}

const TASK_TYPE: &[(&str, &str)] = &[("TT_Task", "Task Dependent"), ("TT_Rsrc", "Resource Dependent"), ("TT_Mile", "Start Milestone"), ("TT_FinMile", "Finish Milestone"), ("TT_LOE", "Level of Effort"), ("TT_WBS", "WBS Summary")];
const DURATION_TYPE: &[(&str, &str)] = &[("DT_FixedDUR2", "Fixed Duration and Units"), ("DT_FixedDrtn", "Fixed Duration and Units/Time"), ("DT_FixedQty", "Fixed Units"), ("DT_FixedRate", "Fixed Units/Time")];
const PERCENT_TYPE: &[(&str, &str)] = &[("CP_Drtn", "Duration"), ("CP_Phys", "Physical"), ("CP_Units", "Units")];
const STATUS: &[(&str, &str)] = &[("TK_NotStart", "Not Started"), ("TK_Active", "In Progress"), ("TK_Complete", "Completed")];
const CONSTRAINT: &[(&str, &str)] = &[("CS_MSO", "Start On"), ("CS_MSOA", "Start On or After"), ("CS_MSOB", "Start On or Before"), ("CS_MEO", "Finish On"), ("CS_MEOA", "Finish On or After"), ("CS_MEOB", "Finish On or Before"), ("CS_MANDSTART", "Mandatory Start"), ("CS_MANDFIN", "Mandatory Finish"), ("CS_ALAP", "As Late As Possible")];
const PRIORITY: &[(&str, &str)] = &[("PT_Top", "Top"), ("PT_High", "High"), ("PT_Normal", "Normal"), ("PT_Low", "Low"), ("PT_Lowest", "Lowest")];
const LINK: &[(&str, &str)] = &[("PR_FS", "Finish to Start"), ("PR_SS", "Start to Start"), ("PR_FF", "Finish to Finish"), ("PR_SF", "Start to Finish")];
const FLOAT_TYPE: &[(&str, &str)] = &[("FT_Min", "Smallest of Start Float and Finish Float"), ("FT_SS", "Start Float = Late Start - Early Start"), ("FT_FF", "Finish Float = Late Finish - Early Finish"),
    // FT_Start and FT_Total are read as Finish Float (project_import), so they are written as it.
    ("FT_Start", "Finish Float = Late Finish - Early Finish"), ("FT_Total", "Finish Float = Late Finish - Early Finish")];
const LAG_CALENDAR: &[(&str, &str)] = &[("rcal_Predecessor", "Predecessor Activity Calendar"), ("rcal_Successor", "Successor Activity Calendar"), ("rcal_24Hour", "24 Hour Calendar"), ("rcal_ProjDefault", "Project Default Calendar")];
const CRITICAL: &[(&str, &str)] = &[("CT_TotFloat", "Critical Float"), ("CT_DrivPath", "Longest Path")];
/// PROJECT.def_qty_type (the project's default price time unit) and the 25.12 release XML's DefaultPriceTimeUnits: Hour in all 399 XER/XML
/// export pairs held; the other names are the XSD's enumeration (schemacov4).
const QUANTITY_TYPE: &[(&str, &str)] = &[("QT_Hour", "Hour"), ("QT_Day", "Day"), ("QT_Week", "Week"), ("QT_Month", "Month"), ("QT_Year", "Year")];
const RATE_TYPE: &[(&str, &str)] = &[("COST_PER_QTY", "Price / Unit"), ("COST_PER_QTY2", "Price / Unit 2"), ("COST_PER_QTY3", "Price / Unit 3"), ("COST_PER_QTY4", "Price / Unit 4"), ("COST_PER_QTY5", "Price / Unit 5")];
const SUMMARY_LEVEL: &[(&str, &str)] = &[("SL_Taskrsrc", "Assignment Level"), ("SL_Task", "Activity Level"), ("SL_WBS", "WBS Level"), ("SL_Project", "Project Level")];
/// PROJWBS.ev_compute_type codes and their XML EarnedValueComputeType text.
pub(crate) const EV_COMPUTE: &[(&str, &str)] = &[("EC_Cmp_pct", "Activity Percent Complete"), ("EC_0_100", "0 / 100"), ("EC_50_50", "50 / 50"), ("EC_User_pct", "Custom Percent Complete"), ("EC_WBS_pct", "WBS Milestones Percent Complete"), ("EC_PctCmp_Spread", "Activity Percent Complete using Resource Curves")];
/// PROJWBS.ev_etc_compute_type codes and their XML EarnedValueETCComputeType text.
pub(crate) const EV_ETC: &[(&str, &str)] = &[("EE_Rem_hr", "ETC = Remaining Cost for Activity"), ("EE_PF_1", "PF = 1"), ("EE_PF_cpi", "PF = 1 / CPI"), ("EE_PF_cpi_spi", "PF = 1 / (CPI * SPI)"), ("EE_PF_user", "PF = Custom Value"), ("EE_PF_spi", "PF = 1 / SPI")];
const WBS_STATUS: &[(&str, &str)] = &[("WS_Open", "Active"), ("WS_Planned", "Planned"), ("WS_Whatif", "What-If"), ("WS_Close", "Inactive")];
const CALENDAR_TYPE: &[(&str, &str)] = &[("CA_Project", "Project"), ("CA_Base", "Global"), ("CA_Rsrc", "Resource")];
const SYMBOL: &[(&str, &str)] = &[(".", "Period"), (",", "Comma"), (" ", "Space")];

/// The standard GUID text for the XER's unpadded base64 GUID (the inverse of `xml_import::xer_guid`).
fn guid(v: &str) -> V {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let encoded = v.trim_end_matches('=');
    if encoded.len() != 22 {
        return opt(v);
    }
    let mut bytes = Vec::with_capacity(17);
    let (mut bits, mut count) = (0u32, 0u32);
    for c in encoded.bytes() {
        let Some(index) = ALPHABET.iter().position(|a| *a == c) else { return opt(v) };
        bits = (bits << 6) | index as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    let Ok(b) = <[u8; 16]>::try_from(&bytes[..16.min(bytes.len())]) else { return opt(v) };
    let hex = |s: &[u8]| s.iter().map(|x| format!("{x:02X}")).collect::<String>();
    V::Text(format!(
        "{{{:08X}-{:04X}-{:04X}-{}-{}}}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        hex(&b[8..10]),
        hex(&b[10..16])
))
}

struct Out(Vec<String>);

impl Out {
    fn line(&mut self, depth: usize, s: String) {
        self.0.push(format!("{}{s}", "  ".repeat(depth)));
    }
    fn leaf(&mut self, depth: usize, name: &str, v: &V) {
        let escape = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let s = match v {
            V::Nil => format!("<{name} xsi:nil=\"true\" />"),
            V::Text(t) | V::CData(t) if t.is_empty() => format!("<{name} />"),
            V::CData(t) if !t.contains("]]>") => format!("<{name}><![CDATA[{t}]]></{name}>"),
            V::Text(t) | V::CData(t) => format!("<{name}>{}</{name}>", escape(t)),
        };
        self.line(depth, s);
    }
    fn object(&mut self, depth: usize, name: &str, attr: &str, fields: &BTreeMap<&str, V>, children: impl FnOnce(&mut Out, usize) -> Result<()>) -> Result<()> {
        self.line(depth, format!("<{name}{attr}>"));
        for (field, v) in fields {
            self.leaf(depth + 1, field, v);
        }
        children(self, depth + 1)?;
        self.line(depth, format!("</{name}>"));
        Ok(())
    }
    fn plain(&mut self, depth: usize, name: &str, fields: &BTreeMap<&str, V>) {
        let _ = self.object(depth, name, "", fields, |_, _| Ok(()));
    }
}

/// One calendar: its shifts as read from clndr_data, and the engine calendar for working time.
struct Cal {
    parsed: calendar::ParsedCalendar,
    engine: sam_domain::schedule::Calendar,
    dated: BTreeMap<NaiveDate, Vec<(i64, i64)>>,
}

fn minutes(hhmm: &str) -> i64 {
    let (h, m) = hhmm.split_once(':').unwrap_or(("0", "0"));
    h.parse::<i64>().unwrap_or(0) * 60 + m.parse::<i64>().unwrap_or(0)
}
fn shifts(intervals: &[[String; 2]]) -> Vec<(i64, i64)> {
    intervals.iter().map(|[s, f]| (minutes(s), minutes(f))).collect()
}

impl Cal {
    fn read(row: &Row) -> Result<Self> {
        let parsed = calendar::weekly(g(row, "clndr_data")).map_err(|e| format!("Calendar {}: {e}", g(row, "clndr_name")))?;
        let engine = serde_json::from_value(serde_json::json!({
            "id": g(row, "clndr_id"),
            "working_weekdays": parsed.weekdays,
            "work_intervals": parsed.intervals,
            "weekday_intervals": parsed.weekday_intervals,
            "exceptions": parsed.exceptions,
            "hours_per_day": 8, "hours_per_week": 40, "hours_per_month": 172, "hours_per_year": 2000,
        }))
.map_err(|e| format!("Calendar {}: {e}", g(row, "clndr_name")))?;
        let mut dated = BTreeMap::new();
        for value in &parsed.exceptions {
            let item = DatedCalendarOverride::read(value).map_err(|_| "Unrecognized calendar exception".to_string())?;
            let day = NaiveDate::parse_from_str(&item.date, "%Y-%m-%d").map_err(|e| e.to_string())?;
            dated.insert(day, shifts(&item.work_intervals));
        }
        Ok(Self { parsed, engine, dated })
    }
    /// The shifts of one ISO weekday (Monday 1).
    fn weekday(&self, day: u32) -> Vec<(i64, i64)> {
        if !self.parsed.weekdays.contains(&day) {
            return vec![];
        }
        shifts(self.parsed.weekday_intervals.get(&day).unwrap_or(&self.parsed.intervals))
    }
    fn on(&self, day: NaiveDate) -> Vec<(i64, i64)> {
        use chrono::Datelike;
        self.dated.get(&day).cloned().unwrap_or_else(|| self.weekday(day.weekday().number_from_monday()))
    }
    /// Working minutes from `a` to `b` as the 25.12 release reports Actual and At Completion Duration.
    fn compat_work(&self, a: &str, b: &str) -> Result<i64> {
        let parse = |t: &str| NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M").map_err(|e| format!("{t:?}: {e}"));
        let (start, end) = (parse(a)?, parse(b)?);
        if end <= start {
            return Ok(0);
        }
        let exact = sam_engine::compat::actual_duration_minutes(&self.engine, a, b)?;
        let offset = i64::from(start.minute() % 30);
        if offset == 0 || end.minute() % 30 != 0 {
            return Ok(exact);
        }
        let m = i64::from(end.hour() * 60 + end.minute());
        let today = self.on(end.date());
        let inside = today.iter().any(|(s, f)| *s < m && m < *f);
        let mut at_finish = today.iter().any(|(_, f)| *f == m);
        if m == 0 {
            at_finish |= end.date().pred_opt().is_some_and(|d| self.on(d).iter().any(|(_, f)| *f == 1440));
        }
        Ok(if inside || at_finish { exact } else { exact + offset })
    }
}

fn hm(m: i64) -> String {
    format!("{:02}:{:02}:00", m / 60, m % 60)
}

fn work_times(out: &mut Out, depth: usize, shifts: &[(i64, i64)]) {
    if shifts.is_empty() {
        out.line(depth, "<WorkTime xsi:nil=\"true\" />".into());
    }
    for (s, f) in shifts {
        out.line(depth, "<WorkTime>".into());
        out.line(depth + 1, format!("<Start>{}</Start>", hm(*s)));
        out.line(depth + 1, format!("<Finish>{}</Finish>", hm(*f - 1)));
        out.line(depth, "</WorkTime>".into());
    }
}

fn calendar_object(out: &mut Out, depth: usize, row: &Row, cal: &Cal) -> Result<()> {
    let fields = BTreeMap::from([
        ("BaseCalendarObjectId", opt(g(row, "base_clndr_id"))),
        ("HoursPerDay", num(g(row, "day_hr_cnt"), V::Nil)),
        ("HoursPerMonth", num(g(row, "month_hr_cnt"), V::Nil)),
        ("HoursPerWeek", num(g(row, "week_hr_cnt"), V::Nil)),
        ("HoursPerYear", num(g(row, "year_hr_cnt"), V::Nil)),
        ("IsDefault", flag(g(row, "default_flag"))),
        ("IsPersonal", flag(g(row, "rsrc_private"))),
        ("Name", text(g(row, "clndr_name"))),
        ("ObjectId", text(g(row, "clndr_id"))),
        ("ProjectObjectId", opt(g(row, "proj_id"))),
        ("Type", choice(CALENDAR_TYPE, g(row, "clndr_type"))),
    ]);
    out.object(depth, "Calendar", "", &fields, |out, d| {
        out.line(d, "<StandardWorkWeek>".into());
        // Sunday first, as the standard behaviour writes the week (ISO weekday 7, then 1 to 6).
        for (iso, name) in [(7, "Sunday"), (1, "Monday"), (2, "Tuesday"), (3, "Wednesday"), (4, "Thursday"), (5, "Friday"), (6, "Saturday")] {
            out.line(d + 1, "<StandardWorkHours>".into());
            out.line(d + 2, format!("<DayOfWeek>{name}</DayOfWeek>"));
            work_times(out, d + 2, &cal.weekday(iso));
            out.line(d + 1, "</StandardWorkHours>".into());
        }
        out.line(d, "</StandardWorkWeek>".into());
        if !cal.parsed.exceptions.is_empty() {
            out.line(d, "<HolidayOrExceptions>".into());
            for value in &cal.parsed.exceptions {
                let item = DatedCalendarOverride::read(value).map_err(|_| "Unrecognized calendar exception".to_string())?;
                out.line(d + 1, "<HolidayOrException>".into());
                out.line(d + 2, format!("<Date>{}T00:00:00</Date>", item.date));
                work_times(out, d + 2, &shifts(&item.work_intervals));
                out.line(d + 1, "</HolidayOrException>".into());
            }
            out.line(d, "</HolidayOrExceptions>".into());
        }
        Ok(())
    })
}

fn project_fields(p: &Row, root: &Row) -> BTreeMap<&'static str, V> {
    let ev_percent = |v: &str| {
        let x = value(v);
        V::Text(if x.fract() == 0.0 { format!("{x:.1}") } else { compat_number(x) })
    };
    let mut fields = BTreeMap::from([
        ("ActivityDefaultActivityType", choice(TASK_TYPE, g(p, "def_task_type"))),
        ("ActivityDefaultCalendarObjectId", opt(g(p, "clndr_id"))),
        ("ActivityDefaultCostAccountObjectId", opt(g(p, "acct_id"))),
        ("ActivityDefaultDurationType", choice(DURATION_TYPE, g(p, "def_duration_type"))),
        ("ActivityDefaultPercentCompleteType", choice(PERCENT_TYPE, g(p, "def_complete_pct_type"))),
        ("ActivityDefaultPricePerUnit", num(g(p, "def_cost_per_qty"), V::Nil)),
        ("ActivityIdBasedOnSelectedActivity", flag(g(p, "task_code_prefix_flag"))),
        ("ActivityIdIncrement", opt(g(p, "task_code_step"))),
        ("ActivityIdPrefix", opt(g(p, "task_code_prefix"))),
        ("ActivityIdSuffix", opt(g(p, "task_code_base"))),
        ("ActivityPercentCompleteBasedOnActivitySteps", flag(g(p, "step_complete_flag"))),
        ("AddActualToRemaining", flag(g(p, "add_act_remain_flag"))),
        ("AddedBy", opt(g(p, "add_by_name"))),
        ("AllowNegativeActualUnitsFlag", flag(g(p, "allow_neg_act_flag"))),
        ("AllowStatusReview", text("0")),
        ("AnnualDiscountRate", num(g(root, "ann_dscnt_rate_pct"), V::Nil)),
        ("AnticipatedFinishDate", date(g(root, "anticip_end_date"))),
        ("AnticipatedStartDate", date(g(root, "anticip_start_date"))),
        ("AssignmentDefaultDrivingFlag", text("1")),
        ("AssignmentDefaultRateType", choice(RATE_TYPE, g(p, "def_rate_type"))),
        ("CheckOutStatus", flag(g(p, "checkout_flag"))),
        ("CostQuantityRecalculateFlag", flag(g(p, "cost_qty_recalc_flag"))),
        ("CriticalActivityFloatLimit", num(g(p, "critical_drtn_hr_cnt"), V::Nil)),
        ("CriticalActivityPathType", choice(CRITICAL, g(p, "critical_path_type"))),
        ("CurrentBaselineProjectObjectId", opt(g(p, "sum_base_proj_id"))),
        ("DataDate", date(g(p, "last_recalc_date"))),
        ("DateAdded", date(g(p, "add_date"))),
        ("DefaultPriceTimeUnits", match g(p, "def_qty_type") { "" => text("Hour"), v => choice(QUANTITY_TYPE, v) }),
        ("DiscountApplicationPeriod", opt(g(root, "dscnt_period_type"))),
        ("EarnedValueComputeType", choice(EV_COMPUTE, g(root, "ev_compute_type"))),
        ("EarnedValueETCComputeType", choice(EV_ETC, g(root, "ev_etc_compute_type"))),
        ("EarnedValueETCUserValue", num(g(root, "ev_etc_user_value"), text("0"))),
        ("EarnedValueUserPercent", ev_percent(g(root, "ev_user_pct"))),
        ("EnableSummarization", flag(g(p, "batch_sum_flag"))),
        ("FinancialPeriodTemplateId", opt(g(p, "fintmpl_id"))),
        ("FiscalYearStartMonth", opt(g(p, "fy_start_month_num"))),
        ("GUID", guid(g(p, "guid"))),
        ("Id", V::CData(g(p, "proj_short_name").to_owned())),
        ("IndependentETCLaborUnits", num(g(root, "indep_remain_work_qty"), text("0"))),
        ("IndependentETCTotalCost", num(g(root, "indep_remain_total_cost"), text("0"))),
        ("LastApplyActualsDate", date(g(p, "apply_actuals_date"))),
        ("LastFinancialPeriodObjectId", opt(g(p, "last_fin_dates_id"))),
        ("LevelingPriority", opt(g(p, "priority_num"))),
        ("LinkActualToActualThisPeriod", flag(g(p, "act_this_per_link_flag"))),
        ("LinkPercentCompleteWithActual", flag(g(p, "act_pct_link_flag"))),
        ("LinkPlannedAndAtCompletionFlag", flag(g(p, "rem_target_link_flag"))),
        ("MustFinishByDate", date(g(p, "plan_end_date"))),
        ("Name", V::CData(g(root, "wbs_name").to_owned())),
        ("OBSObjectId", opt(g(root, "obs_id"))),
        ("ObjectId", text(g(p, "proj_id"))),
        ("OriginalBudget", num(g(root, "orig_cost"), text("0"))),
        ("ParentEPSObjectId", opt(g(root, "parent_wbs_id"))),
        ("PlannedStartDate", date(g(p, "plan_start_date"))),
        ("PrimaryBaselineObjectId", V::Nil),
        ("PrimaryResourcesCanMarkActivitiesAsCompleted", flag(g(p, "allow_complete_flag"))),
        ("ProjectForecastStartDate", date(g(p, "fcst_start_date"))),
        ("ResetPlannedToRemainingFlag", flag(g(p, "reset_planned_flag"))),
        ("ResourceCanBeAssignedToSameActivityMoreThanOnce", flag(g(p, "rsrc_multi_assign_flag"))),
        ("ResourcesCanAssignThemselvesToActivities", flag(g(p, "rsrc_self_add_flag"))),
        ("ScheduledFinishDate", date(g(p, "scd_end_date"))),
        ("SecondaryBaselineObjectId", V::Nil),
        ("Status", choice(WBS_STATUS, g(root, "status_code"))),
        ("StrategicPriority", text(g(p, "strgy_priority_num"))),
        ("SummarizeToWBSLevel", opt(g(p, "wbs_max_sum_level"))),
        ("SummaryLevel", choice(SUMMARY_LEVEL, g(p, "sum_assign_level"))),
        ("TertiaryBaselineObjectId", V::Nil),
        ("UseProjectBaselineForEarnedValue", flag(g(p, "use_project_baseline_flag"))),
        ("WBSCodeSeparator", text(g(p, "name_sep_char"))),
        ("WBSObjectId", text(g(root, "wbs_id"))),
        ("WebSiteRootDirectory", opt(g(p, "web_local_root_path"))),
        ("WebSiteURL", opt(g(p, "proj_url"))),
    ]);
    // The 25.12 release leaves LastApplyActualsDate out of the Project altogether (not nil) until Apply Actuals has run.
    if g(p, "apply_actuals_date").is_empty() {
        fields.remove("LastApplyActualsDate");
    }
    fields
}

fn wbs_fields(w: &Row, root: &Row, pid: &str) -> BTreeMap<&'static str, V> {
    let parent = g(w, "parent_wbs_id");
    BTreeMap::from([
        ("AnticipatedFinishDate", date(g(w, "anticip_end_date"))),
        ("AnticipatedStartDate", date(g(w, "anticip_start_date"))),
        ("Code", text(g(w, "wbs_short_name"))),
        ("EarnedValueComputeType", choice(EV_COMPUTE, g(w, "ev_compute_type"))),
        ("EarnedValueETCComputeType", choice(EV_ETC, g(w, "ev_etc_compute_type"))),
        ("EarnedValueETCUserValue", num(g(w, "ev_etc_user_value"), text("0"))),
        ("EarnedValueUserPercent", {
            let x = value(g(w, "ev_user_pct"));
            V::Text(if x.fract() == 0.0 { format!("{x:.1}") } else { compat_number(x) })
        }),
        ("GUID", guid(g(w, "guid"))),
        ("IndependentETCLaborUnits", num(g(w, "indep_remain_work_qty"), text("0"))),
        ("IndependentETCTotalCost", num(g(w, "indep_remain_total_cost"), text("0"))),
        ("Name", text(g(w, "wbs_name"))),
        ("OBSObjectId", opt(g(w, "obs_id"))),
        ("ObjectId", text(g(w, "wbs_id"))),
        ("OriginalBudget", num(g(w, "orig_cost"), text("0"))),
        ("ParentObjectId", if parent == g(root, "wbs_id") { V::Nil } else { opt(parent) }),
        ("ProjectObjectId", text(pid)),
        ("SequenceNumber", text(g(w, "seq_num"))),
        ("Status", choice(WBS_STATUS, g(w, "status_code"))),
        ("WBSCategoryObjectId", opt(g(w, "phase_id"))),
    ])
}

struct Costs {
    labor: [f64; 4],
    nonlabor: [f64; 4],
}

fn use_early_finish(x: &Row, assignments: &[&Row]) -> bool {
    g(x, "status_code") == "TK_Active"
        && g(x, "task_type") == "TT_Task"
        && matches!(g(x, "duration_type"), "DT_FixedQty" | "DT_FixedRate")
        && assignments.iter().any(|a| !g(a, "curv_id").is_empty())
        && !g(x, "early_end_date").is_empty()
}

fn activity_fields(x: &Row, cal: Option<&Cal>, data_date: &str, root_wbs: &str, assignments: &[&Row], notes: &mut BTreeSet<String>) -> Result<BTreeMap<&'static str, V>> {
    let (act_start, act_end) = (g(x, "act_start_date"), g(x, "act_end_date"));
    // A curve can change the remaining duration after the early dates have
    // been calculated. Keep that finish alongside the new duration.
    let restart = g(x, "restart_date");
    let reend = if use_early_finish(x, assignments) {
        g(x, "early_end_date")
    } else {
        g(x, "reend_date")
    };
    let start = if act_start.is_empty() { restart } else { act_start };
    let finish = if act_end.is_empty() { reend } else { act_end };
    let status = g(x, "status_code");
    let mut work = |a: &str, b: &str| -> Result<i64> {
        match cal {
            Some(cal) if !a.is_empty() && !b.is_empty() => cal.compat_work(a, b),
            _ => {
                if !a.is_empty() && !b.is_empty() {
                    notes.insert(format!("Activity {}: its calendar could not be read, so Actual and At Completion Duration are written as 0", g(x, "task_code")));
                }
                Ok(0)
            }
        }
    };
    let actual = if act_start.is_empty() {
        0
    } else {
        let to = if !act_end.is_empty() {
            act_end
        } else if !restart.is_empty() && act_start >= data_date {
            restart
        } else {
            data_date
        };
        work(act_start, to)?
    };
    let at_completion = work(start, finish)?;
    let (planned, remaining) = (value(g(x, "target_drtn_hr_cnt")), value(g(x, "remain_drtn_hr_cnt")));
    let complete = status == "TK_Complete";
    let duration_pct = if planned > 0.0 { ((planned - remaining) / planned).clamp(0.0, 1.0) } else if complete { 1.0 } else { 0.0 };
    let units = |actual: &str, remaining: &str, zero_complete: bool| {
        let (a, r) = (value(actual), value(remaining));
        if a + r > 0.0 { a / (a + r) } else if zero_complete && complete { 1.0 } else { 0.0 }
    };
    let labor_pct = units(g(x, "act_work_qty"), g(x, "remain_work_qty"), true);
    let nonlabor_pct = units(g(x, "act_equip_qty"), g(x, "remain_equip_qty"), false);
    let percent = match g(x, "complete_pct_type") {
        "CP_Units" => labor_pct,
        "CP_Phys" => value(g(x, "phys_complete_pct")) / 100.0,
        _ => duration_pct,
    };
    // [actual, remaining, planned, actual this period] costs by resource type.
    let mut costs = Costs { labor: [0.0; 4], nonlabor: [0.0; 4] };
    for a in assignments {
        let slot = if g(a, "rsrc_type") == "RT_Labor" { &mut costs.labor } else { &mut costs.nonlabor };
        slot[0] += value(g(a, "act_reg_cost")) + value(g(a, "act_ot_cost"));
        slot[1] += value(g(a, "remain_cost"));
        slot[2] += value(g(a, "target_cost"));
        slot[3] += value(g(a, "act_this_per_cost"));
    }
    let qty = |field: &str| num(g(x, field), text("0"));
    Ok(BTreeMap::from([
        ("ActualDuration", number(actual as f64 / 60.0)),
        ("ActualFinishDate", date(act_end)),
        ("ActualLaborCost", number(costs.labor[0])),
        ("ActualLaborUnits", qty("act_work_qty")),
        ("ActualNonLaborCost", number(costs.nonlabor[0])),
        ("ActualNonLaborUnits", qty("act_equip_qty")),
        ("ActualStartDate", date(act_start)),
        ("ActualThisPeriodLaborCost", number(costs.labor[3])),
        ("ActualThisPeriodLaborUnits", qty("act_this_per_work_qty")),
        ("ActualThisPeriodNonLaborCost", number(costs.nonlabor[3])),
        ("ActualThisPeriodNonLaborUnits", qty("act_this_per_equip_qty")),
        ("AtCompletionDuration", number(at_completion as f64 / 60.0)),
        ("AtCompletionExpenseCost", text("0")),
        ("AtCompletionLaborCost", number(costs.labor[0] + costs.labor[1])),
        ("AtCompletionLaborUnits", number(value(g(x, "act_work_qty")) + value(g(x, "remain_work_qty")))),
        ("AtCompletionNonLaborCost", number(costs.nonlabor[0] + costs.nonlabor[1])),
        ("AtCompletionNonLaborUnits", number(value(g(x, "act_equip_qty")) + value(g(x, "remain_equip_qty")))),
        ("AutoComputeActuals", flag(g(x, "auto_compute_act_flag"))),
        ("CalendarObjectId", opt(g(x, "clndr_id"))),
        ("DurationPercentComplete", number(duration_pct)),
        ("DurationType", choice(DURATION_TYPE, g(x, "duration_type"))),
        ("EstimatedWeight", num(g(x, "est_wt"), V::Nil)),
        ("ExpectedFinishDate", date(g(x, "expect_end_date"))),
        ("ExternalEarlyStartDate", date(g(x, "external_early_start_date"))),
        ("ExternalLateFinishDate", date(g(x, "external_late_end_date"))),
        ("Feedback", text("")),
        ("FinishDate", date_or_empty(finish)),
        ("GUID", guid(g(x, "guid"))),
        ("Id", text(g(x, "task_code"))),
        ("IsNewFeedback", flag(g(x, "rev_fdbk_flag"))),
        ("LevelingPriority", choice(PRIORITY, g(x, "priority_type"))),
        ("Name", text(g(x, "task_name"))),
        ("NonLaborUnitsPercentComplete", number(nonlabor_pct)),
        ("NotesToResources", text("")),
        ("ObjectId", text(g(x, "task_id"))),
        ("PercentComplete", number(percent)),
        ("PercentCompleteType", choice(PERCENT_TYPE, g(x, "complete_pct_type"))),
        ("PhysicalPercentComplete", number(value(g(x, "phys_complete_pct")) / 100.0)),
        ("PlannedDuration", whole_minutes(g(x, "target_drtn_hr_cnt"))),
        ("PlannedFinishDate", date(g(x, "target_end_date"))),
        ("PlannedLaborCost", number(costs.labor[2])),
        ("PlannedLaborUnits", qty("target_work_qty")),
        ("PlannedNonLaborCost", number(costs.nonlabor[2])),
        ("PlannedNonLaborUnits", qty("target_equip_qty")),
        ("PlannedStartDate", date(g(x, "target_start_date"))),
        ("PrimaryConstraintDate", date(g(x, "cstr_date"))),
        ("PrimaryConstraintType", choice(CONSTRAINT, g(x, "cstr_type"))),
        ("PrimaryResourceObjectId", opt(g(x, "rsrc_id"))),
        ("ProjectObjectId", text(g(x, "proj_id"))),
        ("RemainingDuration", whole_minutes(g(x, "remain_drtn_hr_cnt"))),
        ("RemainingEarlyFinishDate", date(reend)),
        ("RemainingEarlyStartDate", date(restart)),
        ("RemainingLaborCost", number(costs.labor[1])),
        ("RemainingLaborUnits", qty("remain_work_qty")),
        ("RemainingLateFinishDate", date(g(x, "rem_late_end_date"))),
        ("RemainingLateStartDate", date(g(x, "rem_late_start_date"))),
        ("RemainingNonLaborCost", number(costs.nonlabor[1])),
        ("RemainingNonLaborUnits", qty("remain_equip_qty")),
        ("ResumeDate", date(g(x, "resume_date"))),
        ("ReviewRequired", text("0")),
        ("ScopePercentComplete", text("0")),
        ("SecondaryConstraintDate", date(g(x, "cstr_date2"))),
        ("SecondaryConstraintType", choice(CONSTRAINT, g(x, "cstr_type2"))),
        ("StartDate", date_or_empty(start)),
        ("Status", choice(STATUS, status)),
        ("SuspendDate", date(g(x, "suspend_date"))),
        ("Type", choice(TASK_TYPE, g(x, "task_type"))),
        ("UnitsPercentComplete", number(labor_pct)),
        ("WBSObjectId", if g(x, "wbs_id") == root_wbs { V::Nil } else { opt(g(x, "wbs_id")) }),
    ]))
}

/// The standard ActivityStep from a TASKPROC row.
fn step_fields(s: &Row) -> BTreeMap<&'static str, V> {
    BTreeMap::from([
        ("ActivityObjectId", text(g(s, "task_id"))),
        ("Description", text(g(s, "proc_descr"))),
        ("IsCompleted", match flag(g(s, "complete_flag")) { V::Nil => text("0"), v => v }),
        ("Name", text(g(s, "proc_name"))),
        ("ObjectId", text(g(s, "proc_id"))),
        ("PercentComplete", number((value(g(s, "complete_pct")) / 100.0).clamp(0.0, 1.0))),
        ("ProjectObjectId", text(g(s, "proj_id"))),
        ("SequenceNumber", num(g(s, "seq_num"), text("0"))),
        ("Weight", num(g(s, "proc_wt"), text("1"))),
    ])
}

fn relationship_fields(r: &Row) -> BTreeMap<&'static str, V> {
    let pred_project = if g(r, "pred_proj_id").is_empty() { g(r, "proj_id") } else { g(r, "pred_proj_id") };
    BTreeMap::from([
        ("Comments", opt(g(r, "comments"))),
        ("Lag", whole_minutes(g(r, "lag_hr_cnt"))),
        ("ObjectId", text(g(r, "task_pred_id"))),
        ("PredecessorActivityObjectId", text(g(r, "pred_task_id"))),
        ("PredecessorProjectObjectId", text(pred_project)),
        ("SuccessorActivityObjectId", text(g(r, "task_id"))),
        ("SuccessorProjectObjectId", text(g(r, "proj_id"))),
        ("Type", choice(LINK, g(r, "pred_type"))),
    ])
}

fn schedule_options_fields(s: &Row, p: &Row) -> BTreeMap<&'static str, V> {
    let or = |v: &str, empty: &str| text(if v.is_empty() { empty } else { v });
    let out_of_sequence = if g(s, "sched_retained_logic") == "Y" {
        "Retained Logic"
    } else if g(s, "sched_progress_override") == "Y" {
        "Progress Override"
    } else {
        "Actual Dates"
    };
    let mut fields = BTreeMap::from([
        ("CalculateFloatBasedOnFinishDate", flag(g(s, "sched_use_project_end_date_for_float"))),
        ("ComputeTotalFloatType", choice(FLOAT_TYPE, match g(s, "sched_float_type") { "FT_Start" | "FT_Total" => "FT_FF", v => v })),
        ("CriticalActivityFloatThreshold", text("0")),
        ("CriticalActivityPathType", choice(CRITICAL, g(p, "critical_path_type"))),
        ("ExternalProjectPriorityLimit", or(g(s, "level_outer_assign_priority"), "-99")),
        ("IgnoreOtherProjectRelationships", text(if g(s, "sched_outer_depend_type") == "SD_None" { "1" } else { "0" })),
        ("IncludeExternalResAss", flag(g(s, "level_outer_assign_flag"))),
        ("LevelAllResources", flag(g(s, "level_all_rsrc_flag"))),
        ("LevelWithinFloat", flag(g(s, "level_within_float_flag"))),
        ("MakeOpenEndedActivitiesCritical", flag(g(s, "sched_open_critical_flag"))),
        ("MaximumMultipleFloatPaths", or(g(s, "max_multiple_longest_path"), "-99")),
        ("MinFloatToPreserve", text(match g(s, "level_float_thrs_cnt") { "" | "0" => "1", other => other })),
        ("MultipleFloatPathsEnabled", flag(g(s, "enable_multiple_longest_path_calc"))),
        ("MultipleFloatPathsEndingActivityObjectId", text(g(s, "key_activity_for_multiple_longest_paths"))),
        ("MultipleFloatPathsUseTotalFloat", flag(g(s, "use_total_float_multiple_longest_paths"))),
        ("OutOfSequenceScheduleType", text(out_of_sequence)),
        ("OverAllocationPercentage", text(g(s, "level_over_alloc_pct"))),
        ("PreserveScheduledEarlyAndLateDates", flag(g(s, "level_keep_sched_date_flag"))),
        ("PriorityList", text(g(s, "LevelPriorityList"))),
        ("ProjectObjectId", text(g(s, "proj_id"))),
        ("RelationshipLagCalendar", choice(LAG_CALENDAR, g(s, "sched_calendar_on_relationship_lag"))),
        ("ResourceList", text("")),
        ("StartToStartLagCalculationType", flag(g(s, "sched_lag_early_start_flag"))),
        ("UseExpectedFinishDates", flag(g(s, "sched_use_expect_end_flag"))),
    ]);
    // The XML names one out-of-sequence mode, so a file with Retained Logic and Progress Override both set reads back as Retained
    // Logic, as the reference's own XML does (decided 19 Dec 2026: SAM writes no element of its own into this format, which other
    // programs may refuse).
    fields
}

/// The XML of `written` for the schema namespace of `release`. Only
/// the namespace and the schema location change: The 25.12 release XML is the only release whose elements have been captured, so
/// another release's file is the 25.12 elements under that release's namespace, and a release before 22.1 stays 25.12
/// (its schema namespace is not known). Returns the bytes and a note when the file is not the 25.12 release's.
pub fn for_release(written: Written, release: Option<sam_domain::compat_version::Release>) -> (Written, Option<String>) {
    let Some(release) = release else { return (written, None) };
    if release == sam_domain::compat_version::P25_12 {
        return (written, None);
    }
    if release < sam_domain::compat_version::Release::new(22, 1) {
        let note = format!("XML {}: the schema namespace of that release is not known; written under the default namespace.", release.label());
        return (written, Some(note));
    }
    let mut text = String::from_utf8_lossy(&written.bytes).into_owned();
    // xchgacct: The 22.12 release's schema has no RoleRateNew (25.12's copy of RoleRate); a release before 23.1 leaves it out.
    if release < sam_domain::compat_version::Release::new(23, 1) {
        if let Some(without) = resources::without_role_rate_new(&text) {
            text = without;
        }
    }
    let new = format!("{}{}/API/", crate::xml_namespace::SEGMENT, release.label());
    let out = text.replacen(&format!("{}25.12/API/", crate::xml_namespace::SEGMENT), &new, 3);
    let note = format!("XML {}: the elements are source under that release's schema namespace (unproven: no {} XML export has been captured).", release.label(), release.label());
    (Written { bytes: out.into_bytes(), ..written }, Some(note))
}

/// A risk text cut to XML's `max` characters (the cut named in `notes`).
fn risk_text(notes: &mut BTreeSet<String>, id: &str, what: &str, value: &str, max: usize) -> V {
    if value.chars().count() > max {
        notes.insert(format!("Risk {id}: its {what} is longer than XML's {max} characters and was cut there."));
        return text(&value.chars().take(max).collect::<String>());
    }
    text(value)
}

/// A risk level by the standard label (empty when unset, or named in `notes` when it is not one of the standard).
fn risk_level(notes: &mut BTreeSet<String>, id: &str, what: &str, label: &Option<String>) -> V {
    match label.as_deref() {
        None => text(""),
        Some(l) => match crate::risk_xml::compat_level(l) {
            Some(compat) => text(compat),
            None => {
                notes.insert(format!("Risk {id}: {what} level {l:?} is not one of the valid levels (Very High ... Negligible); written empty."));
                text("")
            }
        },
    }
}

/// The standard Risk element from a SAM risk and its PRORISK row (`row`: ObjectId, category and owner IDs as the XER wrote them).
/// A PROJISSU row as the standard behaviour writes a ProjectIssue: the three threshold values are 0 where the XER cell is empty.
fn issue_fields(r: &Row, pid: &str) -> BTreeMap<&'static str, V> {
    let number = |name: &str| text(if g(r, name).is_empty() { "0" } else { g(r, name) });
    let priority = match g(r, "priority_type") {
        "PT_Top" => text("Top"),
        "PT_High" => text("High"),
        "PT_Normal" => text("Normal"),
        "PT_Low" => text("Low"),
        "PT_Lowest" => text("Lowest"),
        _ => V::Nil,
    };
    let when = |name: &str| if g(r, name).is_empty() { V::Nil } else { date(g(r, name)) };
    BTreeMap::from([
        ("ActivityObjectId", opt(g(r, "task_id"))),
        ("ActualValue", number("issue_value")),
        ("DateIdentified", when("add_date")),
        ("IdentifiedBy", opt(g(r, "add_by_name"))),
        ("LowerThreshold", number("lo_parm_value")),
        ("Name", text(g(r, "issue_name"))),
        ("Notes", resources::memo(g(r, "issue_notes"))),
        ("OBSObjectId", opt(g(r, "obs_id"))),
        ("ObjectId", text(g(r, "issue_id"))),
        ("Priority", priority),
        ("ProjectObjectId", text(pid)),
        ("ProjectThresholdObjectId", opt(g(r, "thresh_id"))),
        ("ResolutionDate", when("resolv_date")),
        ("ResourceObjectId", opt(g(r, "rsrc_id"))),
        ("Status", opt(g(r, "status_code"))),
        ("ThresholdParameterObjectId", opt(g(r, "thresh_parm_id"))),
        ("UpperThreshold", number("hi_parm_value")),
        ("WBSObjectId", opt(g(r, "wbs_id"))),
    ])
}

fn risk_fields(r: &sam_domain::risk::ProjectRisk, row: &Row, pid: &str, category: &str, notes: &mut BTreeSet<String>) -> BTreeMap<&'static str, V> {
    let id = r.id.as_str();
    let status = sam_domain::risk::RiskStatus::COMPAT.contains(&r.status).then(|| text(r.status.label()));
    if status.is_none() {
        notes.insert(format!("Risk {id}: status {} is not a valid status; Status is not written.", r.status.label()));
    }
    let response = r.response_type.as_deref().filter(|t| sam_domain::risk::RESPONSE_TYPES.contains(t));
    if r.response_type.is_some() && response.is_none() {
        notes.insert(format!("Risk {id}: response type {:?} is not a valid response type; ResponseType is written empty.", r.response_type.as_deref().unwrap_or("")));
    }
    BTreeMap::from([
        ("CategoryName", if category.is_empty() { V::Nil } else { text(category) }),
        ("Cause", risk_text(notes, id, "cause", &r.cause, 4000)),
        ("Description", risk_text(notes, id, "description", &r.description, 4000)),
        ("Effect", risk_text(notes, id, "effect", &r.effect, 4000)),
        ("Id", risk_text(notes, id, "ID", id, 40)),
        // SAM keeps the day; the file's own time of day goes back with it while the day is unchanged.
        ("IdentifiedDate", r.date_identified.as_deref().map_or(V::Nil, |d| {
            let held = g(row, "add_date");
            date(&if held.len() >= 16 && held.starts_with(d) { held[..16].to_owned() } else { format!("{d} 00:00") })
        })),
        ("Name", risk_text(notes, id, "name", &r.name, 200)),
        ("Note", risk_text(notes, id, "notes", &r.notes, 4000)),
        ("ObjectId", text(g(row, "risk_id"))),
        ("PostResponseCostImpact", risk_level(notes, id, "post-response cost", &r.post_cost_impact)),
        ("PostResponseProbability", risk_level(notes, id, "post-response probability", &r.post_probability)),
        ("PostResponseScheduleImpact", risk_level(notes, id, "post-response schedule", &r.post_schedule_impact)),
        ("PreResponseCostImpact", risk_level(notes, id, "pre-response cost", &r.cost_impact)),
        ("PreResponseProbability", risk_level(notes, id, "pre-response probability", &r.probability)),
        ("PreResponseScheduleImpact", risk_level(notes, id, "pre-response schedule", &r.schedule_impact)),
        ("ProjectObjectId", text(pid)),
        ("ResourceObjectId", opt(g(row, "rsrc_id"))),
        ("ResponseDescription", risk_text(notes, id, "response description", &r.response_plan, 255)),
        ("ResponseType", text(response.unwrap_or(""))),
        ("RiskCategoryObjectId", opt(g(row, "risk_type_id"))),
        ("Status", status.unwrap_or(V::Nil)),
        ("Type", r.risk_type.map_or(V::Nil, |t| text(t.label()))),
    ])
}

/// The Project's fields as a BaselineProject holds them (refapibo BaselineProjectType; the fields of 25.12 release's own
/// Project's, without the earned value settings, the personal baseline selections, the summary level and the
/// "use project baseline" flag, plus the baseline's type, check-out and update fields and the project it belongs to.
fn baseline_project_fields(p: &Row, root: &Row, spec: &BaselineSpec) -> BTreeMap<&'static str, V> {
    let mut f = project_fields(p, root);
    for key in [
        "AllowNegativeActualUnitsFlag", "CurrentBaselineProjectObjectId", "EarnedValueComputeType", "EarnedValueETCComputeType",
        "EarnedValueETCUserValue", "EarnedValueUserPercent", "LastApplyActualsDate", "PrimaryBaselineObjectId", "SecondaryBaselineObjectId",
        "SummaryLevel", "TertiaryBaselineObjectId", "UseProjectBaselineForEarnedValue",
    ] {
        f.remove(key);
    }
    f.insert("BaselineTypeName", text(&spec.type_name));
    f.insert("BaselineTypeObjectId", V::Nil);
    f.insert("CheckOutDate", V::Nil);
    f.insert("CheckOutUserObjectId", V::Nil);
    f.insert("Id", V::CData(spec.id.clone()));
    f.insert("Name", V::CData(spec.name.clone()));
    if let Some(added) = &spec.date_added {
        f.insert("DateAdded", V::Text(added.replace(' ', "T")));
    }
    f.insert("LastBaselineUpdateDate", spec.last_update.as_deref().map_or(V::Nil, |d| V::Text(d.replace(' ', "T"))));
    f.insert("LastSummarizedDate", V::Nil);
    f.insert("LocationObjectId", V::Nil);
    f.insert("OriginalProjectObjectId", text(&spec.original_project));
    f
}

/// A local baseline to write: SAM's own XER export of its snapshot, its name and the standard Maintain Baselines details.
pub struct BaselineSource {
    pub xer: XerDocument,
    pub name: String,
    /// The Baseline Type's name; None is the standard <None>.
    pub type_name: Option<String>,
    /// "YYYY-MM-DD HH:MM" (SAM's form) or a date-time; None keeps the snapshot project's own Date Added.
    pub date_added: Option<String>,
    pub last_update: Option<String>,
    /// True for the baseline assigned as the Project baseline (the Project's CurrentBaselineProjectObjectId).
    pub project_baseline: bool,
}

/// The ObjectId columns by the kind of object they name (the XER's own numbering; the standard behaviour gives a baseline's own objects
/// numbers of their own, so none repeats the Project's).
const ID_GROUPS: [&[&str]; 10] = [
    &["proj_id", "pred_proj_id"], &["wbs_id", "parent_wbs_id"], &["task_id", "pred_task_id"], &["taskrsrc_id"],
    &["cost_item_id", "proj_cost_id"], &["proc_id"], &["task_pred_id"], &["clndr_id"], &["actv_code_type_id"],
    &["actv_code_id", "parent_actv_code_id"],
];

fn numeric_ids(xer: &XerDocument, columns: &[&str]) -> Vec<u64> {
    let mut out = vec![];
    for table in &xer.tables {
        for (i, field) in table.fields.iter().enumerate() {
            if columns.contains(&field.as_str()) {
                out.extend(table.rows.iter().filter_map(|r| r.get(i).and_then(|v| v.trim().parse::<u64>().ok())));
            }
        }
    }
    out
}

fn cell_of(t: &Table, r: &[String], name: &str) -> String {
    t.field(name).ok().and_then(|i| r.get(i)).cloned().unwrap_or_default()
}

fn table_ids(xer: &XerDocument, table: &str, column: &str, keep: &dyn Fn(&Table, &[String]) -> bool) -> BTreeSet<u64> {
    let Ok(t) = xer.table(table) else { return BTreeSet::new() };
    let Ok(c) = t.field(column) else { return BTreeSet::new() };
    t.rows.iter().filter(|r| keep(t, r)).filter_map(|r| r.get(c).and_then(|v| v.trim().parse::<u64>().ok())).collect()
}

/// Give the objects a baseline's XER owns (its project, WBS, activities, assignments, expenses, steps, relationships,
/// project calendars and project activity codes) new ObjectIds after `next`, in the order of the old ones, and return the
/// new project ObjectId. Global objects (calendars, resources, global codes) keep theirs.
fn renumber_owned(xer: &mut XerDocument, pid: &str, next: &mut [u64; 10]) -> Result<String> {
    let project_calendar = |t: &Table, r: &[String]| cell_of(t, r, "clndr_type") == "CA_Project" && cell_of(t, r, "proj_id") == pid;
    let project_type = |t: &Table, r: &[String]| cell_of(t, r, "actv_code_type_scope") == "AS_Project" && cell_of(t, r, "proj_id") == pid;
    let types = table_ids(xer, "ACTVTYPE", "actv_code_type_id", &project_type);
    let mut sets: [BTreeSet<u64>; 10] = Default::default();
    sets[0] = pid.trim().parse::<u64>().ok().into_iter().collect();
    sets[1] = table_ids(xer, "PROJWBS", "wbs_id", &|_, _| true);
    sets[2] = table_ids(xer, "TASK", "task_id", &|_, _| true);
    sets[3] = table_ids(xer, "TASKRSRC", "taskrsrc_id", &|_, _| true);
    sets[4] = table_ids(xer, "PROJCOST", "cost_item_id", &|_, _| true);
    sets[5] = table_ids(xer, "TASKPROC", "proc_id", &|_, _| true);
    sets[6] = table_ids(xer, "TASKPRED", "task_pred_id", &|_, _| true);
    sets[7] = table_ids(xer, "CALENDAR", "clndr_id", &project_calendar);
    sets[8] = types.clone();
    sets[9] = table_ids(xer, "ACTVCODE", "actv_code_id", &|t: &Table, r: &[String]| {
        cell_of(t, r, "actv_code_type_id").trim().parse::<u64>().is_ok_and(|id| types.contains(&id))
    });
    let mut maps: Vec<BTreeMap<String, String>> = vec![];
    for (set, counter) in sets.iter().zip(next.iter_mut()) {
        let mut map = BTreeMap::new();
        for old in set {
            *counter += 1;
            map.insert(old.to_string(), counter.to_string());
        }
        maps.push(map);
    }
    for table in &mut xer.tables {
        for (group, map) in ID_GROUPS.iter().zip(&maps) {
            for (i, field) in table.fields.iter().enumerate() {
                if group.contains(&field.as_str()) {
                    for row in &mut table.rows {
                        if let Some(new) = row.get(i).and_then(|v| map.get(v.trim())) {
                            row[i] = new.clone();
                        }
                    }
                }
            }
        }
    }
    maps[0].get(pid.trim()).cloned().ok_or_else(|| format!("The baseline's project ObjectId {pid:?} is not a number"))
}

/// A baseline's resources, roles and global calendars are numbered by its own snapshot's XER, by position, so a resource, role or
/// calendar added, removed or reordered since the snapshot gives them other numbers than the main file's lists carry (F21-2: an
/// assignment would then name another resource or calendar). Each is mapped to the main XER's object with the same identity (resource
/// short name; role short name; calendar name and type), everywhere its number is used in the baseline's tables. An object the main
/// file lacks takes a number beyond every number in use, so it names nothing else; a note names it.
fn map_global_ids(xer: &mut XerDocument, main: &XerDocument, next_free: &mut u64, notes: &mut Vec<String>) {
    // (table, id column, identity columns, columns naming the id, label)
    let kinds: [(&str, &str, &[&str], &[&str], &str); 3] = [
        ("RSRC", "rsrc_id", &["rsrc_short_name"], &["rsrc_id", "parent_rsrc_id"], "resource"),
        ("ROLES", "role_id", &["role_short_name"], &["role_id", "parent_role_id"], "role"),
        ("CALENDAR", "clndr_id", &["clndr_type", "clndr_name"], &["clndr_id", "base_clndr_id"], "calendar"),
    ];
    for (table, id_col, key_cols, columns, label) in kinds {
        let is_global = |t: &Table, r: &[String]| table != "CALENDAR" || (cell_of(t, r, "clndr_type") != "CA_Project" && cell_of(t, r, "proj_id").trim().is_empty());
        let identity = |t: &Table, r: &[String]| key_cols.iter().map(|c| cell_of(t, r, c).trim().to_owned()).collect::<Vec<_>>();
        let mut main_ids: BTreeMap<Vec<String>, String> = BTreeMap::new();
        if let Ok(t) = main.table(table) {
            for r in t.rows.iter().filter(|r| is_global(t, r)) {
                main_ids.entry(identity(t, r)).or_insert_with(|| cell_of(t, r, id_col).trim().to_owned());
            }
        }
        let mut map: BTreeMap<String, String> = BTreeMap::new();
        if let Ok(t) = xer.table(table) {
            for r in t.rows.iter().filter(|r| is_global(t, r)) {
                let old = cell_of(t, r, id_col).trim().to_owned();
                if old.is_empty() || map.contains_key(&old) {
                    continue;
                }
                let new = main_ids.get(&identity(t, r)).cloned().unwrap_or_else(|| {
                    *next_free += 1;
                    notes.push(format!("{label} {:?} is not in the project's own lists; its baseline references name no object", identity(t, r).join(" ")));
                    next_free.to_string()
                });
                map.insert(old, new);
            }
        }
        for t in &mut xer.tables {
            // A project calendar's own number (renumbered already) is not a global one.
            let project_rows: BTreeSet<usize> = if table == "CALENDAR" && t.name == "CALENDAR" {
                (0..t.rows.len()).filter(|&n| !is_global(t, &t.rows[n])).collect()
            } else {
                BTreeSet::new()
            };
            for (i, field) in t.fields.iter().enumerate() {
                if !columns.contains(&field.as_str()) {
                    continue;
                }
                for (n, row) in t.rows.iter_mut().enumerate() {
                    if field == id_col && t.name == table && project_rows.contains(&n) {
                        continue;
                    }
                    if let Some(new) = row.get(i).and_then(|v| map.get(v.trim())) {
                        row[i] = new.clone();
                    }
                }
            }
        }
    }
}

/// Independent files can reuse project numbers. Allocate a distinct number
/// before emitting the project list, its records and the baseline references.
pub fn number_for_packet(xer: &mut XerDocument, code: &str, baselines: &[BaselineSource], last: &mut u64) -> Result<()> {
    let project = project_row(xer, code)?;
    let pid = g(&project, "proj_id");
    let mut high = *last;
    for source in std::iter::once(&*xer).chain(baselines.iter().map(|b| &b.xer)) {
        high = high.max(numeric_ids(source, ID_GROUPS[0]).into_iter().max().unwrap_or(0));
    }
    let new = high.checked_add(1).ok_or("No project numbers left for the XML file.")?;
    *last = new.checked_add(baselines.len() as u64).ok_or("No baseline numbers left for the XML file.")?;
    for table in &mut xer.tables {
        for (column, field) in table.fields.iter().enumerate() {
            if !ID_GROUPS[0].contains(&field.as_str()) {
                continue;
            }
            for row in &mut table.rows {
                if let Some(value) = row.get_mut(column)
                    && value.trim() == pid
                {
                    *value = new.to_string();
                }
            }
        }
    }
    Ok(())
}

fn project_row(xer: &XerDocument, code: &str) -> Result<Row> {
    let projects = rows(xer, "PROJECT");
    projects
.iter()
.find(|r| g(r, "proj_short_name") == code)
.or(if projects.len() == 1 { projects.first() } else { None })
.cloned()
.ok_or_else(|| format!("The XER has no project {code:?}"))
}

fn set_cell(xer: &mut XerDocument, table: &str, column: &str, keep: impl Fn(&Table, &[String]) -> bool, value: &str) {
    if let Some(t) = xer.tables.iter_mut().find(|t| t.name == table)
        && let Some(c) = t.fields.iter().position(|f| f == column)
    {
        let fields = t.clone();
        for row in &mut t.rows {
            if keep(&fields, row)
                && let Some(cell) = row.get_mut(c)
            {
                *cell = value.to_owned();
            }
        }
    }
}

/// The 25.12 release XML of the project with its baselines as expected: each baseline is a BaselineProject element after the
/// Project (the Project's own fields and children, its own ObjectIds, OriginalProjectObjectId naming the Project), listed
/// under the Project in ProjectList, and the Project's CurrentBaselineProjectObjectId names the Project baseline. The
/// XER SAM writes carries no baseline (the standard XER export has none), so the baselines come only here.
pub fn from_xer_with_baselines(xer: &XerDocument, project_code: &str, risks: &[sam_domain::risk::ProjectRisk], baselines: &[BaselineSource]) -> Result<Written> {
    if baselines.is_empty() {
        return from_xer_with_risks(xer, project_code, risks);
    }
    let main = project_row(xer, project_code)?;
    let main_pid = g(&main, "proj_id").to_owned();
    let mut next = [0u64; 10];
    for (n, group) in next.iter_mut().zip(ID_GROUPS) {
        *n = numeric_ids(xer, group).into_iter().max().unwrap_or(0);
    }
    for b in baselines {
        for (n, group) in next.iter_mut().zip(ID_GROUPS) {
            *n = (*n).max(numeric_ids(&b.xer, group).into_iter().max().unwrap_or(0));
        }
    }
    let global_columns: &[&str] = &["rsrc_id", "role_id", "clndr_id"];
    let mut next_free = numeric_ids(xer, global_columns).into_iter().max().unwrap_or(0).max(next[7]);
    for b in baselines {
        next_free = next_free.max(numeric_ids(&b.xer, global_columns).into_iter().max().unwrap_or(0));
    }
    let source = xer;
    let mut ids: BTreeSet<String> = BTreeSet::new();
    ids.insert(project_code.to_ascii_lowercase());
    let mut refs = vec![];
    let mut blocks: Vec<Vec<String>> = vec![];
    let mut baseline_notes: Vec<String> = vec![];
    let mut current = None;
    for (n, b) in baselines.iter().enumerate() {
        let mut xer = b.xer.clone();
        let own_pid = rows(&xer, "PROJECT").first().map(|r| g(r, "proj_id").to_owned()).ok_or("The baseline's XER has no project")?;
        let object_id = renumber_owned(&mut xer, &own_pid, &mut next)?;
        let mut mapping_notes = vec![];
        // One counter space for numbers handed to unmatched global objects and to project calendars (review F21-2 nit).
        next_free = next_free.max(next[7]);
        map_global_ids(&mut xer, source, &mut next_free, &mut mapping_notes);
        next[7] = next[7].max(next_free);
        baseline_notes.extend(mapping_notes.into_iter().map(|note| format!("Baseline {:?}: {note}", b.name)));
        // The standard baseline Id is "<project Id> - <name>"; a name that already starts with the project's name adds only its tail.
        let own_name = project_row(&xer, "").ok().map(|r| g(&r, "proj_short_name").to_owned()).unwrap_or_default();
        let tail = b.name.strip_prefix(&format!("{own_name} - ")).unwrap_or(&b.name);
        let mut id = format!("{project_code} - {tail}");
        if id.chars().count() > 40 || !ids.insert(id.to_ascii_lowercase()) {
            id = format!("{project_code} - B{}", n + 1);
            if id.chars().count() > 40 || !ids.insert(id.to_ascii_lowercase()) {
                return Err(format!("Baseline {:?} has no unique baseline Id of at most 40 characters for project {project_code:?}.", b.name));
            }
        }
        set_cell(&mut xer, "PROJECT", "proj_short_name", |_, _| true, &id);
        set_cell(&mut xer, "PROJWBS", "wbs_name", |t, r| cell_of(t, r, "proj_node_flag") == "Y", &b.name);
        set_cell(&mut xer, "PROJECT", "sum_base_proj_id", |_, _| true, "");
        let spec = BaselineSpec {
            id: id.clone(),
            name: b.name.clone(),
            type_name: b.type_name.clone().unwrap_or_default(),
            original_project: main_pid.clone(),
            date_added: b.date_added.as_deref().and_then(stored_date_time),
            last_update: b.last_update.as_deref().and_then(stored_date_time),
        };
        let written = write(&xer, &id, &[], &Role::Baseline(&spec))?;
        let text = String::from_utf8(written.bytes).map_err(|e| e.to_string())?;
        let lines: Vec<&str> = text.split("\r\n").collect();
        let start = lines.iter().position(|l| *l == "  <BaselineProject>").ok_or("The baseline's XML holds no BaselineProject")?;
        let end = lines.iter().rposition(|l| *l == "  </BaselineProject>").ok_or("The baseline's XML holds no BaselineProject")?;
        blocks.push(lines[start..=end].iter().map(|l| (*l).to_owned()).collect());
        baseline_notes.extend(written.not_written.into_iter().map(|note| format!("Baseline {:?}: {note}", b.name)));
        if b.project_baseline {
            current = Some(object_id.clone());
        }
        refs.push(BaselineRef { object_id, type_name: spec.type_name.clone(), name: b.name.clone() });
    }
    let mut written = write(xer, project_code, risks, &Role::Main { refs: &refs, current: current.as_deref() })?;
    let text = String::from_utf8(std::mem::take(&mut written.bytes)).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = text.split("\r\n").map(str::to_owned).collect();
    let at = lines.iter().rposition(|l| l == "  </Project>").ok_or("The XML holds no Project")? + 1;
    let tail = lines.split_off(at);
    for block in blocks {
        lines.extend(block);
    }
    lines.extend(tail);
    written.bytes = lines.join("\r\n").into_bytes();
    let mut notes: BTreeSet<String> = written.not_written.drain(..).collect();
    notes.extend(baseline_notes);
    written.not_written = notes.into_iter().collect();
    Ok(written)
}

/// A stored baseline date ("YYYY-MM-DD HH:MM" as SAM keeps it, or a date-time) as XML writes it, seconds included.
fn stored_date_time(text: &str) -> Option<String> {
    let t = text.trim().replace('T', " ");
    ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"]
.iter()
.find_map(|f| NaiveDateTime::parse_from_str(&t, f).ok())
.map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
}

/// The 25.12 release XML of the project `project_code` in `xer` (a standard-form XER: SAM's own export).
pub fn from_xer(xer: &XerDocument, project_code: &str) -> Result<Written> {
    from_xer_with_risks(xer, project_code, &[])
}

/// The same XML with the project's risks (gapsF2b): `risks` are the project's own records, matched to the XER's PRORISK
/// rows by risk code; a risk without a row is named in `not_written`.
pub fn from_xer_with_risks(xer: &XerDocument, project_code: &str, risks: &[sam_domain::risk::ProjectRisk]) -> Result<Written> {
    write(xer, project_code, risks, &Role::Main { refs: &[], current: None })
}

/// What the element written is: the Project (with the baselines it lists) or one of its BaselineProjects.
enum Role<'a> {
    Main { refs: &'a [BaselineRef], current: Option<&'a str> },
    Baseline(&'a BaselineSpec),
}

/// A baseline as the Project lists it: its ObjectId, Baseline Type name (empty for the standard <None>) and Name.
struct BaselineRef {
    object_id: String,
    type_name: String,
    name: String,
}

/// What a BaselineProject holds beyond a Project's fields (refapibo BaselineProjectType; the 25.12 release's export).
struct BaselineSpec {
    id: String,
    name: String,
    type_name: String,
    original_project: String,
    date_added: Option<String>,
    last_update: Option<String>,
}

fn write(xer: &XerDocument, project_code: &str, risks: &[sam_domain::risk::ProjectRisk], role: &Role) -> Result<Written> {
    READ_COLUMNS.with(|read| read.borrow_mut().clear());
    // A project whose risks are only the file's PRORISK rows (an import not yet adopted, or one read from XML) still writes them:
    // the register the file holds is read as `risk_compat::read` reads it, against SAM's default matrix.
    let from_file;
    let risks = if risks.is_empty() && xer.table(crate::risk_compat::table_of(xer)).is_ok() {
        match crate::risk_compat::read(xer, &sam_domain::risk::RiskMatrix::default()) {
            Ok(read) => {
                from_file = read.risks;
                &from_file[..]
            }
            Err(_) => risks,
        }
    } else {
        risks
    };
    let projects = rows(xer, "PROJECT");
    let p = projects
.iter()
.find(|r| g(r, "proj_short_name") == project_code)
.or(if projects.len() == 1 { projects.first() } else { None })
.ok_or_else(|| format!("The XER has no project {project_code:?}"))?;
    let pid = g(p, "proj_id").to_owned();
    let wbs: Vec<Row> = rows(xer, "PROJWBS").into_iter().filter(|w| g(w, "proj_id") == pid).collect();
    let root = wbs.iter().find(|w| g(w, "proj_node_flag") == "Y").ok_or("The project has no project WBS node")?;
    let data_date = g(p, "last_recalc_date").to_owned();
    let mut notes = BTreeSet::new();
    let calendars = rows(xer, "CALENDAR");
    let mut cals = BTreeMap::new();
    for row in &calendars {
        match Cal::read(row) {
            Ok(cal) => {
                cals.insert(g(row, "clndr_id").to_owned(), cal);
            }
            Err(e) => {
                notes.insert(format!("{e}: its work week is not written"));
            }
        }
    }
    let tasks: Vec<Row> = rows(xer, "TASK").into_iter().filter(|t| g(t, "proj_id") == pid).collect();
    let assignment_rows = rows(xer, "TASKRSRC");
    let mut assignments: BTreeMap<&str, Vec<&Row>> = BTreeMap::new();
    for a in &assignment_rows {
        assignments.entry(g(a, "task_id")).or_default().push(a);
    }
    let risk_tables: &[&str] = if risks.is_empty() { &[] } else { &["PRORISK", "PROJRISK", "RISKTYPE", "TASKRISK"] };
    for table in &xer.tables {
        if !WRITTEN.contains(&table.name.as_str()) && !resources::WRITTEN.contains(&table.name.as_str()) && !risk_tables.contains(&table.name.as_str()) && !table.rows.is_empty() {
            notes.insert(format!(
                "{}: {} record(s) are not written to XML: no source XML export of such records has been captured yet.",
                table.name,
                table.rows.len()
));
        }
    }
    let fintmpl = rows(xer, "FINTMPL");
    let currency_code = xer.header.get(8).map(String::as_str).filter(|c| !c.is_empty()).unwrap_or("USD");
    let currencies = rows(xer, "CURRTYPE");
    let currency = currencies.iter().find(|c| g(c, "curr_short_name") == currency_code).or(currencies.first());

    let mut out = Out(vec![
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>".into(),
        format!("<APIBusinessObjects xmlns=\"{NAMESPACE}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"{NAMESPACE} {SCHEMA_URL}\">", SCHEMA_URL = crate::xml_namespace::schema_url("25.12")),
    ]);
    out.line(1, "<ProjectList>".into());
    out.line(2, format!("<Project ObjectId=\"{pid}\">"));
    out.leaf(3, "Id", &text(g(p, "proj_short_name")));
    out.leaf(3, "Name", &text(g(root, "wbs_name")));
    out.leaf(3, "TemplateId", &opt(g(p, "fintmpl_id")));
    let template = fintmpl.iter().find(|f| g(f, "fintmpl_id") == g(p, "fintmpl_id"));
    out.leaf(3, "TemplateName", &template.map_or(V::Nil, |f| text(g(f, "fintmpl_name"))));
    // lists each baseline under its Project (BaselineTypeName is an element holding only a line break for <None>).
    if let Role::Main { refs, .. } = role {
        for r in refs.iter() {
            out.line(3, format!("<BaselineProject ObjectId=\"{}\">", r.object_id));
            if r.type_name.is_empty() {
                out.line(4, "<BaselineTypeName>".into());
                out.line(4, "</BaselineTypeName>".into());
            } else {
                out.leaf(4, "BaselineTypeName", &text(&r.type_name));
            }
            out.leaf(4, "Name", &text(&r.name));
            out.line(3, "</BaselineProject>".into());
        }
    }
    out.line(2, "</Project>".into());
    out.line(1, "</ProjectList>".into());
    let currency_fields = |c: &Row| {
        BTreeMap::from([
            ("DecimalPlaces", text(g(c, "decimal_digit_cnt"))),
            ("DecimalSymbol", choice(SYMBOL, g(c, "decimal_symbol"))),
            ("DigitGroupingSymbol", choice(SYMBOL, g(c, "digit_group_symbol"))),
            ("ExchangeRate", num(g(c, "base_exch_rate"), V::Nil)),
            ("Id", text(g(c, "curr_short_name"))),
            ("Name", text(g(c, "curr_type"))),
            ("NegativeSymbol", text(g(c, "neg_curr_fmt_type"))),
            ("ObjectId", text(g(c, "curr_id"))),
            ("PositiveSymbol", text(g(c, "pos_curr_fmt_type"))),
            ("Symbol", text(g(c, "curr_symbol"))),
        ])
    };
    // The currencies the file's Currency elements hold: the display (base) currency and, when the base is at exchange rate 1
    // (how the reader tells the base apart), each other currency a resource uses at a rate other than 1. A resource naming any
    // other currency is written without one, so every CurrencyObjectId names a Currency of the file.
    let mut written_currencies: BTreeSet<String> = BTreeSet::new();
    let mut extra_currencies: Vec<&Row> = Vec::new();
    if let Some(c) = currency {
        written_currencies.insert(g(c, "curr_id").to_owned());
        if value(g(c, "base_exch_rate")) == 1.0 {
            let used: BTreeSet<String> = rows(xer, "RSRC").iter().map(|r| g(r, "curr_id").to_owned()).filter(|id| !id.is_empty()).collect();
            for other in &currencies {
                let id = g(other, "curr_id");
                if used.contains(id) && !written_currencies.contains(id) && !g(other, "curr_short_name").is_empty() && value(g(other, "base_exch_rate")) != 1.0 {
                    written_currencies.insert(id.to_owned());
                    extra_currencies.push(other);
                }
            }
        }
    }
    if let Some(c) = currency {
        let fields = currency_fields(c);
        out.line(1, "<DisplayCurrency>".into());
        out.plain(2, "Currency", &fields);
        out.line(1, "</DisplayCurrency>".into());
        resources::before_currency(&mut out, xer);
        out.plain(1, "Currency", &fields);
        for other in extra_currencies {
            out.plain(1, "Currency", &currency_fields(other));
        }
    } else {
        resources::before_currency(&mut out, xer);
        notes.insert("CURRTYPE: the file has no currency, so DisplayCurrency and Currency are not written.".into());
    }
    resources::after_currency(&mut out, xer);
    for o in rows(xer, "OBS") {
        out.plain(1, "OBS", &BTreeMap::from([
            ("Description", text(g(&o, "obs_descr"))),
            ("GUID", guid(g(&o, "guid"))),
            ("Name", text(g(&o, "obs_name"))),
            ("ObjectId", text(g(&o, "obs_id"))),
            ("ParentObjectId", opt(g(&o, "parent_obs_id"))),
            ("SequenceNumber", text(g(&o, "seq_num"))),
        ]));
    }
    let project_calendar = |row: &Row| g(row, "clndr_type") == "CA_Project";
    for row in calendars.iter().filter(|r| !project_calendar(r)) {
        if let Some(cal) = cals.get(g(row, "clndr_id")) {
            calendar_object(&mut out, 1, row, cal)?;
        }
    }
    resources::after_calendars(&mut out, xer, &written_currencies)?;
    let code_types = rows(xer, "ACTVTYPE");
    let enterprise_type = |t: &Row| matches!(g(t, "actv_code_type_scope"), "AS_Global" | "AS_EPS");
    let project_type = |t: &Row| g(t, "actv_code_type_scope") == "AS_Project" && g(t, "proj_id") == pid;
    let enterprise_ids: BTreeSet<String> = code_types.iter().filter(|t| enterprise_type(t)).map(|t| g(t, "actv_code_type_id").to_owned()).collect();
    let project_ids: BTreeSet<String> = code_types.iter().filter(|t| project_type(t)).map(|t| g(t, "actv_code_type_id").to_owned()).collect();
    let code_values = rows(xer, "ACTVCODE");
    for t in code_types.iter().filter(|t| enterprise_type(t)) {
        out.plain(1, "ActivityCodeType", &code_type_fields(t, &pid));
    }
    for v in code_values.iter().filter(|v| enterprise_ids.contains(g(v, "actv_code_type_id"))) {
        out.plain(1, "ActivityCode", &code_value_fields(v));
    }
    let mut activity_codes: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for link in rows(xer, "TASKACTV").iter().filter(|l| g(l, "proj_id") == pid) {
        let code_type = g(link, "actv_code_type_id");
        if enterprise_ids.contains(code_type) || project_ids.contains(code_type) {
            activity_codes.entry(g(link, "task_id").to_owned()).or_default().push((code_type.to_owned(), g(link, "actv_code_id").to_owned()));
        }
    }
    for f in &fintmpl {
        out.plain(1, "FinancialPeriodTemplate", &BTreeMap::from([
            ("FinancialPeriodTemplateName", text(g(f, "fintmpl_name"))),
            ("ObjectId", text(g(f, "fintmpl_id"))),
        ]));
    }
    resources::resource_roles(&mut out, xer);
    // The project's assignments and expenses (xchgacct), by their activity.
    let task_rows: BTreeMap<&str, &Row> = tasks.iter().map(|t| (g(t, "task_id"), t)).collect();
    let project_assignments: Vec<&Row> = assignment_rows.iter().filter(|a| g(a, "proj_id") == pid || (g(a, "proj_id").is_empty() && task_rows.contains_key(g(a, "task_id")))).collect();
    // schemacov5: TASKMEMO (an activity's notebook topics) as ActivityNote elements.
    let project_memos: Vec<Row> = rows(xer, "TASKMEMO").into_iter().filter(|m| g(m, "proj_id") == pid || (g(m, "proj_id").is_empty() && task_rows.contains_key(g(m, "task_id")))).collect();
    let project_expenses: Vec<Row> = rows(xer, "PROJCOST").into_iter().filter(|e| g(e, "proj_id") == pid || (g(e, "proj_id").is_empty() && task_rows.contains_key(g(e, "task_id")))).collect();
    let wbs_ids: BTreeSet<&str> = wbs.iter().map(|w| g(w, "wbs_id")).collect();
    let root_wbs = g(root, "wbs_id").to_owned();
    let options: Vec<Row> = if matches!(role, Role::Baseline(_)) { vec![] } else { rows(xer, "SCHEDOPTIONS").into_iter().filter(|s| g(s, "proj_id") == pid).collect() };
    let mut links: Vec<Row> = rows(xer, "TASKPRED").into_iter().filter(|r| g(r, "proj_id") == pid).collect();
    // A relationship to an activity of another project cannot be read back from a single project's XML (the other project is not in
    // the file), so it is left out and the report says so; the activities' external dates stay as the file has them.
    let before = links.len();
    links.retain(|r| g(r, "pred_proj_id").is_empty() || g(r, "pred_proj_id") == pid);
    if links.len() < before {
        notes.insert(format!("{} relationships to activities of another project are not written: SAM's XML keeps only the links inside each project, even when the file holds several projects.", before - links.len()));
    }
    let steps: Vec<Row> = rows(xer, "TASKPROC").into_iter().filter(|r| g(r, "proj_id") == pid).collect();
    let mut activity_notes = BTreeSet::new();
    let mut activities = Vec::with_capacity(tasks.len());
    for t in &tasks {
        let cal = cals.get(g(t, "clndr_id"));
        let rows = assignments.get(g(t, "task_id")).map(Vec::as_slice).unwrap_or(&[]);
        activities.push(activity_fields(t, cal, &data_date, &root_wbs, rows, &mut activity_notes)?);
    }
    notes.extend(activity_notes);
    let mut unwritten: BTreeMap<&str, usize> = BTreeMap::new();
    for t in &tasks {
        for (column, value) in t {
            if column == "early_end_date" && use_early_finish(t, assignments.get(g(t, "task_id")).map(Vec::as_slice).unwrap_or(&[])) {
                continue;
            }
            if !value.is_empty() && column != TABLE_TAG && !TASK_READ.contains(&column.as_str()) {
                *unwritten.entry(column.as_str()).or_default() += 1;
            }
        }
    }
    for (column, count) in unwritten {
        notes.insert(format!("TASK.{column}: {count} activities hold a value that is not written to the XML."));
    }
    // Risks and their activity links (gapsF2b), by the PRORISK rows SAM's export wrote for them.
    let prorisk = rows(xer, crate::risk_compat::table_of(xer));
    let category_names: BTreeMap<String, String> = rows(xer, "RISKTYPE").iter().map(|t| (g(t, "risk_type_id").to_owned(), g(t, "risk_type").to_owned())).collect();
    let task_object: BTreeMap<&str, &str> = tasks.iter().map(|t| (g(t, "task_code"), g(t, "task_id"))).collect();
    let mut risk_elements = Vec::new();
    let mut risk_object_ids: Vec<String> = Vec::new();
    let mut risk_links = Vec::new();
    for r in risks {
        let Some(row) = prorisk.iter().find(|row| (g(row, "risk_code") == r.id || (r.id.strip_prefix('R') == Some(g(row, "risk_id")) && !g(row, "risk_id").is_empty())) && (g(row, "proj_id").is_empty() || g(row, "proj_id") == pid)) else {
            notes.insert(format!("Risk {}: the XER holds no PRORISK row for it; not written.", r.id));
            continue;
        };
        let category = category_names.get(g(row, "risk_type_id")).cloned().unwrap_or_default();
        risk_elements.push(risk_fields(r, row, &pid, &category, &mut notes));
        risk_object_ids.push(g(row, "risk_id").to_owned());
        for activity in &r.activity_ids {
            match task_object.get(activity.as_str()) {
                Some(task) => risk_links.push(BTreeMap::from([
                    ("ActivityObjectId", text(task)),
                    ("ProjectObjectId", text(&pid)),
                    ("RiskObjectId", text(g(row, "risk_id"))),
                ])),
                None => {
                    notes.insert(format!("Risk {}: activity {activity} is not in the export; its ActivityRisk is not written.", r.id));
                }
            }
        }
    }
    let (element, fields) = match role {
        Role::Main { refs, current } => {
            let mut fields = project_fields(p, root);
            if !refs.is_empty() || current.is_some() {
                fields.insert("CurrentBaselineProjectObjectId", current.map_or(V::Nil, text));
            }
            ("Project", fields)
        }
        Role::Baseline(spec) => ("BaselineProject", baseline_project_fields(p, root, spec)),
    };
    let udfs = resources::udfs(xer, &pid, "TASK");
    let wbs_udfs = resources::udfs(xer, &pid, "PROJWBS");
    let assignment_udfs = resources::udfs(xer, &pid, "TASKRSRC");
    let step_udfs = resources::udfs(xer, &pid, "TASKPROC");
    let expense_udfs = resources::udfs(xer, &pid, "PROJCOST");
    let document_udfs = resources::udfs(xer, &pid, "DOCUMENT");
    let issue_udfs = resources::udfs(xer, &pid, "PROJISSU");
    let risk_udfs = resources::udfs(xer, &pid, crate::risk_compat::table_of(xer));
    out.object(1, element, "", &fields, |out, d| {
        for row in calendars.iter().filter(|r| project_calendar(r) && g(r, "proj_id") == pid) {
            if let Some(cal) = cals.get(g(row, "clndr_id")) {
                calendar_object(out, d, row, cal)?;
            }
        }
        for w in wbs.iter().filter(|w| g(w, "proj_node_flag") != "Y") {
            let mut fields = wbs_fields(w, root, &pid);
            if matches!(role, Role::Baseline(_)) {
                // The 25.12 release's BaselineProject WBS holds no earned value settings but ContainsSummaryData and ProjectFlag.
                for key in ["EarnedValueComputeType", "EarnedValueETCComputeType", "EarnedValueETCUserValue", "EarnedValueUserPercent"] {
                    fields.remove(key);
                }
                fields.insert("ContainsSummaryData", text("0"));
                fields.insert("ProjectFlag", text("0"));
            }
            out.object(d, "WBS", "", &fields, |out, d| {
                for udf in wbs_udfs.get(g(w, "wbs_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for m in rows(xer, "WBSSTEP").iter().filter(|m| g(m, "proj_id") == pid || g(m, "proj_id").is_empty()) {
            out.plain(d, "WBSMilestone", &resources::milestone_fields(m, &pid, &root_wbs));
        }
        resources::project_notes(out, d, xer, &pid, &root_wbs, &wbs_ids);
        for r in rows(xer, "PROJTHRS").iter().filter(|r| g(r, "proj_id") == pid) {
            out.plain(d, "ProjectThreshold", &resources::threshold_fields(r, &pid));
        }
        for t in code_types.iter().filter(|t| project_type(t)) {
            out.plain(d, "ActivityCodeType", &code_type_fields(t, &pid));
        }
        for v in code_values.iter().filter(|v| project_ids.contains(g(v, "actv_code_type_id"))) {
            out.plain(d, "ActivityCode", &code_value_fields(v));
        }
        for (t, fields) in tasks.iter().zip(&activities) {
            let codes = activity_codes.get(g(t, "task_id")).map(Vec::as_slice).unwrap_or_default();
            out.object(d, "Activity", "", fields, |out, d| {
                for (code_type, value) in codes {
                    out.plain(d, "Code", &BTreeMap::from([("TypeObjectId", text(code_type)), ("ValueObjectId", text(value))]));
                }
                for udf in udfs.get(g(t, "task_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for a in &project_assignments {
            out.object(d, "ResourceAssignment", "", &resources::assignment_fields(a, task_rows.get(g(a, "task_id")).copied()), |out, d| {
                for udf in assignment_udfs.get(g(a, "taskrsrc_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for e in &project_expenses {
            out.object(d, "ActivityExpense", "", &resources::expense_fields(e, task_rows.get(g(e, "task_id")).copied()), |out, d| {
                for udf in expense_udfs.get(g(e, "cost_item_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for m in &project_memos {
            out.plain(d, "ActivityNote", &BTreeMap::from([
                ("ActivityObjectId", text(g(m, "task_id"))),
                ("Note", match resources::memo(g(m, "task_memo")) { V::Nil => text(""), v => v }),
                ("NotebookTopicObjectId", text(g(m, "memo_type_id"))),
                ("ObjectId", text(g(m, "memo_id"))),
                ("ProjectObjectId", text(&pid)),
                ("WBSObjectId", opt(task_rows.get(g(m, "task_id")).map_or("", |t| g(t, "wbs_id")))),
            ]));
        }
        for s in &steps {
            out.object(d, "ActivityStep", "", &step_fields(s), |out, d| {
                for udf in step_udfs.get(g(s, "proc_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for r in &links {
            out.plain(d, "Relationship", &relationship_fields(r));
        }
        // PROJISSU as ProjectIssue.
        for r in rows(xer, "PROJISSU").iter().filter(|r| g(r, "proj_id") == pid) {
            out.object(d, "ProjectIssue", "", &issue_fields(r, &pid), |out, d| {
                for udf in issue_udfs.get(g(r, "issue_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        // schemacov5: DOCUMENT and TASKDOC as Document and ProjectDocument, after the relationships as the standard schema orders them.
        for r in rows(xer, "DOCUMENT").iter().filter(|r| g(r, "proj_id") == pid) {
            out.object(d, "Document", "", &resources::document_fields(r), |out, d| {
                for udf in document_udfs.get(g(r, "doc_id")).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for r in rows(xer, "TASKDOC").iter().filter(|r| g(r, "proj_id") == pid || (g(r, "proj_id").is_empty() && task_rows.contains_key(g(r, "task_id")))) {
            out.plain(d, "ProjectDocument", &resources::project_document_fields(r, &pid));
        }
        for (fields, risk_id) in risk_elements.iter().zip(&risk_object_ids) {
            out.object(d, "Risk", "", fields, |out, d| {
                for udf in risk_udfs.get(risk_id.as_str()).map(Vec::as_slice).unwrap_or_default() {
                    out.plain(d, "UDF", udf);
                }
                Ok(())
            })?;
        }
        for fields in &risk_links {
            out.plain(d, "ActivityRisk", fields);
        }
        for s in &options {
            out.plain(d, "ScheduleOptions", &schedule_options_fields(s, p));
        }
        if matches!(role, Role::Main { .. }) {
            for udf in resources::udfs(xer, &pid, "PROJECT").get(g(p, "proj_id")).map(Vec::as_slice).unwrap_or_default() {
                out.plain(d, "UDF", udf);
            }
        }
        Ok(())
    })?;
    out.0.push("</APIBusinessObjects>".into());
    // The risk tables are written from the project's own risk records (Risk, ActivityRisk), whose fields carry every PRORISK column (tfR2).
    notes.extend(unread_column_notes(xer, risk_tables));
    Ok(Written { bytes: out.0.join("\r\n").into_bytes(), not_written: notes.into_iter().collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_take_reference_xml_form() {
        // The XER/XML pair of activity A1040 in the development case f-lp1-noloe-compat-questions5-q5-gfs-inside.
        match guid("b1FkJCwPjkyxBrKR2jN6Bg") {
            V::Text(t) => assert_eq!(t, "{2464516F-0F2C-4C8E-B106-B291DA337A06}"),
            _ => panic!("not text"),
        }
        assert!(matches!(guid(""), V::Nil));
        assert_eq!(crate::xml_import::xer_guid("{2464516F-0F2C-4C8E-B106-B291DA337A06}"), "b1FkJCwPjkyxBrKR2jN6Bg");
    }

    fn mini_xer(resources: &[(&str, &str)], calendars: &[(&str, &str)], assignment_resource: &str) -> XerDocument {
        let mut text = String::from("ERMHDR	25.12	2026-11-24	Project	admin	x	db	Project Management	USD
%T	RSRC
%F	rsrc_id	rsrc_short_name	clndr_id
");
        for (id, name) in resources {
            text.push_str(&format!("%R	{id}	{name}	{}
", calendars.first().map_or("", |c| c.0)));
        }
        text.push_str("%T	CALENDAR
%F	clndr_id	clndr_name	clndr_type	proj_id
");
        for (id, name) in calendars {
            text.push_str(&format!("%R	{id}	{name}	CA_Base	
"));
        }
        text.push_str(&format!("%T	TASKRSRC
%F	taskrsrc_id	rsrc_id
%R	1	{assignment_resource}
%E
"));
        XerDocument::parse(text.into_bytes(), crate::TextEncoding::parse("windows1252").unwrap()).unwrap()
    }

    /// F21-2: a resource added after the baseline renumbers the later ones by position; the baseline's assignment must follow the
    /// resource by its short name, not keep its snapshot number.
    #[test]
    fn a_baselines_global_ids_follow_the_main_files_objects_by_identity() {
        let main = mini_xer(&[("3001", "ALEX"), ("3002", "BEA"), ("3003", "CAL")], &[("10", "Std 5 Day"), ("11", "Night")], "3003");
        // The snapshot predates ALEX: BEA was 3001 and CAL 3002; calendars were numbered the other way round.
        let mut snapshot = mini_xer(&[("3001", "BEA"), ("3002", "CAL")], &[("20", "Night"), ("21", "Std 5 Day")], "3002");
        let mut notes = vec![];
        let mut next_free = 5000;
        map_global_ids(&mut snapshot, &main, &mut next_free, &mut notes);
        assert!(notes.is_empty(), "{notes:?}");
        let cell = |x: &XerDocument, t: &str, c: &str, row: usize| {
            let t = x.table(t).unwrap();
            t.rows[row][t.field(c).unwrap()].clone()
        };
        assert_eq!(cell(&snapshot, "TASKRSRC", "rsrc_id", 0), "3003");
        assert_eq!(cell(&snapshot, "RSRC", "rsrc_id", 0), "3002");
        assert_eq!(cell(&snapshot, "CALENDAR", "clndr_id", 0), "11");
        assert_eq!(cell(&snapshot, "CALENDAR", "clndr_id", 1), "10");
        // A resource the main file lacks takes a number nothing else uses and is named.
        let mut gone = mini_xer(&[("3001", "ZED")], &[("10", "Std 5 Day")], "3001");
        map_global_ids(&mut gone, &main, &mut next_free, &mut notes);
        assert_eq!(cell(&gone, "TASKRSRC", "rsrc_id", 0), "5001");
        assert_eq!(notes.len(), 1);
    }
}
