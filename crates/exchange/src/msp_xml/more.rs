//! What a Microsoft Project file holds beside the schedule itself: custom fields, outline codes, baselines, fixed costs, notes of
//! summary tasks and the pauses of a split task. Read into the neutral project, then set in the SAM project where it has a place.
use super::{Project, Result, Task, read::Doc, tidy::label};
use chrono::NaiveDateTime;
use sam_domain::workspace::ProjectDocument;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind { Text, Number, Cost, Date, Start, Finish, Duration, Flag, Code }

// PjField numbers of the task fields a person can use as they like, as Microsoft Project itself gives them. They run in no order.
const TEXTS: [i64; 30] = [
    188743731, 188743734, 188743737, 188743740, 188743743, 188743746, 188743747, 188743748, 188743749, 188743750, 188743997, 188743998, 188743999, 188744000, 188744001,
    188744002, 188744003, 188744004, 188744005, 188744006, 188744007, 188744008, 188744009, 188744010, 188744011, 188744012, 188744013, 188744014, 188744015, 188744016,
];
const NUMBERS: [i64; 20] = [
    188743767, 188743768, 188743769, 188743770, 188743771, 188743982, 188743983, 188743984, 188743985, 188743986, 188743987, 188743988, 188743989, 188743990, 188743991,
    188743992, 188743993, 188743994, 188743995, 188743996,
];
const DATES: [i64; 10] = [188743945, 188743946, 188743947, 188743948, 188743949, 188743950, 188743951, 188743952, 188743953, 188743954];
const STARTS: [i64; 10] = [188743732, 188743735, 188743738, 188743741, 188743744, 188743962, 188743964, 188743966, 188743968, 188743970];
const FINISHES: [i64; 10] = [188743733, 188743736, 188743739, 188743742, 188743745, 188743963, 188743965, 188743967, 188743969, 188743971];
const COSTS: [i64; 10] = [188743786, 188743787, 188743788, 188743938, 188743939, 188743940, 188743941, 188743942, 188743943, 188743944];
const DURATIONS: [i64; 10] = [188743783, 188743784, 188743785, 188743955, 188743956, 188743957, 188743958, 188743959, 188743960, 188743961];
const FLAGS: [i64; 20] = [
    188743752, 188743753, 188743754, 188743755, 188743756, 188743757, 188743758, 188743759, 188743760, 188743761, 188743972, 188743973, 188743974, 188743975, 188743976,
    188743977, 188743978, 188743979, 188743980, 188743981,
];
const CODES: [i64; 10] = [188744096, 188744098, 188744100, 188744102, 188744104, 188744106, 188744108, 188744110, 188744112, 188744114];

/// Every kind with its fields and its name in Microsoft Project.
pub(crate) const KINDS: [(Kind, &[i64], &str); 9] = [
    (Kind::Text, &TEXTS, "Text"), (Kind::Number, &NUMBERS, "Number"), (Kind::Cost, &COSTS, "Cost"), (Kind::Date, &DATES, "Date"), (Kind::Start, &STARTS, "Start"),
    (Kind::Finish, &FINISHES, "Finish"), (Kind::Duration, &DURATIONS, "Duration"), (Kind::Flag, &FLAGS, "Flag"), (Kind::Code, &CODES, "Outline Code"),
];
/// The kind of a custom task field and its place among them: 188743750 is Text, 10.
pub(crate) fn custom(field: i64) -> Option<(Kind, usize)> {
    KINDS.iter().find_map(|(kind, fields, _)| fields.iter().position(|f| *f == field).map(|at| (*kind, at + 1)))
}
pub(crate) fn number_of(kind: Kind, at: usize) -> Option<i64> {
    KINDS.iter().find(|(k, _, _)| *k == kind).and_then(|(_, fields, _)| fields.get(at.checked_sub(1)?)).copied()
}
/// `Text10`, `Outline Code1`: the field's own name.
pub(crate) fn own_name(kind: Kind, at: usize) -> String {
    format!("{}{at}", KINDS.iter().find(|(k, _, _)| *k == kind).map_or("", |(_, _, name)| name))
}

