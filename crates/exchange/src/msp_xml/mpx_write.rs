//! MPX writer (EXCHANGE-006): a SAM project, or only its resources, as the MPX text Microsoft Project 4.0
//! saved and the 22.12 release imports and exports (Importing and Exporting Guide v22: File >
//! Export > Microsoft Project > MPX, Project or Resource Only). Records written: the MPX header line, 11
//! default settings (hours per day and week), 12 date settings (year, month, day order), 20, 25 and 26 for
//! each calendar (days from Sunday, shifts, dated exceptions), 30 the project header, 40 and 50 the resource
//! model and resources, 51 a resource's notes, 60 and 70 the task model and tasks, 71 a task's notes, 75 each
//! task's assignments. Field models are written by name (records 40 and 60), the form SAM's MPX reader reads.
//! Dates are YYYY-MM-DD HH:MM.
//!
//! Notes (X11): a note record follows its task or resource row, as in the retained Microsoft Project samples
//! the 75 rows). A Microsoft Project task has one notes field, so an activity's note is its notebook topic
//! Notes (topic ID `notes`, the topic an MPX import writes), else its only notebook note; any other notebook
//! notes are counted as left out. A formatted note is written as its plain text. A line break inside a note is
//! written as the character 0x7F (unverified, like the reader: the retained samples hold only one-line notes).
use super::write::{MspExport, MspExportReport};
use super::Result;
use crate::xlsx_compat::{number_of, Row, Rows};
use crate::{TextEncoding, XerDocument};
use sam_domain::{activity_notebook, sha256, workspace::ProjectDocument};
use std::collections::BTreeMap;

pub const PROFILE_MPX_EXPORT: &str = "sam_mpx_export_v1";
const NOTE: &str = "SAM's own MPX writing from the published Microsoft Project 4.0 record layouts; not opened in Microsoft Project, so no parity is claimed. Dates and float are not written. Notes are written as plain text with line breaks as 0x7F (not confirmed against Microsoft Project). MPX has no field for an Activity ID, an activity's own calendar or its activity and duration types, so SAM keeps them in the task fields Text1, Text2 and Text3 and the project's ID in the header's Comments: SAM reads them back, Microsoft Project shows them as plain text and does not apply them (every activity then runs on the project calendar).";

/// A note as one MPX field: each line break (CR LF, CR or LF) becomes 0x7F, which SAM's reader reads back as a
/// line break. SAM's notes hold no 0x7F of their own (it is a control character, which notes refuse).
fn note_field(text: &str) -> String {
    text.replace("\r\n", "\u{7f}").replace(['\r', '\n'], "\u{7f}")
}

/// The note each activity writes (see the module notes) and how many notebook notes are left out.
fn task_notes(doc: &ProjectDocument) -> Result<(BTreeMap<String, String>, usize)> {
    if doc.activity_notes.is_empty() {
        return Ok((BTreeMap::new(), 0));
    }
    let notes = activity_notebook::edit_document(doc)
.map_err(|e| format!("The activity notebook cannot be written into MPX ({e}). Nothing was written."))?;
    let mut by_activity: BTreeMap<String, Vec<&activity_notebook::ActivityNote>> = BTreeMap::new();
    for n in &notes {
        by_activity.entry(n.activity_id.clone()).or_default().push(n);
    }
    let (mut chosen, mut left_out) = (BTreeMap::new(), 0);
    for (activity, list) in by_activity {
        let pick = list.iter().find(|n| n.topic_id.eq_ignore_ascii_case(super::MSP_NOTES_TOPIC_ID)).or(match list.as_slice() {
            [only] => Some(only),
            _ => None,
        });
        left_out += list.len() - usize::from(pick.is_some());
        if let Some(n) = pick {
            chosen.insert(activity, n.text.clone());
        }
    }
    Ok((chosen, left_out))
}