/// The custom fields of resources: their numbers in an.mpp, to which the XML adds OF_RESOURCES. SAM keeps them in the file, by these numbers.
pub(crate) const OF_RESOURCES: i64 = 0x0C40_0000;
const RESOURCE_KINDS: [(Kind, &[u16], &str); 9] = [
    (Kind::Text, &[8, 9, 30, 31, 32, 97, 98, 99, 100, 101, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234, 235, 236, 237, 238, 239, 240, 241, 242, 243, 244], "Text"),
    (Kind::Number, &[112, 113, 114, 115, 116, 205, 206, 207, 208, 209, 210, 211, 212, 213, 214, 215, 216, 217, 218, 219], "Number"),
    (Kind::Cost, &[123, 124, 125, 166, 167, 168, 169, 170, 171, 172], "Cost"), (Kind::Date, &[173, 174, 175, 176, 177, 178, 179, 180, 181, 182], "Date"),
    (Kind::Start, &[102, 103, 104, 105, 106, 220, 221, 222, 223, 224], "Start"), (Kind::Finish, &[107, 108, 109, 110, 111, 190, 191, 192, 193, 194], "Finish"),
    (Kind::Duration, &[117, 118, 119, 183, 184, 185, 186, 187, 188, 189], "Duration"),
    (Kind::Flag, &[127, 128, 129, 130, 131, 132, 133, 134, 135, 126, 195, 196, 197, 198, 199, 200, 201, 202, 203, 204], "Flag"),
    (Kind::Code, &[278, 280, 282, 284, 286, 288, 290, 292, 294, 296], "Outline Code"),
];
/// The kind of a custom resource field and its place among them.
pub(crate) fn resource_custom(field: i64) -> Option<(Kind, usize)> {
    let number = u16::try_from(field - OF_RESOURCES).ok()?;
    RESOURCE_KINDS.iter().find_map(|(kind, fields, _)| fields.iter().position(|f| *f == number).map(|at| (*kind, at + 1)))
}
pub(crate) fn resource_fields() -> impl Iterator<Item = (Kind, usize, i64)> {
    RESOURCE_KINDS.iter().flat_map(|(kind, fields, _)| fields.iter().enumerate().map(|(at, f)| (*kind, at + 1, OF_RESOURCES + i64::from(*f))))
}

/// The name a person gave a custom field, where they gave one.
#[derive(Clone, Debug)]
pub(crate) struct Field {
    pub field: i64,
    pub alias: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct CodeRow {
    pub id: String,
    pub parent: Option<String>,
    pub name: String,
    pub description: String,
}
/// The values an outline code can take.
#[derive(Clone, Debug, Default)]
pub(crate) struct CodeTable {
    pub field: i64,
    pub rows: Vec<CodeRow>,
}
/// What one baseline (0 to 10) says of a task or an assignment. Minutes; money in the currency's own unit.
#[derive(Clone, Debug, Default)]
pub(crate) struct Planned {
    pub number: u32,
    pub start: Option<String>,
    pub finish: Option<String>,
    pub duration: Option<i64>,
    pub work: Option<i64>,
    pub cost: f64,
}

/// Money in the file: hundredths of the currency's unit.
pub(crate) fn hundredths(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n / 100.)
}
/// An amount as SAM writes one: no more places than it needs, four at most.
pub(crate) fn amount(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text.is_empty() || text == "-0" { "0".to_owned() } else { text.to_owned() }
}

pub(super) fn fields(d: &Doc, root: usize) -> Vec<Field> {
    let Some(list) = d.kid(root, "ExtendedAttributes") else { return Vec::new() };
    d.kids(list).iter().filter_map(|&a| {
        let field = d.text(a, "FieldID")?.trim().parse().ok()?;
        custom(field)?;
        Some(Field { field, alias: d.text(a, "Alias").map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|v| !v.is_empty()) })
    }).collect()
}
/// The outline codes and their values. Files from 2010 on name the table by a number that the field's own entry repeats (Ltuid), the
/// older ones by the field.
pub(super) fn codes(d: &Doc, root: usize) -> Vec<CodeTable> {
    let mut table_of: BTreeMap<String, i64> = BTreeMap::new();
    if let Some(list) = d.kid(root, "ExtendedAttributes") {
        for &a in d.kids(list) {
            if let (Some(table), Some(field)) = (d.text(a, "Ltuid"), d.text(a, "FieldID").and_then(|v| v.trim().parse().ok())) {
                table_of.insert(table.to_ascii_uppercase(), field);
            }
        }
    }
    let Some(list) = d.kid(root, "OutlineCodes") else { return Vec::new() };
    d.kids(list).iter().filter_map(|&code| {
        let field = d.text(code, "FieldID").and_then(|v| v.trim().parse().ok())
.or_else(|| d.text(code, "Guid").and_then(|guid| table_of.get(&guid.to_ascii_uppercase()).copied()))?;
        if custom(field).is_none_or(|(kind, _)| kind != Kind::Code) { return None; }
        let rows = d.kid(code, "Values").map(|values| d.kids(values).iter().filter_map(|&v| Some(CodeRow {
            id: d.text(v, "ValueID")?,
            parent: d.text(v, "ParentValueID").filter(|p| !matches!(p.as_str(), "" | "0")),
            name: d.text(v, "Value").filter(|n| !n.is_empty())?,
            description: d.text(v, "Description").unwrap_or_default(),
        })).collect()).unwrap_or_default();
        Some(CodeTable { field, rows })
    }).collect()
}
pub(super) fn planned(d: &Doc, node: usize) -> Vec<Planned> {
    d.kids(node).iter().filter(|&&k| d.named(k) == Some("Baseline")).filter_map(|&b| {
        let date = |name: &str| d.text(b, name).filter(|v| !v.is_empty() && v != "NA").and_then(|v| super::read::file_date(&v, name).ok());
        let time = |name: &str| d.text(b, name).filter(|v| !v.is_empty()).and_then(|v| super::read::iso_minutes(&v, name).ok());
        Some(Planned {
            number: d.text(b, "Number")?.trim().parse().ok().filter(|n| *n <= 10)?,
            start: date("Start"), finish: date("Finish"), duration: time("Duration"), work: time("Work"),
            cost: d.text(b, "Cost").and_then(|v| hundredths(&v)).unwrap_or(0.),
        })
    }).collect()
}
/// A stretch of time.
pub(crate) type Stretch = (NaiveDateTime, NaiveDateTime);
/// Where the remaining work of an assignment lies, as its spread over time says: where there is work, and where there is none between.
pub(super) fn spread(d: &Doc, assignment: usize) -> (Vec<Stretch>, Vec<Stretch>) {
    let (mut work, mut none): (Vec<Stretch>, Vec<Stretch>) = Default::default();
    for &t in d.kids(assignment) {
        if d.named(t) != Some("TimephasedData") || d.text(t, "Type").as_deref() != Some("1") { continue }
        let at = |name: &str| d.text(t, name).and_then(|v| NaiveDateTime::parse_from_str(v.trim(), "%Y-%m-%dT%H:%M:%S").ok());
        let (Some(from), Some(to)) = (at("Start"), at("Finish")) else { continue };
        let some = d.text(t, "Value").is_some_and(|v| v.chars().any(|c| ('1'..='9').contains(&c)));
        let list = if some { &mut work } else { &mut none };
        match list.last_mut().filter(|last| last.1 == from) {
            Some(last) => last.1 = to,
            None => list.push((from, to)),
        }
    }
    let (first, last) = (work.first().map(|s| s.0), work.last().map(|s| s.1));
    none.retain(|(from, to)| first.is_some_and(|f| *from >= f) && last.is_some_and(|l| *to <= l));
    (work, none)
}
/// A task pauses where none of its assignments has work.
pub(super) fn pauses(spreads: &[(Vec<Stretch>, Vec<Stretch>)]) -> Vec<Stretch> {
    let Some((first, others)) = spreads.split_first() else { return Vec::new() };
    first.1.iter().copied().filter(|(from, to)| others.iter().all(|(work, _)| work.iter().all(|(f, t)| t <= from || f >= to))).collect()
}