/// One field: quoted when it holds a comma, a quote or a line break.
fn cell(v: &str) -> String {
    if v.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v.to_owned()
    }
}
fn line(out: &mut String, fields: &[String]) {
    out.push_str(&fields.iter().map(|f| cell(f)).collect::<Vec<_>>().join(","));
    out.push_str("\r\n");
}
/// A units-per-hour figure (1 is one resource) as MPX's percentage of the resource, without trailing zeros: 0.5 is "50%".
fn percent_text(units: f64) -> String {
    let s = format!("{:.4}", units * 100.0);
    format!("{}%", s.trim_end_matches('0').trim_end_matches('.'))
}
/// The activity and duration types SAM keeps in Text3 (see `NOTE`), as SAM's own codes.
fn own_types(a: &sam_domain::schedule::Activity) -> String {
    let task = match a.activity_type.as_str() {
        "task_dependent" => "TT_Task",
        "resource_dependent" => "TT_Rsrc",
        "start_milestone" => "TT_Mile",
        "finish_milestone" => "TT_FinMile",
        _ => "",
    };
    let duration = match a.duration_type.as_str() {
        "fixed_duration_and_units" => "DT_FixedDUR2",
        "fixed_units" => "DT_FixedQty",
        "fixed_duration" => "DT_FixedDrtn",
        "fixed_units_per_time" => "DT_FixedRate",
        _ => "",
    };
    let percent = match a.percent_complete_type.as_str() {
        "physical" => "CP_Phys",
        "units" => "CP_Units",
        _ => "CP_Drtn",
    };
    format!("{task}|{duration}|{percent}")
}
fn hours_text(minutes: i64) -> String {
    let h = minutes as f64 / 60.0;
    let s = format!("{h:.2}");
    format!("{}h", s.trim_end_matches('0').trim_end_matches('.'))
}

/// A calendar's name in the MPX file: its ID with "Calendar" before it, unless the ID already begins so (an imported
/// calendar's ID is "Calendar 1001: Standard"), which gave "Calendar Calendar 1001: Standard".
fn calendar_name(id: &str) -> String {
    if id.starts_with("Calendar ") { id.to_owned() } else { format!("Calendar {id}") }
}

/// The project (or only its resources) as MPX text, from the typed project alone.
pub fn export_mpx(doc: &ProjectDocument, resources_only: bool) -> Result<MspExport> {
    export_mpx_with_xer(doc, resources_only, None)
}