/// Lets a deadline limit the finish as Microsoft Project does: it moves no early date, only the float.
pub(super) fn deadlines(p: &mut Project) {
    let mut left_out = Vec::new();
    for t in p.tasks.iter_mut().filter(|t| t.sam.is_none() && !t.summary && t.uid != 0 && t.outline_level > 0 && t.actual_finish.is_none()) {
        let Some(deadline) = t.deadline.clone() else { continue };
        let milestone = t.milestone && !t.at_end;
        match t.constraint {
            0 if milestone => (t.constraint, t.constraint_date) = (5, Some(deadline)),
            0 => (t.constraint, t.constraint_date) = (7, Some(deadline)),
            4 | 5 if !t.milestone => t.finish_by = Some(deadline),
            _ => left_out.push(label(t)),
        }
    }
    if !left_out.is_empty() {
        p.notes.push(format!("Deadlines on tasks whose constraint leaves no place for a second one: {}. They are not in SAM: {}.", left_out.len(), super::tidy::some(&left_out)));
    }
}

/// How much of a fixed cost is spent, as Microsoft Project counts it: at the start (1), at the end (2) or with the progress (3).
fn spent(t: &Task) -> f64 {
    if t.actual_finish.is_some() { return t.fixed_cost; }
    if t.actual_start.is_none() { return 0.; }
    match t.accrual { 1 => t.fixed_cost, 2 => 0., _ => t.fixed_cost * f64::from(t.percent.min(100)) / 100. }
}
/// A duration as a person reads one: whole days where they are, else hours, else minutes.
fn spoken(minutes: i64, day: i64) -> String {
    if minutes != 0 && minutes % day == 0 { format!("{}d", minutes / day) } else if minutes % 60 == 0 { format!("{}h", minutes / 60) } else { format!("{minutes}m") }
}

/// What `set` did, for the report.
#[derive(Default)]
pub(super) struct Counts {
    pub notes: usize,
}
/// Everything of the file that is not the schedule, in the SAM project. `wbs_ids`: a summary task's WBS element.
pub(super) fn set(p: &Project, doc: &mut ProjectDocument, wbs_ids: &BTreeMap<String, String>, not_imported: &mut BTreeMap<String, usize>) -> Result<Counts> {
    let mut counts = Counts::default();
    let known: BTreeSet<String> = doc.input.activities.iter().map(|a| a.id.clone()).collect();
    let wbs = |t: &Task| wbs_ids.get(&(t.uid + 1).to_string());
    notes(p, doc, &known, &wbs, &mut counts)?;
    custom_fields(p, doc, &known, &wbs, not_imported)?;
    outline_codes(p, doc, &known, not_imported)?;
    let currency = p.currency.clone().unwrap_or_else(|| "USD".into());
    let money = |value: f64| sam_domain::costs::Money { currency: currency.clone(), amount: amount(value) };
    for t in p.tasks.iter().filter(|t| t.fixed_cost != 0. || !t.costs.is_empty()) {
        let code = t.id.trim();
        if t.fixed_cost < 0. || !known.contains(code) {
            *not_imported.entry("fixed costs on summary tasks".into()).or_default() += 1;
            continue;
        }
        let fixed = (t.fixed_cost != 0.).then(|| ("Fixed Cost".to_owned(), t.fixed_cost, spent(t)));
        for (n, (name, whole, actual)) in fixed.into_iter().chain(t.costs.iter().cloned()).enumerate() {
            let expense = sam_domain::expenses::ActivityExpense {
                kind: sam_domain::expenses::ExpenseKind::Manual, id: format!("Cost-{}-{}", t.uid, n + 1), activity_id: code.to_owned(), name: name.chars().take(60).collect(), vendor: String::new(),
                accrual_type: Some(match t.accrual {
                    1 => sam_domain::expenses::AccrualType::StartOfActivity,
                    2 => sam_domain::expenses::AccrualType::EndOfActivity,
                    _ => sam_domain::expenses::AccrualType::UniformOverActivity,
                }),
                category: None, cost_account: None, planned_units: Some("1".into()), price_per_unit: Some(money(whole)),
                actual_cost: Some(money(actual)), remaining_cost: Some(money(whole - actual)),
            };
            expense.validate().map_err(|e| format!("Task {} ({}): its cost cannot be kept ({e}). It was not imported.", t.uid, t.name.trim()))?;
            doc.activity_expenses.push(serde_json::to_value(expense).map_err(|e| e.to_string())?);
        }
    }
    Ok(counts)
}

/// Notes: an activity's in its notebook, a summary task's in its WBS element's, the project's own in the project's.
fn notes<'a>(p: &Project, doc: &mut ProjectDocument, known: &BTreeSet<String>, wbs: &impl Fn(&Task) -> Option<&'a String>, counts: &mut Counts) -> Result<()> {
    use sam_domain::project_options::{NotebookTopic, wbs_notebook_key};
    let topic = |text: &str| vec![NotebookTopic { topic: super::MSP_NOTES_TOPIC.into(), html: sam_domain::rich_text::from_plain(text) }];
    let mut record = doc.project_record.clone().unwrap_or_default();
    let before = record.options.clone();
    for t in &p.tasks {
        let Some(text) = &t.notes else { continue };
        let code = t.id.trim();
        let project = super::tidy::project_row(t);
        if !project && known.contains(code) && !t.summary {
            let note = sam_domain::activity_notebook::ActivityNote {
                activity_id: code.to_owned(), topic_id: super::MSP_NOTES_TOPIC_ID.into(), topic: super::MSP_NOTES_TOPIC.into(), text: text.clone(), html: None,
            };
            note.validate().map_err(|e| format!("Task {} ({}): its notes cannot be kept ({e}). It was not imported.", t.uid, t.name.trim()))?;
            doc.activity_notes.push(sam_domain::activity_notebook::write_record(&note)?);
        } else if project {
            record.options.notebook = topic(text);
        } else if let Some(id) = wbs(t) {
            record.options.wbs_notebook.insert(wbs_notebook_key(id), topic(text));
        }
        counts.notes += 1;
    }
    if record.options != before {
        record.options.validate()?;
        doc.project_record = Some(record);
    }
    Ok(())
}

/// Names of fields and codes are used once: a second one of the same name takes its own beside it.
pub(super) fn unique(taken: &mut BTreeSet<String>, alias: Option<&str>, own: &str) -> String {
    let wanted: String = alias.unwrap_or(own).chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_owned();
    let wanted = if wanted.is_empty() { own.to_owned() } else { wanted };
    if taken.insert(wanted.to_lowercase()) { return wanted; }
    let second = format!("{wanted} ({own})");
    taken.insert(second.to_lowercase());
    second
}

/// The fields SAM itself writes, by their names.
const OWN: [&str; 4] = ["Activity ID", "SAM Types", "SAM Settings", "SAM Assignment"];
fn alias(p: &Project, field: i64) -> Option<&str> {
    p.fields.iter().find(|f| f.field == field).and_then(|f| f.alias.as_deref())
}