/// A project read from an XER keeps its resources and assignments in the retained file's RSRC and TASKRSRC tables, not
/// as typed local assignments (the Microsoft Project XML writer reads them from the XER form). `xer` is that XER form
/// (the project's own XER export): when the project has no typed resources, MPX writes the resources and assignments
/// from it, so MPX and XML carry the same assignments (audit r34 finding 3).
pub fn export_mpx_with_xer(doc: &ProjectDocument, resources_only: bool, xer: Option<&[u8]>) -> Result<MspExport> {
    let xer_doc = match xer.filter(|_| doc.resource_directory.is_empty()) {
        None => None,
        Some(bytes) => Some(match XerDocument::parse(bytes.to_vec(), TextEncoding::Utf8) {
            Ok(d) => d,
            Err(_) => XerDocument::parse(bytes.to_vec(), TextEncoding::Windows1252)?,
        }),
    };
    // (rsrc_id -> MPX resource number, rsrc_id -> hour-based) and task_code -> its TASKRSRC rows.
    let mut source_resources: BTreeMap<String, (usize, bool)> = BTreeMap::new();
    let mut source_assignments: BTreeMap<String, Vec<Row<'_>>> = BTreeMap::new();
    let (mut assignments, mut assignments_left_out) = (0usize, 0usize);
    let input = &doc.input;
    let mut out = String::new();
    line(&mut out, &["MPX".into(), "SAM Scheduler".into(), "4.0".into(), "ANSI".into()]);
    let primary = &input.calendar;
    let per_day = i64::from(primary.hours_per_day.minutes());
    let per_week = i64::from(primary.hours_per_week.minutes());
    let hours = |m: i64| format!("{}", m as f64 / 60.0);
    // 11: default duration units (1 hours), duration fixed (0), work units (1 hours), hours per day, hours per week.
    line(&mut out, &["11".into(), "1".into(), "0".into(), "1".into(), hours(per_day), hours(per_week)]);
    // 12: date order 2 (year, month, day), 24-hour time, default start time, date separator, time separator.
    line(&mut out, &["12".into(), "2".into(), "1".into(), "08:00".into(), "-".into(), ":".into()]);
    let mut calendars = 0;
    if !resources_only {
        for c in input.calendars() {
            calendars += 1;
            let mut rec = vec!["20".to_string(), calendar_name(&c.id)];
            // MPX days run Sunday 1 to Saturday 7; SAM's ISO weekdays run Monday 1 to Sunday 7.
            let iso = |mpx_day: u32| if mpx_day == 1 { 7 } else { mpx_day - 1 };
            let shifts_of = |d: u32| -> Vec<[String; 2]> {
                if !c.working_weekdays.contains(&d) {
                    return vec![];
                }
                c.weekday_intervals.get(&d).cloned().unwrap_or_else(|| c.work_intervals.clone())
            };
            for mpx_day in 1..=7 {
                rec.push(if shifts_of(iso(mpx_day)).is_empty() { "0" } else { "1" }.into());
            }
            line(&mut out, &rec);
            for mpx_day in 1..=7 {
                let s = shifts_of(iso(mpx_day));
                if s.is_empty() {
                    continue;
                }
                if s.len() > 3 {
                    return Err(format!("Calendar {}: a day with more than three shifts cannot be written into MPX. Nothing was written.", c.id));
                }
                let mut rec = vec!["25".to_string(), mpx_day.to_string()];
                for [from, to] in s {
                    rec.push(from);
                    rec.push(to);
                }
                line(&mut out, &rec);
            }
            for v in &c.exceptions {
                let o = sam_domain::schedule::DatedCalendarOverride::read(v)
.map_err(|_| format!("Calendar {}: an exception record SAM does not recognize. Nothing was written.", c.id))?;
                let day = o.date.get(..10).unwrap_or_default().to_string();
                if o.work_intervals.len() > 3 {
                    return Err(format!("Calendar {}: the exception on {day} has more than three shifts, which MPX cannot carry. Nothing was written.", c.id));
                }
                let mut rec = vec!["26".to_string(), day.clone(), day, if o.work_intervals.is_empty() { "0" } else { "1" }.into()];
                for [from, to] in &o.work_intervals {
                    rec.push(from.clone());
                    rec.push(to.clone());
                }
                line(&mut out, &rec);
            }
        }
        // 30: project, company, manager, calendar, start date, finish date, schedule from (0 start), current date.
        line(
            &mut out,
            &[
                "30".into(),
                doc.name.clone(),
                String::new(),
                String::new(),
                calendar_name(&primary.id),
                input.project.planned_start.clone(),
                String::new(),
                "0".into(),
                input.project.data_date.clone(),
                // Comments: SAM keeps the project's ID here (MPX has no field for it beside the title).
                format!("SAM project ID: {}", input.project.id),
            ],
);
    }
    // Resources, each followed by its notes (51) when it has any.
    let mut notes_written = 0;
    let mut resource_ids: BTreeMap<&str, usize> = BTreeMap::new();
    if !doc.resource_directory.is_empty() {
        line(&mut out, &["40".into(), "ID".into(), "Unique ID".into(), "Name".into(), "Initials".into(), "Max Units".into(), "Standard Rate".into()]);
        for (n, r) in doc.resource_directory.iter().enumerate() {
            let id = n + 1;
            resource_ids.insert(r.id.as_str(), id);
            let max = r.capacity_units_per_hour.as_deref().and_then(|v| v.parse::<f64>().ok()).map(|v| format!("{}%", v * 100.0)).unwrap_or_default();
            let rate = r.flat_price_per_hour.as_ref().map(|m| format!("{}/h", m.amount)).unwrap_or_default();
            line(&mut out, &["50".into(), id.to_string(), id.to_string(), r.name.clone(), r.id.clone(), max, rate]);
            if let Some(text) = r.notes.as_deref().filter(|t| !t.trim().is_empty()) {
                line(&mut out, &["51".into(), note_field(text)]);
                notes_written += 1;
            }
        }
    } else if let Some(x) = &xer_doc {
        let rsrcs = Rows::of(x, "RSRC").each();
        if !rsrcs.is_empty() {
            line(&mut out, &["40".into(), "ID".into(), "Unique ID".into(), "Name".into(), "Initials".into(), "Max Units".into(), "Standard Rate".into()]);
            for (n, r) in rsrcs.iter().enumerate() {
                let id = n + 1;
                // Hours are the unit of work for people, equipment and non-labor resources; a material's quantity is not hours.
                source_resources.insert(r.get("rsrc_id").to_owned(), (id, r.get("rsrc_type") != "RT_Mat"));
                let max = Some(r.get("def_qty_per_hr")).filter(|v| !v.is_empty()).map(|v| format!("{}%", number_of(v) * 100.0)).unwrap_or_default();
                let short = if r.get("rsrc_short_name").is_empty() { r.get("rsrc_name") } else { r.get("rsrc_short_name") };
                line(&mut out, &["50".into(), id.to_string(), id.to_string(), r.get("rsrc_name").to_owned(), short.to_owned(), max, String::new()]);
                if !r.get("rsrc_notes").trim().is_empty() {
                    line(&mut out, &["51".into(), note_field(r.get("rsrc_notes"))]);
                    notes_written += 1;
                }
            }
        } else if resources_only {
            return Err("The project has no resources to write. Nothing was written.".into());
        }
        let code_of: BTreeMap<&str, &str> = Rows::of(x, "TASK").each().into_iter().map(|t| (t.get("task_id"), t.get("task_code"))).collect();
        for a in Rows::of(x, "TASKRSRC").each() {
            if let Some(code) = code_of.get(a.get("task_id")) {
                source_assignments.entry((*code).to_owned()).or_default().push(a);
            }
        }
    } else if resources_only {
        return Err("The project has no resources to write. Nothing was written.".into());
    }
    let mut activities = 0;
    let mut relationships = 0;
    let mut notes_left_out = 0;
    if !resources_only {
        let (task_note, left_out) = task_notes(doc)?;
        notes_left_out = left_out;
        if !doc.interproject_relationships.is_empty() {
            return Err("Relationships to other projects cannot be written into MPX. Nothing was written.".into());
        }
        line(
            &mut out,
            &["60", "ID", "Unique ID", "Name", "Outline Level", "Duration", "Remaining Duration", "Actual Start", "Actual Finish", "Percent Complete", "Milestone", "Summary", "WBS", "Constraint Type", "Constraint Date", "Unique ID Predecessors", "Text1", "Text2", "Text3"]
.map(String::from),
);
        // WBS as summary tasks, depth first; activities under their node (as the XML writer orders them).
        let roots: Vec<&str> = input.wbs.iter().filter(|w| w.parent.is_none()).map(|w| w.id.as_str()).collect();
        let [root] = roots.as_slice() else {
            return Err("The project's WBS has no single root node. Nothing was written.".into());
        };
        type Item<'a> = (u32, &'a str, Option<&'a sam_domain::schedule::Activity>);
        fn walk<'a>(input: &'a sam_domain::schedule::ProjectSnapshot, node: &'a str, depth: u32, order: &mut Vec<Item<'a>>) {
            for a in input.activities.iter().filter(|a| a.wbs == node) {
                order.push((depth, a.id.as_str(), Some(a)));
            }
            for w in input.wbs.iter().filter(|w| w.parent.as_deref() == Some(node)) {
                order.push((depth, w.id.as_str(), None));
                walk(input, w.id.as_str(), depth + 1, order);
            }
        }
        let mut order: Vec<Item<'_>> = vec![];
        walk(input, root, 1, &mut order);
        let uid_of: BTreeMap<&str, usize> = order.iter().enumerate().filter(|(_, (_, _, a))| a.is_some()).map(|(n, (_, id, _))| (*id, n + 1)).collect();
        for (n, (depth, id, activity)) in order.iter().enumerate() {
            let uid = n + 1;
            match activity {
                None => {
                    let title = doc.wbs_names.get(*id).cloned().unwrap_or_else(|| (*id).to_owned());
                    line(&mut out, &["70".into(), uid.to_string(), uid.to_string(), title, depth.to_string(), String::new(), String::new(), String::new(), String::new(), String::new(), "No".into(), "Yes".into(), (*id).to_owned(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()]);
                }
                Some(a) => {
                    activities += 1;
                    let refuse = |why: &str| format!("Activity {}: {why} cannot be written into MPX. Nothing was written.", a.id);
                    let milestone = match a.activity_type.as_str() {
                        "task_dependent" | "resource_dependent" => false,
                        "start_milestone" | "finish_milestone" => true,
                        other => return Err(refuse(&format!("the activity type {other:?}"))),
                    };
                    let duration = i64::from(a.duration_hours.minutes());
                    let remaining = a.remaining_duration_hours.map_or(duration, |h| i64::from(h.minutes()));
                    let percent = if duration > 0 { ((duration - remaining).max(0) * 100 / duration).to_string() } else if a.status == "completed" { "100".into() } else { "0".into() };
                    let (ctype, cdate) = match a.constraints.first() {
                        None => (String::new(), String::new()),
                        Some(c) => {
                            if a.constraints.len() > 1 {
                                return Err(refuse("a second constraint"));
                            }
                            let kind = c.get("kind").and_then(|v| v.as_str()).unwrap_or_default();
                            let code = match kind {
                                "sam_start_on_v1" => "2",
                                "sam_finish_on_v1" => "3",
                                "sam_start_on_or_after_v1" => "4",
                                "sam_start_on_or_before_v1" => "5",
                                "sam_finish_on_or_after_v1" => "6",
                                "sam_finish_on_or_before_v1" => "7",
                                "sam_as_late_as_possible_v1" => "1",
                                other => return Err(refuse(&format!("the constraint {other:?} (Mandatory Start and Mandatory Finish have no MPX equivalent)"))),
                            };
                            (code.to_owned(), c.get("date").and_then(|v| v.as_str()).unwrap_or_default().to_owned())
                        }
                    };
                    let mut preds = vec![];
                    for r in input.relationships.iter().filter(|r| r.successor == a.id) {
                        let p = uid_of.get(r.predecessor.as_str()).ok_or_else(|| refuse(&format!("a link from the unknown activity {}", r.predecessor)))?;
                        let kind = match r.relationship_type.as_str() {
                            k @ ("FS" | "SS" | "FF" | "SF") => k,
                            other => return Err(refuse(&format!("the relationship type {other:?}"))),
                        };
                        let lag = i64::from(r.lag_hours.minutes());
                        let lag_text = if lag == 0 { String::new() } else if lag > 0 { format!("+{}", hours_text(lag)) } else { format!("-{}", hours_text(-lag)) };
                        preds.push(format!("{p}{kind}{lag_text}"));
                        relationships += 1;
                    }
                    line(
                        &mut out,
                        &[
                            "70".into(),
                            uid.to_string(),
                            uid.to_string(),
                            doc.activity_names.get(&a.id).cloned().unwrap_or_default(),
                            depth.to_string(),
                            hours_text(if milestone { 0 } else { duration }),
                            hours_text(if milestone { 0 } else { remaining }),
                            a.actual_start.clone().unwrap_or_default(),
                            a.actual_finish.clone().unwrap_or_default(),
                            percent,
                            if milestone { "Yes" } else { "No" }.into(),
                            "No".into(),
                            a.wbs.clone(),
                            ctype,
                            cdate,
                            preds.join(","),
                            a.id.clone(),
                            calendar_name(&a.calendar),
                            own_types(a),
                        ],
);
                    // The task's notes (71) directly after its row, before its assignments.
                    if let Some(text) = task_note.get(&a.id).filter(|t| !t.trim().is_empty()) {
                        line(&mut out, &["71".into(), note_field(text)]);
                        notes_written += 1;
                    }
                    for src in source_assignments.get(a.id.as_str()).map(Vec::as_slice).unwrap_or_default() {
                        // A Microsoft Project work figure is the task's total work: actual plus remaining.
                        let Some((rid, hours)) = source_resources.get(src.get("rsrc_id")).copied() else {
                            assignments_left_out += 1;
                            continue;
                        };
                        if !hours {
                            assignments_left_out += 1;
                            continue;
                        }
                        let actual = number_of(src.get("act_reg_qty")) + number_of(src.get("act_ot_qty"));
                        let total = if src.get("remain_qty").is_empty() { number_of(src.get("target_qty")) } else { actual + number_of(src.get("remain_qty")) };
                        let minutes = |h: f64| (h * 60.0).round() as i64;
                        let units = Some(number_of(src.get("target_qty_per_hr"))).filter(|v| *v > 0.0).map_or_else(|| "100%".to_owned(), percent_text);
                        line(&mut out, &["75".into(), rid.to_string(), units, hours_text(minutes(total)), String::new(), hours_text(minutes(actual)), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), rid.to_string()]);
                        assignments += 1;
                    }
                    for v in &a.resources {
                        let r: sam_domain::assignments::ResourceAssignment = serde_json::from_value(v.clone()).map_err(|_| refuse("an assignment SAM does not recognize"))?;
                        let rid = resource_ids.get(r.resource_id.as_str()).ok_or_else(|| refuse(&format!("an assignment of {}, not in the project's resources,", r.resource_id)))?;
                        let minutes = |h: &str| sam_domain::work_time::parse_minutes(h).map_err(|_| refuse(&format!("hours {h:?}")));
                        let work = minutes(&r.planned_units_hours)?;
                        let actual = r.actual_units_hours.as_deref().map(minutes).transpose()?.unwrap_or(0);
                        // 75: resource ID, units, work, planned work, actual work, overtime work, cost, planned cost,
                        // actual cost, start, finish, delay, resource unique ID.
                        let units = r.fixed_units_per_hour.as_deref().and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0).map_or_else(|| "100%".to_owned(), percent_text);
                        line(&mut out, &["75".into(), rid.to_string(), units, hours_text(work), String::new(), hours_text(actual), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), rid.to_string()]);
                        assignments += 1;
                    }
                }
            }
        }
    }
    let bytes = out.into_bytes();
    Ok(MspExport {
        report: MspExportReport {
            profile: PROFILE_MPX_EXPORT,
            sha256: sha256(&bytes),
            bytes: bytes.len(),
            activities,
            summary_tasks: 0,
            relationships,
            calendars,
            notes_written,
            notes_left_out,
            assignments,
            assignments_left_out,
            fields_left_out: Vec::new(),
            remarks: Vec::new(),
            assignments_left_out_reason: if assignments_left_out == 0 {
                String::new()
            } else {
                format!("{assignments_left_out} assignments of material resources were left out: MPX work is in hours and a material is counted in quantity, so writing it would give a wrong figure.")
            },
            note: NOTE,
        },
        bytes,
    })
}