fn custom_fields<'a>(p: &Project, doc: &mut ProjectDocument, known: &BTreeSet<String>, wbs: &impl Fn(&Task) -> Option<&'a String>, not_imported: &mut BTreeMap<String, usize>) -> Result<()> {
    use sam_domain::{activity_udf as udf, subject_udf as other};
    let mut taken = BTreeSet::new();
    let (mut definitions, mut values): (Vec<udf::Definition>, Vec<udf::FieldValue>) = Default::default();
    let mut of_wbs = other::Fields { definitions: Vec::new(), values: Vec::new(), undo: None };
    for (kind, list, _) in KINDS.iter().filter(|(kind, _, _)| *kind != Kind::Code) {
        for (at, field) in list.iter().enumerate() {
            let alias = alias(p, *field);
            if alias.is_some_and(|a| OWN.contains(&a)) { continue; }
            let given: Vec<(&Task, String)> = p.tasks.iter().filter(|t| !super::tidy::project_row(t))
.filter_map(|t| Some((t, plain(*kind, t.fields.iter().find(|(f, _)| f == field).map(|(_, v)| v.as_str())?, p.minutes_per_day)?))).collect();
            if given.is_empty() && alias.is_none() { continue; }
            let own = own_name(*kind, at + 1);
            let name = unique(&mut taken, alias, &own);
            // One type for the whole field: a number with more places than SAM keeps makes it a text, so nothing is rounded.
            let data_type = match kind {
                Kind::Number if given.iter().all(|(_, v)| whole(v).is_some()) => udf::DataType::Integer,
                Kind::Number if given.iter().all(|(_, v)| two_places(v).is_some()) => udf::DataType::Number,
                Kind::Cost if given.iter().all(|(_, v)| two_places(v).is_some()) => udf::DataType::Cost,
                Kind::Date | Kind::Start => udf::DataType::StartDate,
                Kind::Finish => udf::DataType::FinishDate,
                _ => udf::DataType::Text,
            };
            definitions.push(udf::Definition { kind: udf::DefinitionKind::Local, id: own.clone(), name: name.clone(), data_type: data_type.clone() });
            let mut on_wbs = Vec::new();
            for (t, raw) in given {
                let value = match data_type {
                    udf::DataType::Integer => whole(&raw).unwrap_or_default(),
                    udf::DataType::Number | udf::DataType::Cost => two_places(&raw).unwrap_or_default(),
                    _ => raw,
                };
                let code = t.id.trim();
                if t.summary || !known.contains(code) {
                    if let Some(id) = wbs(t) { on_wbs.push((id.clone(), value)); }
                    continue;
                }
                let (activity_id, field_id) = (code.to_owned(), own.clone());
                values.push(match data_type {
                    udf::DataType::Integer => udf::FieldValue::Integer(udf::IntegerValue { kind: udf::IntegerKind::Local, activity_id, field_id, integer: value.try_into()? }),
                    udf::DataType::Number => udf::FieldValue::Number(udf::NumberValue { kind: udf::NumberKind::Local, activity_id, field_id, number: value.try_into()? }),
                    udf::DataType::Cost => udf::FieldValue::Exact(udf::ExactValue { kind: udf::ExactKind::Cost, activity_id, field_id, value }),
                    udf::DataType::StartDate => udf::FieldValue::Exact(udf::ExactValue { kind: udf::ExactKind::StartDate, activity_id, field_id, value }),
                    udf::DataType::FinishDate => udf::FieldValue::Exact(udf::ExactValue { kind: udf::ExactKind::FinishDate, activity_id, field_id, value }),
                    _ => udf::FieldValue::Text(udf::TextValue { kind: udf::ValueKind::Local, activity_id, field_id, text: value.chars().take(255).collect() }),
                });
            }
            if on_wbs.is_empty() { continue; }
            let word = serde_json::to_value(&data_type).map_err(|e| e.to_string())?;
            let Ok(data_type) = serde_json::from_value::<other::DataType>(word) else { continue };
            of_wbs.definitions.push(other::Definition { subject: other::Subject::Wbs, id: own.clone(), name, data_type, default_value: None });
            of_wbs.values.extend(on_wbs.into_iter().map(|(subject_id, value)| other::FieldValue { subject: other::Subject::Wbs, subject_id, field_id: own.clone(), value: value.chars().take(255).collect() }));
        }
    }
    udf::validate_rows(doc, &definitions, &values).map_err(|e| format!("The file's custom fields: {e}. It was not imported."))?;
    doc.activity_udf_definitions = definitions.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(|e| e.to_string())?;
    doc.activity_udf_values = values.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(|e| e.to_string())?;
    if !of_wbs.values.is_empty() {
        // More than SAM keeps on WBS elements: they stay in the file it came from.
        match other::validate_fields(doc, &of_wbs) {
            Ok(()) => doc.subject_udfs = of_wbs.records()?,
            Err(_) => *not_imported.entry("custom fields on summary tasks".into()).or_default() += of_wbs.values.len(),
        }
    }
    Ok(())
}
/// The value as SAM writes one of its kind; None for no value.
fn plain(kind: Kind, raw: &str, day: i64) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "NA" { return None; }
    Some(match kind {
        Kind::Text | Kind::Code => raw.split(['\t', '\r', '\n']).map(str::trim).collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect(),
        Kind::Number => amount_exact(raw)?,
        Kind::Cost => amount(hundredths(raw)?),
        Kind::Date | Kind::Start | Kind::Finish => super::read::file_date(raw, "Date").ok()?,
        Kind::Duration => spoken(super::read::iso_minutes(raw, "Duration").ok()?, day),
        Kind::Flag => if matches!(raw, "1" | "true") { "Yes" } else { "No" }.to_owned(),
    })
}
fn amount_exact(raw: &str) -> Option<String> {
    let n = raw.parse::<f64>().ok().filter(|n| n.is_finite())?;
    let text = format!("{n:.6}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    Some(if text.is_empty() || text == "-0" { "0".into() } else { text.to_owned() })
}
fn whole(text: &str) -> Option<String> {
    text.parse::<i64>().ok().map(|n| n.to_string())
}
fn two_places(text: &str) -> Option<String> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let value = format!("{whole}.{part:0<2}");
    (part.len() <= 2 && value != "-0.00" && sam_domain::activity_udf::Number::try_from(value.clone()).is_ok()).then_some(value)
}

/// The names of a code's values in SAM: a value's own, or its whole path where two under different ones have the same.
pub(super) fn code_names(rows: &[CodeRow]) -> Vec<String> {
    let path = |r: &CodeRow| {
        let (mut names, mut above) = (vec![r.name.clone()], r.parent.clone());
        for _ in 0..20 {
            let Some(parent) = above.as_deref().and_then(|id| rows.iter().find(|r| r.id == id)) else { break };
            names.push(parent.name.clone());
            above.clone_from(&parent.parent);
        }
        names.reverse();
        names.join(".")
    };
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    rows.iter().for_each(|r| *seen.entry(r.name.to_lowercase()).or_default() += 1);
    rows.iter().map(|r| short(if seen[&r.name.to_lowercase()] > 1 { path(r) } else { r.name.clone() })).collect()
}
fn short(text: String) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(255).collect::<String>().trim().to_owned()
}

fn outline_codes(p: &Project, doc: &mut ProjectDocument, known: &BTreeSet<String>, not_imported: &mut BTreeMap<String, usize>) -> Result<()> {
    use sam_domain::activity_codes::{ActivityCode, AssignmentKind, CodeAssignment, CodeKind, CodeValue, validate_rows};
    let mut taken = BTreeSet::new();
    let (mut codes, mut assigned): (Vec<ActivityCode>, Vec<CodeAssignment>) = Default::default();
    for (at, field) in CODES.iter().enumerate() {
        let own = own_name(Kind::Code, at + 1);
        let table = p.codes.iter().find(|c| c.field == *field);
        let given: Vec<(&Task, &String)> = p.tasks.iter().filter_map(|t| Some((t, &t.codes.iter().find(|(f, _)| f == field)?.1))).collect();
        let Some(table) = table.filter(|t| !t.rows.is_empty()) else { continue };
        let row = |id: &str| table.rows.iter().find(|r| r.id == id);
        let value_id = |id: &str| format!("V{id}");
        let values: Vec<CodeValue> = table.rows.iter().zip(code_names(&table.rows)).map(|(r, name)| CodeValue {
            id: value_id(&r.id), name, description: short(r.description.clone()),
            parent_id: r.parent.as_deref().filter(|id| row(id).is_some()).map(value_id), color: None,
        }).collect();
        let longest = values.iter().map(|v| v.name.chars().count()).max().unwrap_or(1).clamp(1, 255);
        let id = own.replace(' ', "");
        let code = ActivityCode { kind: CodeKind::Local, id: id.clone(), name: unique(&mut taken, alias(p, *field), &own), max_length: longest as u16, values, secure: false, scope: None };
        codes.push(code);
        if validate_rows(&codes).is_err() {
            codes.pop();
            *not_imported.entry(format!("{own} (its values cannot be kept as they are)")).or_default() += 1;
            continue;
        }
        for (t, value) in given {
            if row(value).is_none() { continue; }
            if t.summary || !known.contains(t.id.trim()) {
                *not_imported.entry("outline codes on summary tasks".into()).or_default() += 1;
                continue;
            }
            assigned.push(CodeAssignment { kind: AssignmentKind::Local, activity_id: t.id.trim().to_owned(), code_id: id.clone(), value_id: value_id(value) });
        }
    }
    doc.activity_code_directory = codes.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(|e| e.to_string())?;
    doc.activity_code_assignments = assigned.iter().map(serde_json::to_value).collect::<std::result::Result<_, _>>().map_err(|e| e.to_string())?;
    Ok(())
}

/// The project as baseline `number` planned it: the tasks that have one, at their planned dates and durations, with nothing done.
pub(super) fn as_planned(p: &Project, number: u32) -> Option<Project> {
    let of = |list: &[Planned]| list.iter().find(|b| b.number == number).cloned();
    let mut q = p.clone();
    q.tasks.retain(|t| t.summary || super::tidy::project_row(t) || of(&t.planned).is_some_and(|b| b.start.is_some() && b.finish.is_some()));
    if q.tasks.iter().all(|t| t.summary || super::tidy::project_row(t)) { return None; }
    let paid: BTreeMap<i64, f64> = p.assignments.iter().fold(BTreeMap::new(), |mut paid, a| {
        *paid.entry(a.task_uid).or_default() += of(&a.planned).map_or(0., |b| b.cost);
        paid
    });
    let first = q.tasks.iter().filter(|t| !t.summary && !super::tidy::project_row(t)).filter_map(|t| of(&t.planned)?.start).min();
    for t in q.tasks.iter_mut().filter(|t| !t.summary && !super::tidy::project_row(t)) {
        let Some(plan) = of(&t.planned) else { continue };
        t.duration = plan.duration.unwrap_or(t.duration);
        t.milestone = t.duration == 0;
        t.between = !t.milestone;
        // What is not a resource's was the task's own fixed cost.
        let fixed = plan.cost - paid.get(&t.uid).copied().unwrap_or(0.);
        t.fixed_cost = if fixed > 0.004 { fixed } else { 0. };
        (t.file_start, t.file_finish) = (plan.start, plan.finish);
        (t.actual_start, t.actual_finish, t.resume, t.remaining) = (None, None, None, None);
        (t.percent, t.physical, t.constraint, t.constraint_date, t.deadline) = (0, 0, 0, None, None);
        (t.manual, t.inactive, t.at_end) = (false, false, false);
        t.stops.clear();
        t.sam = None;
    }
    q.assignments = p.assignments.iter().filter_map(|a| {
        let plan = of(&a.planned)?;
        Some(super::Assignment { work: plan.work.unwrap_or(0), cost: plan.cost, actual: None, remaining: None, actual_cost: None, sam: None, ..a.clone() })
    }).collect();
    (q.status, q.from_finish) = (None, false);
    if let Some(first) = first { q.start = first; }
    q.notes.clear();
    Some(q)
}
/// The baselines the file holds a date in, by number.
pub(super) fn numbers(p: &Project) -> BTreeSet<u32> {
    p.tasks.iter().filter(|t| !t.summary && !super::tidy::project_row(t)).flat_map(|t| &t.planned).filter(|b| b.start.is_some() && b.finish.is_some()).map(|b| b.number).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_custom_field_is_known_by_its_number() {
        assert_eq!(custom(188743750), Some((Kind::Text, 10)));
        assert_eq!(custom(188743996), Some((Kind::Number, 20)));
        assert_eq!(number_of(Kind::Code, 2), Some(188744098));
        assert_eq!(own_name(Kind::Code, 1), "Outline Code1");
        assert_eq!(custom(1), None);
        let mut all: Vec<i64> = KINDS.iter().flat_map(|(_, list, _)| list.iter().copied()).collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
    }

    #[test]
    fn values_keep_what_they_say() {
        assert_eq!(plain(Kind::Cost, "123450", 480).as_deref(), Some("1234.5"));
        assert_eq!(two_places("1234.5").as_deref(), Some("1234.50"));
        assert_eq!(two_places("1.234"), None);
        assert_eq!(plain(Kind::Duration, "PT16H0M0S", 480).as_deref(), Some("2d"));
        assert_eq!(plain(Kind::Flag, "1", 480).as_deref(), Some("Yes"));
        assert_eq!(plain(Kind::Date, "NA", 480), None);
        assert_eq!(whole("104").as_deref(), Some("104"));
    }

    #[test]
    fn a_pause_is_where_nobody_works() {
        let at = |day: u32| chrono::NaiveDate::from_ymd_opt(2027, 3, day).unwrap().and_hms_opt(8, 0, 0).unwrap();
        let one = (vec![(at(1), at(3)), (at(8), at(9))], vec![(at(3), at(8))]);
        let all_along = (vec![(at(1), at(9))], vec![]);
        assert_eq!(pauses(&[one.clone()]), vec![(at(3), at(8))]);
        assert!(pauses(&[one, all_along]).is_empty());
    }
}
