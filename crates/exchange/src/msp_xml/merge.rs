//! A project that came from a Microsoft Project file goes back as that file with SAM's changes in it.
//!
//! Three files are set beside each other: the one the project came from, the one SAM writes of it unchanged, and the one SAM writes of it
//! now. What the last two say alike nobody changed, so it goes back as the first one had it, also where SAM has no place for it or says it
//! in another way (a lag in percent, a split, a contour, a group, a link to a web page). What they say differently is SAM's word now.
//! Tasks are matched by their activity ID, summary tasks by their WBS code, resources by their ID and assignments by both.
use super::{Result, more::{self, Kind}, read};
use crate::xml::CompatXmlDocument;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Node {
    name: String,
    text: String,
    kids: Vec<Node>,
}
impl Node {
    fn leaf(name: &str, text: impl Into<String>) -> Self {
        Self { name: name.into(), text: text.into(), kids: Vec::new() }
    }
    fn of(d: &CompatXmlDocument, i: usize) -> Self {
        let kids: Vec<Node> = d.kids(i).iter().map(|&k| Self::of(d, k)).collect();
        let text = if kids.is_empty() { d.text_of(i).trim_matches(['\r', '\n', ' ', '\t']).to_owned() } else { String::new() };
        Self { name: d.local_name(i).to_owned(), text, kids }
    }
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        let d = CompatXmlDocument::parse_any_root(bytes.to_vec())?;
        Ok(Self::of(&d, 0))
    }
    pub(super) fn name(&self) -> &str { &self.name }
    pub(super) fn kids(&self) -> &[Node] { &self.kids }
    pub(super) fn get(&self, name: &str) -> &str {
        self.kids.iter().find(|k| k.name == name).map_or("", |k| k.text.as_str())
    }
    pub(super) fn kid(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }
    fn set(&mut self, name: &str, text: impl Into<String>) {
        let text = text.into();
        match self.kids.iter_mut().find(|k| k.name == name) {
            Some(k) => k.text = text,
            None => self.kids.push(Self::leaf(name, text)),
        }
    }
    fn drop(&mut self, names: &[&str]) {
        self.kids.retain(|k| !names.contains(&k.name.as_str()));
    }
    fn write(&self, out: &mut String, depth: usize) {
        let pad = "  ".repeat(depth);
        if self.kids.is_empty() {
            if self.text.is_empty() {
                out.push_str(&format!("{pad}<{}/>\r\n", self.name));
                return;
            }
            out.push_str(&format!("{pad}<{}>", self.name));
            for c in self.text.chars() {
                match c { '&' => out.push_str("&amp;"), '<' => out.push_str("&lt;"), '>' => out.push_str("&gt;"), c => out.push(c) }
            }
            out.push_str(&format!("</{}>\r\n", self.name));
            return;
        }
        out.push_str(&format!("{pad}<{}>\r\n", self.name));
        self.kids.iter().for_each(|k| k.write(out, depth + 1));
        out.push_str(&format!("{pad}</{}>\r\n", self.name));
    }
    /// The elements in the order Microsoft Project writes them; what it does not know stays behind the one before it.
    fn sort(&mut self, order: &[&str]) {
        let mut last = 0;
        let mut keyed: Vec<(usize, Node)> = std::mem::take(&mut self.kids).into_iter().map(|k| {
            last = order.iter().position(|n| *n == k.name).unwrap_or(last);
            (last, k)
        }).collect();
        keyed.sort_by_key(|(at, _)| *at);
        self.kids = keyed.into_iter().map(|(_, k)| k).collect();
    }
}

const PROJECT_ORDER: &str = "SaveVersion BuildNumber UID Name GUID Title Subject Category Company Manager Author CreationDate Revision LastSaved ScheduleFromStart StartDate FinishDate FYStartDate CriticalSlackLimit CurrencyDigits CurrencySymbol CurrencyCode CurrencySymbolPosition CalendarUID BaselineCalendar DefaultStartTime DefaultFinishTime MinutesPerDay MinutesPerWeek DaysPerMonth DefaultTaskType DefaultFixedCostAccrual DefaultStandardRate DefaultOvertimeRate DurationFormat WorkFormat EditableActualCosts HonorConstraints EarnedValueMethod InsertedProjectsLikeSummary MultipleCriticalPaths NewTasksEffortDriven NewTasksEstimated SplitsInProgressTasks SpreadActualCost SpreadPercentComplete TaskUpdatesResource FiscalYearStart WeekStartDay MoveCompletedEndsBack MoveRemainingStartsBack MoveRemainingStartsForward MoveCompletedEndsForward BaselineForEarnedValue AutoAddNewResourcesAndTasks StatusDate CurrentDate MicrosoftProjectServerURL Autolink NewTaskStartDate NewTasksAreManual DefaultTaskEVMethod ProjectExternallyEdited ExtendedCreationDate ActualsInSync RemoveFileProperties AdminProject UpdateManuallyScheduledTasksWhenEditingLinks KeepTaskOnNearestWorkingTimeWhenMadeAutoScheduled Views Filters Groups Tables Maps Reports Drawings DataLinks VBAProjects OutlineCodes WBSMasks ExtendedAttributes Calendars Tasks Resources Assignments";
const TASK_ORDER: &str = "UID GUID ID Name Active Manual Type IsNull CreateDate Contact WBS OutlineNumber OutlineLevel Priority Start Finish Duration ManualStart ManualFinish ManualDuration DurationFormat FreeformDurationFormat Work Stop Resume ResumeValid EffortDriven Recurring OverAllocated Estimated Milestone Summary DisplayAsSummary Critical IsSubproject IsSubprojectReadOnly SubprojectName ExternalTask ExternalTaskProject EarlyStart EarlyFinish LateStart LateFinish StartVariance FinishVariance WorkVariance FreeSlack TotalSlack StartSlack FinishSlack FixedCost FixedCostAccrual PercentComplete PercentWorkComplete Cost OvertimeCost OvertimeWork ActualStart ActualFinish ActualDuration ActualCost ActualOvertimeCost ActualWork ActualOvertimeWork RegularWork RemainingDuration RemainingCost RemainingWork RemainingOvertimeCost RemainingOvertimeWork ACWP CV ConstraintType CalendarUID ConstraintDate Deadline LevelAssignments LevelingCanSplit LevelingDelay LevelingDelayFormat PreLeveledStart PreLeveledFinish Hyperlink HyperlinkAddress HyperlinkSubAddress IgnoreResourceCalendar Notes HideBar Rollup BCWS BCWP PhysicalPercentComplete EarnedValueMethod PredecessorLink ActualWorkProtected ActualOvertimeWorkProtected IsPublished StatusManager CommitmentStart CommitmentFinish CommitmentType ExtendedAttribute OutlineCode Baseline TimephasedData";
const RESOURCE_ORDER: &str = "UID GUID ID Name Type IsNull Initials Phonetics NTAccount MaterialLabel Code Group WorkGroup EmailAddress Hyperlink HyperlinkAddress HyperlinkSubAddress MaxUnits PeakUnits OverAllocated AvailableFrom AvailableTo Start Finish CanLevel AccrueAt Work RegularWork OvertimeWork ActualWork RemainingWork ActualOvertimeWork RemainingOvertimeWork PercentWorkComplete StandardRate StandardRateFormat Cost OvertimeRate OvertimeRateFormat OvertimeCost CostPerUse ActualCost ActualOvertimeCost RemainingCost RemainingOvertimeCost WorkVariance CostVariance SV CV ACWP CalendarUID Notes BCWS BCWP IsGeneric IsInactive IsEnterprise BookingType CreationDate IsCostResource IsBudget ExtendedAttribute OutlineCode Baseline AvailabilityPeriods Rates TimephasedData";
const ASSIGNMENT_ORDER: &str = "UID GUID TaskUID ResourceUID PercentWorkComplete ActualCost ActualFinish ActualOvertimeCost ActualOvertimeWork ActualStart ActualWork ACWP Confirmed Cost CostRateTable RateScale CostVariance CV Delay Finish FinishVariance Hyperlink HyperlinkAddress HyperlinkSubAddress WorkVariance HasFixedRateUnits FixedMaterial LevelingDelay LevelingDelayFormat LinkedFields Milestone Notes Overallocated OvertimeCost OvertimeWork PeakUnits RegularWork RemainingCost RemainingOvertimeCost RemainingOvertimeWork RemainingWork ResponsePending Start Stop Resume StartVariance Units UpdateNeeded VAC Work WorkContour BCWS BCWP BookingType ActualWorkProtected ActualOvertimeWorkProtected CreationDate BudgetCost BudgetWork ExtendedAttribute Baseline TimephasedData";
/// What Microsoft Project works out by itself; it does not stay when the schedule, the work or the cost of its owner changed.
const DERIVED: [&str; 36] = [
    "StartVariance", "FinishVariance", "WorkVariance", "CostVariance", "StartSlack", "FinishSlack", "Critical", "OverAllocated", "Overallocated", "ACWP", "BCWS", "BCWP", "CV", "SV", "VAC",
    "PercentWorkComplete", "OvertimeCost", "OvertimeWork", "ActualOvertimeCost", "ActualOvertimeWork", "RegularWork", "RemainingWork", "RemainingOvertimeCost", "RemainingOvertimeWork", "PeakUnits",
    "TimephasedData", "PreLeveledStart", "PreLeveledFinish", "LevelingDelay", "Stop", "Resume", "ResumeValid", "ManualStart", "ManualFinish", "ManualDuration", "Estimated",
];
/// The parts of a task that place it or say what is done; a change in one of them makes the derived ones stale.
const PLACES: [&str; 26] = [
    "Start", "Finish", "Duration", "Work", "ActualStart", "ActualFinish", "ActualDuration", "ActualWork", "RemainingDuration", "RemainingWork", "PercentComplete", "ConstraintType", "ConstraintDate",
    "CalendarUID", "IgnoreResourceCalendar", "Type", "Milestone", "Cost", "ActualCost", "RemainingCost", "FixedCost", "Units", "Stop", "Resume", "Delay", "Deadline",
];
/// The text fields SAM writes for itself.
const OWN: [&str; 4] = ["Activity ID", "SAM Types", "SAM Settings", "SAM Assignment"];
/// Written into a file SAM made of an.mpp: what it does not say is not known, rather than not there.
pub(super) const FROM_MPP: &str = "SAM.mpp";
/// The elements such a file does say when the.mpp has them (mpp.rs).
const SAID: [&str; 34] = [
    "StatusDate", "CurrencyCode", "CurrencySymbol", "Deadline", "ConstraintDate", "ActualStart", "ActualFinish", "Stop", "Resume", "Notes", "Contact", "Hyperlink", "HyperlinkAddress", "CalendarUID", "MaterialLabel",
    "MaxUnits", "Group", "Code", "Initials", "EmailAddress", "Delay", "WorkContour", "Priority", "Title", "Manager", "Company", "Baseline", "PredecessorLink", "FixedCost", "Rates", "StandardRate", "OvertimeRate", "CostPerUse", "Units",
];

/// Who a row is, whatever its number: `A:` an activity, `W:` a WBS element, `P` the project's own row, `?` one SAM does not hold.
type Key = String;

/// One of the three files, with every reference by key instead of number and every custom field and code by its name.
#[derive(Default)]
struct Side {
    project: Node,
    calendars: Vec<(Key, Node)>,
    tasks: Vec<Row>,
    resources: Vec<(Key, Node)>,
    assignments: Vec<((Key, Key), Node)>,
    /// The custom fields and outline codes, by the name SAM knows them under.
    fields: Vec<(String, i64, Node)>,
    codes: Vec<Codes>,
}
#[derive(Clone)]
struct Row {
    key: Key,
    parent: Key,
    node: Node,
}
struct Codes {
    label: String,
    field: i64,
    /// A value's name in SAM, its number and its GUID.
    values: Vec<(String, String, String)>,
    table: Option<Node>,
}

fn all<'a>(root: &'a Node, list: &str) -> impl Iterator<Item = &'a Node> {
    root.kid(list).into_iter().flat_map(|l| l.kids.iter())
}

/// Reads a file into its keyed form. `original`: a file of Microsoft Project's; else one SAM wrote.
fn side(bytes: &[u8], original: bool) -> Result<Side> {
    let d = CompatXmlDocument::parse_any_root(bytes.to_vec())?;
    let root = Node::of(&d, 0);
    drop(d);
    let mut s = Side::default();
    // Names of fields and codes, as SAM gives them when it reads the file.
    let mut taken = BTreeSet::new();
    let mut named: Vec<(usize, i64, String, Node)> = Vec::new();
    for a in all(&root, "ExtendedAttributes") {
        let Ok(field) = a.get("FieldID").parse::<i64>() else { continue };
        let alias = Some(a.get("Alias").split_whitespace().collect::<Vec<_>>().join(" ")).filter(|v| !v.is_empty());
        let Some((kind, at)) = more::custom(field) else { continue };
        if kind == Kind::Code { continue; }
        let place = more::KINDS.iter().position(|(k, _, _)| *k == kind).unwrap_or(0) * 100 + at;
        named.push((place, field, alias.unwrap_or_else(|| more::own_name(kind, at)), a.clone()));
    }
    named.sort_by_key(|(place, _, _, _)| *place);
    for (_, field, name, node) in named {
        if OWN.contains(&name.as_str()) { s.fields.push((name, field, node)); continue; }
        let own = more::custom(field).map(|(kind, at)| more::own_name(kind, at)).unwrap_or_default();
        s.fields.push((more::unique(&mut taken, Some(&name), &own), field, node));
    }
    codes(&root, &mut s);
    let label: HashMap<String, String> = s.fields.iter().map(|(label, field, _)| (field.to_string(), label.clone())).collect();
    // Calendars: a base calendar by its name, a resource's by the resource.
    let read = if original { Some(root_project(bytes)?) } else { None };
    let ids: BTreeMap<i64, String> = read.as_ref().map(super::resource_ids).transpose()?.unwrap_or_default();
    let resource_key = |r: &Node| -> Key {
        if original { r.get("UID").parse().ok().and_then(|uid| ids.get(&uid)).map_or_else(|| format!("?{}", r.get("UID")), Clone::clone) } else { r.get("Initials").to_owned() }
    };
    let mut calendar_of: HashMap<String, Key> = HashMap::new();
    let mut of_resource: HashMap<String, Key> = HashMap::new();
    for r in all(&root, "Resources") {
        if !matches!(r.get("CalendarUID"), "" | "-1") { of_resource.insert(r.get("CalendarUID").to_owned(), format!("R:{}", resource_key(r))); }
    }
    for c in all(&root, "Calendars") {
        let uid = c.get("UID").to_owned();
        let name = c.get("Name").split_whitespace().collect::<Vec<_>>().join(" ");
        let key = if c.get("IsBaseCalendar") == "0" { of_resource.get(&uid).cloned().unwrap_or_else(|| format!("?{uid}")) } else { format!("C:{name}") };
        calendar_of.insert(uid, key.clone());
        s.calendars.push((key, c.clone()));
    }
    for (_, c) in &mut s.calendars {
        let base = calendar_of.get(c.get("BaseCalendarUID")).cloned().unwrap_or_default();
        if !base.is_empty() { c.set("BaseCalendarUID", base); }
    }
    // Tasks.
    let keys = read.as_ref().map_or_else(|| written_keys(&root, &s), task_keys);
    let key_of = |uid: &str| keys.get(uid).cloned().unwrap_or_else(|| format!("?{uid}"));
    let mut above: Vec<(u32, Key)> = Vec::new();
    let resource_by_uid: HashMap<String, Key> = all(&root, "Resources").map(|r| (r.get("UID").to_owned(), resource_key(r))).collect();
    for t in all(&root, "Tasks") {
        let key = key_of(t.get("UID"));
        let null = t.get("IsNull") == "1";
        let level: u32 = if null { above.last().map_or(1, |(l, _)| *l) } else { t.get("OutlineLevel").parse().unwrap_or(1) };
        while above.last().is_some_and(|(l, _)| *l >= level) { above.pop(); }
        let parent = if key == "P" { String::new() } else { above.last().map_or_else(|| "P".to_owned(), |(_, k)| k.clone()) };
        above.push((level, key.clone()));
        let node = Node { name: "Task".into(), text: String::new(), kids: t.kids.iter().map(|k| keyed(k, &s, &label, &calendar_of, &key_of, &resource_by_uid)).collect() };
        s.tasks.push(Row { key, parent, node });
    }
    for r in all(&root, "Resources") {
        s.resources.push((resource_key(r), Node { kids: r.kids.iter().map(|k| match k.name.as_str() {
            "Baseline" => Node { name: format!("Baseline:{}", k.get("Number")), ..k.clone() },
            "ExtendedAttribute" | "OutlineCode" => Node { name: format!("{}:{}", k.name, k.get("FieldID")), ..k.clone() },
            _ => k.clone(),
        }).collect(), ..r.clone() }));
    }
    for a in all(&root, "Assignments") {
        let resource = if a.get("ResourceUID") == "-65535" { "nobody".to_owned() } else { resource_by_uid.get(a.get("ResourceUID")).cloned().unwrap_or_else(|| format!("?{}", a.get("ResourceUID"))) };
        let node = Node { kids: a.kids.iter().map(|k| if k.name == "Baseline" { Node { name: format!("Baseline:{}", k.get("Number")), ..k.clone() } } else { k.clone() }).collect(), ..a.clone() };
        s.assignments.push(((key_of(a.get("TaskUID")), resource), node));
    }
    s.project = Node { kids: root.kids.into_iter().filter(|k| !matches!(k.name.as_str(), "ExtendedAttributes" | "OutlineCodes" | "Calendars" | "Tasks" | "Resources" | "Assignments")).collect(), name: root.name, text: String::new() };
    let default = s.project.get("CalendarUID").to_owned();
    if let Some(key) = calendar_of.get(&default) { s.project.set("CalendarUID", key.clone()); }
    Ok(s)
}
fn root_project(bytes: &[u8]) -> Result<super::Project> {
    let mut p = read::project(bytes)?;
    super::tidy::tidy(&mut p);
    Ok(p)
}

/// The same name once more: `W:1.2#2`.
fn again(seen: &mut HashMap<Key, usize>, key: Key) -> Key {
    let count = seen.entry(key.clone()).or_default();
    *count += 1;
    if *count == 1 { key } else { format!("{key}#{count}") }
}
/// The keys of the rows of the original, by what SAM made of them when it read the file.
fn task_keys(p: &super::Project) -> HashMap<String, Key> {
    let mut seen = HashMap::new();
    let mut above: Vec<(u32, String, String)> = Vec::new();
    p.tasks.iter().map(|t| {
        if super::tidy::project_row(t) { return (t.uid.to_string(), "P".to_owned()); }
        while above.last().is_some_and(|(level, _, _)| *level >= t.outline_level) { above.pop(); }
        let key = if t.summary {
            let own = super::wbs_code(t, above.last().map(|(_, whole, _)| whole.as_str()));
            let path = above.last().map_or_else(|| own.clone(), |(_, _, path)| format!("{path}.{own}"));
            above.push((t.outline_level, if t.wbs.is_empty() { t.uid.to_string() } else { t.wbs.trim().to_owned() }, path.clone()));
            again(&mut seen, format!("W:{path}"))
        } else { format!("A:{}", t.id.trim()) };
        (t.uid.to_string(), key)
    }).collect()
}
/// The keys of the rows in a file SAM wrote.
fn written_keys(root: &Node, s: &Side) -> HashMap<String, Key> {
    let own = s.fields.iter().find(|(label, _, _)| label == "Activity ID").map(|(_, field, _)| field.to_string()).unwrap_or_default();
    let mut keys = HashMap::new();
    let mut seen: HashMap<Key, usize> = HashMap::new();
    for t in all(root, "Tasks") {
        let id = t.kids.iter().find(|k| k.name == "ExtendedAttribute" && k.get("FieldID") == own).map_or("", |k| k.get("Value"));
        let key = if t.get("UID") == "0" { "P".to_owned() } else if t.get("Summary") == "1" { again(&mut seen, format!("W:{}", t.get("WBS"))) } else { format!("A:{id}") };
        keys.insert(t.get("UID").to_owned(), key);
    }
    keys
}

/// The outline codes with the names SAM gives them and their values.
fn codes(root: &Node, s: &mut Side) {
    let mut taken = BTreeSet::new();
    let mut found: Vec<(usize, i64, String, Option<Node>)> = Vec::new();
    for a in all(root, "ExtendedAttributes") {
        let Ok(field) = a.get("FieldID").parse::<i64>() else { continue };
        let Some((Kind::Code, at)) = more::custom(field) else { continue };
        let table = all(root, "OutlineCodes").find(|c| c.get("FieldID") == a.get("FieldID") || !a.get("Ltuid").is_empty() && c.get("Guid").eq_ignore_ascii_case(a.get("Ltuid"))).cloned();
        found.push((at, field, a.get("Alias").split_whitespace().collect::<Vec<_>>().join(" "), table));
    }
    found.sort_by_key(|(at, _, _, _)| *at);
    for (at, field, alias, table) in found {
        let rows: Vec<more::CodeRow> = table.iter().flat_map(|t| all(t, "Values")).map(|v| more::CodeRow {
            id: v.get("ValueID").into(), parent: Some(v.get("ParentValueID").to_owned()).filter(|p| !matches!(p.as_str(), "" | "0")), name: v.get("Value").into(), description: String::new(),
        }).filter(|r| !r.name.is_empty()).collect();
        if rows.is_empty() { continue; }
        let names = more::code_names(&rows);
        let guid = |id: &str| table.iter().flat_map(|t| all(t, "Values")).find(|v| v.get("ValueID") == id).map(|v| v.get("FieldGUID").to_owned()).unwrap_or_default();
        let label = more::unique(&mut taken, Some(&alias).filter(|a| !a.is_empty()).map(String::as_str), &more::own_name(Kind::Code, at));
        s.codes.push(Codes { label, field, values: rows.iter().zip(names).map(|(r, name)| (name, r.id.clone(), guid(&r.id))).collect(), table });
    }
}

/// A task's element under a name of its own: `Field:Area`, `Code:Zone`, `Link:A:12`, `Baseline:0`.
fn keyed(k: &Node, s: &Side, label: &HashMap<String, String>, calendars: &HashMap<String, Key>, task: &impl Fn(&str) -> Key, resource: &HashMap<String, Key>) -> Node {
    match k.name.as_str() {
        "ExtendedAttribute" => {
            let Some(name) = label.get(k.get("FieldID")) else { return Node { name: format!("Raw:{}", k.get("FieldID")), ..k.clone() } };
            let mut k = Node { name: format!("Field:{name}"), ..k.clone() };
            if name == "SAM Assignment" {
                let rows: BTreeMap<String, serde_json::Value> = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(k.get("Value")).unwrap_or_default()
.into_iter().map(|(uid, row)| (resource.get(&uid).cloned().unwrap_or(uid), row)).collect();
                k.set("Value", serde_json::to_string(&rows).unwrap_or_default());
            } else if name == "SAM Types" {
                let value = with_links(&with_calendar(k.get("Value"), |uid| calendars.get(uid).cloned()), |uid| Some(task(uid)));
                k.set("Value", value);
            }
            k
        }
        "OutlineCode" => {
            let Some(code) = s.codes.iter().find(|c| c.field.to_string() == k.get("FieldID")) else { return Node { name: format!("RawCode:{}", k.get("FieldID")), ..k.clone() } };
            let mut out = Node { name: format!("Code:{}", code.label), ..k.clone() };
            if let Some((name, _, _)) = code.values.iter().find(|(_, id, _)| id == k.get("ValueID")) { out.text.clone_from(name); }
            out
        }
        "PredecessorLink" => Node { name: format!("Link:{}", task(k.get("PredecessorUID"))), ..k.clone() },
        "Baseline" => Node { name: format!("Baseline:{}", k.get("Number")), ..k.clone() },
        "CalendarUID" => Node::leaf("CalendarUID", calendars.get(&k.text).cloned().unwrap_or_else(|| k.text.clone())),
        _ => k.clone(),
    }
}

/// The same thing said in two files SAM wrote: numbers inside do not count.
fn same(a: Option<&Node>, b: Option<&Node>) -> bool {
    fn equal(a: &Node, b: &Node) -> bool {
        const NUMBERS: [&str; 5] = ["PredecessorUID", "FieldID", "ValueID", "UID", "ID"];
        let count = |n: &Node| n.kids.iter().filter(|k| !NUMBERS.contains(&k.name.as_str())).count();
        a.text == b.text && count(a) == count(b) && a.kids.iter().filter(|k| !NUMBERS.contains(&k.name.as_str())).zip(b.kids.iter().filter(|k| !NUMBERS.contains(&k.name.as_str()))).all(|(a, b)| a.name == b.name && equal(a, b))
    }
    match (a, b) { (None, None) => true, (Some(a), Some(b)) => equal(a, b), _ => false }
}
/// The names of what differs between SAM's two files of one thing.
fn changed(before: &Node, now: &Node, skip: &[&str]) -> BTreeSet<String> {
    before.kids.iter().chain(&now.kids).map(|k| k.name.as_str()).filter(|n| !skip.contains(n)).collect::<BTreeSet<_>>().into_iter()
.filter(|n| !same(before.kid(n), now.kid(n))).map(str::to_owned).collect()
}

/// `original` with SAM's changes: `before` is SAM's file of the unchanged import, `now` its file of the project as it is.
pub(super) fn merge(original: &[u8], before: &[u8], now: &[u8]) -> Result<Vec<u8>> {
    let (o, b, n) = (side(original, true)?, side(before, false)?, side(now, false)?);
    // An.mpp read by SAM, or the XML of another program: what it leaves out is not known. Microsoft Project itself always writes this one.
    let sparse = o.project.get("BuildNumber") == FROM_MPP || o.project.kid("ProjectExternallyEdited").is_none();
    Merge { sparse, ..Merge::new(&o, &b, &n) }.run()
}

struct Merge<'a> {
    o: &'a Side,
    b: &'a Side,
    n: &'a Side,
    sparse: bool,
    /// Final numbers.
    task_uid: HashMap<Key, String>,
    resource_uid: HashMap<Key, String>,
    calendar_uid: HashMap<Key, String>,
    /// SAM's name of a field or code: its number in the file.
    field: HashMap<String, i64>,
    code: HashMap<String, i64>,
    new_fields: Vec<Node>,
    tables: Vec<Node>,
    /// A code's value by its name: number and GUID.
    value: HashMap<(String, String), (String, String)>,
}
fn numbered<'k>(old: impl Iterator<Item = (&'k Key, &'k str)>, now: impl Iterator<Item = &'k Key>) -> HashMap<Key, String> {
    let mut out: HashMap<Key, String> = HashMap::new();
    let mut most = 0i64;
    for (key, uid) in old {
        most = most.max(uid.parse().unwrap_or(0));
        out.entry(key.clone()).or_insert_with(|| uid.to_owned());
    }
    for key in now {
        if !out.contains_key(key) {
            most += 1;
            out.insert(key.clone(), most.to_string());
        }
    }
    out
}
fn split(order: &str) -> Vec<&str> { order.split(' ').collect() }

impl<'a> Merge<'a> {
    fn new(o: &'a Side, b: &'a Side, n: &'a Side) -> Self {
        let task_uid = numbered(o.tasks.iter().map(|r| (&r.key, r.node.get("UID"))), n.tasks.iter().map(|r| &r.key));
        let resource_uid = numbered(o.resources.iter().map(|(k, r)| (k, r.get("UID"))), n.resources.iter().map(|(k, _)| k));
        let calendar_uid = numbered(o.calendars.iter().map(|(k, c)| (k, c.get("UID"))), n.calendars.iter().map(|(k, _)| k));
        let mut m = Self { o, b, n, sparse: false, task_uid, resource_uid, calendar_uid, field: HashMap::new(), code: HashMap::new(), new_fields: Vec::new(), tables: Vec::new(), value: HashMap::new() };
        m.fields();
        m.codes();
        m
    }
    /// Every field SAM's file has, on the number the original gives it; a field made in SAM takes one that is free.
    fn fields(&mut self) {
        let mut used: HashSet<i64> = self.o.fields.iter().map(|(_, field, _)| *field).collect();
        // One that has values but no name of its own is not free either.
        used.extend(self.o.tasks.iter().flat_map(|r| &r.node.kids).filter(|k| k.name.starts_with("Raw:")).filter_map(|k| k.get("FieldID").parse::<i64>().ok()));
        self.field = self.o.fields.iter().map(|(label, field, _)| (label.clone(), *field)).collect();
        for (label, field, node) in &self.n.fields {
            if self.field.contains_key(label) { continue; }
            let Some((kind, _)) = more::custom(*field) else { continue };
            let list = more::KINDS.iter().find(|(k, _, _)| *k == kind).map_or(&[][..], |(_, list, _)| list);
            // SAM's own go to the last ones, where nobody looks for a field to use.
            let free = if OWN.contains(&label.as_str()) { list.iter().rev().find(|f| !used.contains(f)) } else { list.iter().find(|f| !used.contains(f)) };
            let Some(free) = free.copied() else { continue };
            used.insert(free);
            self.field.insert(label.clone(), free);
            let mut node = node.clone();
            node.set("FieldID", free.to_string());
            if let Some((kind, at)) = more::custom(free) { node.set("FieldName", more::own_name(kind, at)); }
            if !OWN.contains(&label.as_str()) { self.new_fields.push(node); }
        }
    }
    fn codes(&mut self) {
        let mut used: HashSet<i64> = self.o.codes.iter().map(|c| c.field).collect();
        for c in &self.o.codes {
            self.code.insert(c.label.clone(), c.field);
            for (name, id, guid) in &c.values { self.value.insert((c.label.clone(), name.clone()), (id.clone(), guid.clone())); }
        }
        for c in &self.n.codes {
            let known = self.o.codes.iter().find(|o| o.label == c.label);
            let mut table = known.and_then(|o| o.table.clone());
            if known.is_none() {
                let Some(free) = more::KINDS.iter().find(|(k, _, _)| *k == Kind::Code).and_then(|(_, list, _)| list.iter().find(|f| !used.contains(f))).copied() else { continue };
                used.insert(free);
                self.code.insert(c.label.clone(), free);
                let own = more::custom(free).map(|(kind, at)| more::own_name(kind, at)).unwrap_or_default();
                self.new_fields.push(Node { name: "ExtendedAttribute".into(), text: String::new(), kids: vec![Node::leaf("FieldID", free.to_string()), Node::leaf("FieldName", own.clone()), Node::leaf("Alias", c.label.clone())] });
                table = c.table.clone();
                if let Some(t) = &mut table { t.set("FieldID", free.to_string()); t.set("FieldName", own); }
                for (name, id, guid) in &c.values { self.value.insert((c.label.clone(), name.clone()), (id.clone(), guid.clone())); }
            } else if let Some(values) = table.as_mut().and_then(|t| t.kids.iter_mut().find(|k| k.name == "Values")) {
                let mut most = values.kids.iter().filter_map(|v| v.get("ValueID").parse::<i64>().ok()).max().unwrap_or(0);
                for (name, id, _) in &c.values {
                    if self.value.contains_key(&(c.label.clone(), name.clone())) { continue; }
                    most += 1;
                    let mut v = c.table.iter().flat_map(|t| all(t, "Values")).find(|v| v.get("ValueID") == id).cloned().unwrap_or_default();
                    // Its parent by the same name in the original.
                    let above = c.values.iter().find(|(_, id, _)| id == v.get("ParentValueID")).and_then(|(p, _, _)| self.value.get(&(c.label.clone(), p.clone()))).map_or("0".to_owned(), |(id, _)| id.clone());
                    v.set("ValueID", most.to_string());
                    v.set("ParentValueID", above);
                    values.kids.push(v);
                    self.value.insert((c.label.clone(), name.clone()), (most.to_string(), String::new()));
                }
            }
            if let Some(t) = table { self.tables.push(t); }
        }
        // Codes SAM does not read (without values, or a resource's) stay.
        let kept: HashSet<String> = self.o.codes.iter().filter(|o| self.n.codes.iter().any(|c| c.label == o.label)).map(|o| o.field.to_string()).collect();
        for c in &self.o.codes { if !kept.contains(&c.field.to_string()) { self.tables.extend(c.table.clone()); } }
    }

    /// The elements of one thing: the original's where nobody changed them, SAM's where somebody did.
    fn elements(&self, o: &Node, b: &Node, n: &Node, changes: &BTreeSet<String>, stale: bool, skip: &[&str]) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        for k in &o.kids {
            if changes.contains(&k.name) || stale && DERIVED.contains(&k.name.as_str()) { continue; }
            out.push(k.clone());
        }
        for k in n.kids.iter().filter(|k| !skip.contains(&k.name.as_str())) {
            // A file made of an.mpp does not say everything: what it leaves open is SAM's word.
            let open = self.sparse && o.kid(&k.name).is_none() && !SAID.contains(&k.name.split(':').next().unwrap_or_default()) && !k.name.contains(':');
            if changes.contains(&k.name) || open || stale && o.kid(&k.name).is_some() && DERIVED.contains(&k.name.as_str()) && b.kid(&k.name).is_some() { out.push(k.clone()); }
        }
        out
    }
    /// The element as the file writes it, with final numbers. None when a reference has nowhere to go.
    fn plain(&self, k: Node) -> Option<Node> {
        if let Some(label) = k.name.strip_prefix("Field:") {
            let field = *self.field.get(label)?;
            let mut value = k.get("Value").to_owned();
            if label == "SAM Assignment" {
                let rows: BTreeMap<String, serde_json::Value> = serde_json::from_str::<BTreeMap<String, serde_json::Value>>(&value).ok()?.into_iter().filter_map(|(r, row)| Some((self.resource_uid.get(&r)?.clone(), row))).collect();
                value = serde_json::to_string(&rows).ok()?;
            } else if label == "SAM Types" {
                value = with_links(&with_calendar(&value, |key| self.calendar_uid.get(key).cloned()), |key| self.task_uid.get(key).cloned().or_else(|| key.strip_prefix('?').map(str::to_owned)));
            }
            // SAM says a flag as Yes or No and a length of time as 2d.
            match more::custom(field)?.0 {
                Kind::Flag => value = match value.as_str() { "Yes" => "1".into(), "No" => "0".into(), _ => value },
                Kind::Duration if !value.starts_with('P') => value = spoken_time(&value, self.o.project.get("MinutesPerDay").parse().unwrap_or(480))?,
                _ => {}
            }
            let mut out = Node { name: "ExtendedAttribute".into(), ..k };
            out.set("FieldID", field.to_string());
            out.set("Value", value);
            return Some(out);
        }
        if let Some(label) = k.name.strip_prefix("Code:") {
            let field = *self.code.get(label)?;
            let (id, guid) = self.value.get(&(label.to_owned(), k.text.clone()))?;
            let mut kids = vec![Node::leaf("FieldID", field.to_string()), Node::leaf("ValueID", id.clone())];
            if !guid.is_empty() { kids.push(Node::leaf("ValueGUID", guid.clone())); }
            return Some(Node { name: "OutlineCode".into(), text: String::new(), kids });
        }
        if let Some(key) = k.name.strip_prefix("Link:") {
            let uid = match self.task_uid.get(key) { Some(uid) => uid.clone(), None => key.strip_prefix('?')?.to_owned() };
            let mut out = Node { name: "PredecessorLink".into(), ..k.clone() };
            out.set("PredecessorUID", uid);
            return Some(out);
        }
        for (prefix, name) in [("Raw:", "ExtendedAttribute"), ("RawCode:", "OutlineCode"), ("Baseline:", "Baseline"), ("ExtendedAttribute:", "ExtendedAttribute"), ("OutlineCode:", "OutlineCode")] {
            if k.name.starts_with(prefix) { return Some(Node { name: name.into(), ..k }); }
        }
        if k.name == "CalendarUID" || k.name == "BaseCalendarUID" {
            let uid = self.calendar_uid.get(&k.text).cloned().unwrap_or_else(|| k.text.clone());
            return Some(Node::leaf(&k.name, uid));
        }
        Some(k)
    }

    fn run(self) -> Result<Vec<u8>> {
        let rows = self.rows();
        let (o_task, b_task): (HashMap<&Key, &Row>, HashMap<&Key, &Row>) = (self.o.tasks.iter().map(|r| (&r.key, r)).collect(), self.b.tasks.iter().map(|r| (&r.key, r)).collect());
        let n_task: HashMap<&Key, &Row> = self.n.tasks.iter().map(|r| (&r.key, r)).collect();
        // Final places: number, outline number and level.
        let mut counts: Vec<usize> = Vec::new();
        let mut moved = false;
        let mut stale: HashSet<Key> = HashSet::new();
        let mut used_calendars: HashSet<Key> = HashSet::new();
        let mut tasks: Vec<(Key, Node)> = Vec::new();
        for (id, (key, level)) in rows.iter().enumerate() {
            let outline = if *level == 0 { "0".to_owned() } else {
                counts.truncate(*level);
                if counts.len() < *level { counts.resize(*level, 0); }
                counts[*level - 1] += 1;
                counts.iter().map(usize::to_string).collect::<Vec<_>>().join(".")
            };
            let (o, b, n) = (o_task.get(key), b_task.get(key), n_task.get(key));
            const NUMBERS: [&str; 6] = ["UID", "ID", "OutlineLevel", "OutlineNumber", "WBS", "GUID"];
            let mut node = Node { name: "Task".into(), ..Node::default() };
            match (o, b, n) {
                (Some(o), Some(b), Some(n)) => {
                    let mut changes = changed(&b.node, &n.node, &NUMBERS);
                    let moved_in_time = changes.iter().any(|c| PLACES.contains(&c.as_str()) || c.starts_with("Link:") || c.starts_with("Field:SAM "));
                    if moved_in_time {
                        stale.insert(key.clone());
                        // SAM holds a task in its place by a constraint or a calendar of its own where the file said it otherwise (leveled by
                        // that program, split): once it moves, SAM's way is the one that holds.
                        let pinned = matches!(b.node.get("ConstraintType"), "4" | "6") && matches!(o.node.get("ConstraintType"), "" | "0") && o.node.get("Manual") != "1";
                        if pinned { changes.extend(["ConstraintType".to_owned(), "ConstraintDate".to_owned()]); }
                        let calendar = b.node.get("CalendarUID");
                        if calendar.starts_with("C:") && !self.o.calendars.iter().any(|(k, _)| k == calendar) { changes.extend(["CalendarUID".to_owned(), "IgnoreResourceCalendar".to_owned()]); }
                    }
                    node.kids = self.elements(&o.node, &b.node, &n.node, &changes, moved_in_time, &NUMBERS);
                    if moved_in_time && o.node.get("Manual") == "1" {
                        for (own, from) in [("ManualStart", "Start"), ("ManualFinish", "Finish"), ("ManualDuration", "Duration")] {
                            if o.node.kid(own).is_some() { let v = node.get(from).to_owned(); node.set(own, v); }
                        }
                    }
                    for name in ["UID", "GUID"] { if let Some(k) = o.node.kid(name) { node.set(name, k.text.clone()); } }
                    let numbered = o.node.get("WBS") == o.node.get("OutlineNumber") || o.node.get("WBS").is_empty();
                    let wbs = if numbered { outline.clone() } else if b.node.get("WBS") == n.node.get("WBS") { o.node.get("WBS").to_owned() } else { n.node.get("WBS").to_owned() };
                    if *level > 0 { node.set("WBS", wbs); }
                }
                (Some(o), _, _) => {
                    // A row SAM does not hold: a blank one, one that is switched off, one of another project.
                    node.kids.clone_from(&o.node.kids);
                    if o.node.get("WBS") == o.node.get("OutlineNumber") && !o.node.get("WBS").is_empty() { node.set("WBS", outline.clone()); }
                }
                (None, _, Some(n)) => {
                    stale.insert(key.clone());
                    node.kids = n.node.kids.iter().filter(|k| !NUMBERS.contains(&k.name.as_str())).cloned().collect();
                    node.set("WBS", outline.clone());
                }
                _ => continue,
            }
            let uid = self.task_uid.get(key).cloned().unwrap_or_default();
            node.set("UID", uid);
            node.set("ID", id.to_string());
            if node.get("IsNull") != "1" {
                node.set("OutlineNumber", outline);
                node.set("OutlineLevel", level.to_string());
            }
            moved |= key.strip_prefix("A:").is_some_and(|own| own != id.to_string());
            if node.get("CalendarUID").starts_with("C:") { used_calendars.insert(node.get("CalendarUID").to_owned()); }
            tasks.push((key.clone(), node));
        }
        // An activity's ID is the number of its row there; where they differ, each says its own in a text field.
        let has_ids = self.o.fields.iter().any(|(label, _, _)| label == "Activity ID");
        let mut own_used: BTreeSet<&str> = BTreeSet::new();
        for (key, node) in &mut tasks {
            let (known, was) = (o_task.contains_key(key), b_task.get(key));
            let now = n_task.get(key);
            node.kids.retain(|k| !k.name.strip_prefix("Field:").is_some_and(|l| OWN.contains(&l)));
            for own in OWN {
                let name = format!("Field:{own}");
                let (o, n) = (o_task.get(key).and_then(|r| r.node.kid(&name)), now.and_then(|r| r.node.kid(&name)));
                let unchanged = known && same(was.and_then(|r| r.node.kid(&name)), n);
                let wanted = match own {
                    "Activity ID" if key == "P" => o.or(n.filter(|_| moved && !has_ids)),
                    "Activity ID" => o.or(n.filter(|_| moved || has_ids)),
                    _ if unchanged => o,
                    _ => n,
                };
                if let Some(k) = wanted {
                    let mut k = k.clone();
                    // The settings of a file that is still that program's own: its other rows are read as such (`read`).
                    if own == "SAM Settings" && o.is_none() { let v = format!("{}|{}=1", k.get("Value"), read::MERGED); k.set("Value", v); }
                    own_used.insert(own);
                    node.kids.push(k);
                }
            }
        }
        // A summary task stands on what is under it.
        let parents: HashMap<&Key, &Key> = self.o.tasks.iter().chain(&self.n.tasks).map(|r| (&r.key, &r.parent)).collect();
        let mut above: HashSet<Key> = HashSet::new();
        for key in &stale {
            let mut at = key;
            for _ in 0..64 { let Some(p) = parents.get(at) else { break }; if p.is_empty() { break } above.insert((*p).clone()); at = p; }
        }
        for (key, node) in tasks.iter_mut().filter(|(key, _)| above.contains(key) && !key.starts_with("A:")) {
            let _ = key;
            node.drop(&DERIVED);
            if node.get("Manual") != "1" { node.drop(&["Start", "Finish", "Duration", "EarlyStart", "EarlyFinish", "LateStart", "LateFinish", "FreeSlack", "TotalSlack", "Work", "Cost", "ActualCost", "RemainingCost", "ActualWork", "ActualDuration", "RemainingDuration", "ActualStart", "ActualFinish", "PercentComplete"]); }
        }

        let resources = self.resources(&stale);
        let assignments = self.assignments(&stale);
        for (_, r) in &resources { if r.get("CalendarUID").starts_with("C:") { used_calendars.insert(r.get("CalendarUID").to_owned()); } }
        let project = self.project();
        used_calendars.insert(project.get("CalendarUID").to_owned());
        let calendars = self.calendars(&used_calendars);

        let mut root = project;
        let list = |name: &str, items: Vec<Node>| Node { name: name.into(), text: String::new(), kids: items };
        let finished = |name: &str, order: &str, items: Vec<(Key, Node)>| {
            let order = split(order);
            list(name, items.into_iter().map(|(_, node)| {
                let mut node = Node { kids: node.kids.into_iter().filter_map(|k| self.plain(k)).collect(), ..node };
                node.sort(&order);
                node
            }).collect())
        };
        let mut attributes: Vec<Node> = self.o.fields.iter().filter(|(_, _, n)| !n.kids.is_empty()).map(|(_, _, n)| n.clone()).collect();
        attributes.extend(self.o.codes.iter().filter_map(|c| self.code_entry(c.field)));
        attributes.extend(self.new_fields.iter().cloned());
        for own in own_used {
            if self.o.fields.iter().any(|(label, _, _)| label == own) { continue; }
            let Some(field) = self.field.get(own) else { continue };
            let name = more::custom(*field).map(|(kind, at)| more::own_name(kind, at)).unwrap_or_default();
            attributes.push(list("ExtendedAttribute", vec![Node::leaf("FieldID", field.to_string()), Node::leaf("FieldName", name), Node::leaf("Alias", own)]));
        }
        attributes.sort_by_key(|a| a.get("FieldID").parse::<i64>().unwrap_or(0));
        root.kids.extend([
            list("OutlineCodes", self.tables.clone()), list("ExtendedAttributes", attributes), finished("Calendars", "UID GUID Name IsBaseCalendar IsBaselineCalendar BaseCalendarUID WeekDays Exceptions WorkWeeks", calendars),
            finished("Tasks", TASK_ORDER, tasks), finished("Resources", RESOURCE_ORDER, resources), finished("Assignments", ASSIGNMENT_ORDER, assignments),
        ]);
        root.kids = std::mem::take(&mut root.kids).into_iter().filter_map(|k| self.plain(k)).collect();
        root.drop(if self.sparse { &["BuildNumber"] } else { &[] });
        root.sort(&split(PROJECT_ORDER));
        let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Project xmlns=\"{}\">\r\n", read::NS);
        root.kids.iter().for_each(|k| k.write(&mut out, 1));
        out.push_str("</Project>\r\n");
        Ok(out.into_bytes())
    }
    fn code_entry(&self, field: i64) -> Option<Node> {
        let code = self.o.codes.iter().find(|c| c.field == field)?;
        let mut kids = vec![Node::leaf("FieldID", field.to_string()), Node::leaf("FieldName", more::custom(field).map(|(kind, at)| more::own_name(kind, at))?)];
        if !code.label.starts_with("Outline Code") { kids.push(Node::leaf("Alias", code.label.clone())); }
        if let Some(guid) = code.table.as_ref().map(|t| t.get("Guid")).filter(|g| !g.is_empty()) { kids.push(Node::leaf("Ltuid", guid)); }
        Some(Node { name: "ExtendedAttribute".into(), text: String::new(), kids })
    }

    /// The rows in their final order with their level: as SAM has them now, each group in the original's order where SAM did not change it.
    fn rows(&self) -> Vec<(Key, usize)> {
        let kids = |s: &'a Side| -> HashMap<&'a Key, Vec<&'a Key>> {
            let mut out: HashMap<&Key, Vec<&Key>> = HashMap::new();
            s.tasks.iter().filter(|r| r.key != "P").for_each(|r| out.entry(&r.parent).or_default().push(&r.key));
            out
        };
        let (of_o, of_b, of_n) = (kids(self.o), kids(self.b), kids(self.n));
        let held: HashSet<&Key> = self.b.tasks.iter().map(|r| &r.key).collect();
        let live: HashSet<&Key> = self.n.tasks.iter().map(|r| &r.key).collect();
        let none = Vec::new();
        let children = |parent: &Key| -> Vec<Key> {
            let (o, b, n) = (of_o.get(parent).unwrap_or(&none), of_b.get(parent).unwrap_or(&none), of_n.get(parent).unwrap_or(&none));
            let here: HashSet<&Key> = n.iter().copied().collect();
            let there: HashSet<&Key> = b.iter().copied().collect();
            let common = |list: &[&'a Key]| list.iter().copied().filter(|k| here.contains(k) && there.contains(k)).collect::<Vec<_>>();
            // The rows SAM does not hold keep their place among the others.
            let foreign = |k: &Key| !held.contains(k) && !live.contains(k);
            if common(b) == common(n) {
                let mut out: Vec<Key> = o.iter().filter(|k| here.contains(*k) || foreign(k)).map(|k| (*k).clone()).collect();
                let mut last: Option<Key> = None;
                for k in n {
                    if !out.contains(k) {
                        let at = last.as_ref().and_then(|l| out.iter().position(|x| x == l)).map_or(0, |at| at + 1);
                        out.insert(at, (*k).clone());
                    }
                    last = Some((*k).clone());
                }
                out
            } else {
                let mut out: Vec<Key> = n.iter().map(|k| (*k).clone()).collect();
                let mut last: Option<Key> = None;
                for k in o {
                    if foreign(k) {
                        let at = last.as_ref().and_then(|l| out.iter().position(|x| x == l)).map_or(0, |at| at + 1);
                        out.insert(at, (*k).clone());
                    }
                    if out.contains(k) { last = Some((*k).clone()); }
                }
                out
            }
        };
        let mut out = vec![("P".to_owned(), 0)];
        let mut stack: Vec<(Key, usize)> = children(&"P".to_owned()).into_iter().rev().map(|k| (k, 1)).collect();
        let mut seen: HashSet<Key> = HashSet::new();
        while let Some((key, level)) = stack.pop() {
            if !seen.insert(key.clone()) { continue; }
            stack.extend(children(&key).into_iter().rev().map(|k| (k, level + 1)));
            out.push((key, level));
        }
        out
    }

    fn project(&self) -> Node {
        // Which version a file is of, and where it was made, is not the schedule's.
        const SKIP: [&str; 5] = ["SaveVersion", "BuildNumber", "ProjectExternallyEdited", "CurrentDate", "LastSaved"];
        let changes = changed(&self.b.project, &self.n.project, &SKIP);
        let mut out = Node { name: "Project".into(), text: String::new(), kids: self.elements(&self.o.project, &self.b.project, &self.n.project, &changes, false, &SKIP) };
        if out.kid("SaveVersion").is_none() { out.set("SaveVersion", self.n.project.get("SaveVersion")); }
        // Without it that program counts the work on a task under way as not begun.
        if out.kid("ProjectExternallyEdited").is_none() { out.set("ProjectExternallyEdited", "0"); }
        out
    }
    fn resources(&self, stale: &HashSet<Key>) -> Vec<(Key, Node)> {
        let (b, n): (HashMap<&Key, &Node>, HashMap<&Key, &Node>) = (self.b.resources.iter().map(|(k, r)| (k, r)).collect(), self.n.resources.iter().map(|(k, r)| (k, r)).collect());
        let mut out: Vec<(Key, Node)> = Vec::new();
        const SKIP: [&str; 4] = ["UID", "ID", "CalendarUID", "Initials"];
        let busy: HashSet<&Key> = self.n.assignments.iter().chain(&self.b.assignments).filter(|((t, _), _)| stale.contains(t)).map(|((_, r), _)| r).collect();
        for (key, o) in &self.o.resources {
            let mut node = o.clone();
            if let Some(b) = b.get(key) {
                let Some(n) = n.get(key) else { continue };
                let changes = changed(b, n, &SKIP);
                node.kids = self.elements(o, b, n, &changes, false, &SKIP);
                if busy.contains(key) || !changes.is_empty() { node.drop(&DERIVED); node.drop(&["Work", "ActualWork", "Cost", "ActualCost", "RemainingCost"]); }
            }
            // Its own calendar keeps its number.
            node.set("ID", out.len().to_string());
            out.push((key.clone(), node));
        }
        for (key, n) in &self.n.resources {
            if self.o.resources.iter().any(|(k, _)| k == key) { continue; }
            let mut node = n.clone();
            node.set("UID", self.resource_uid.get(key).cloned().unwrap_or_default());
            node.set("ID", out.len().to_string());
            node.set("CalendarUID", self.calendar_uid.get(&format!("R:{key}")).cloned().unwrap_or_else(|| "-1".into()));
            out.push((key.clone(), node));
        }
        // The first number is 0 only for the row that program keeps for work of nobody.
        let zero = out.first().is_some_and(|(_, r)| r.get("UID") == "0");
        if !zero { for (at, (_, r)) in out.iter_mut().enumerate() { r.set("ID", (at + 1).to_string()); } }
        out
    }
    fn assignments(&self, stale: &HashSet<Key>) -> Vec<(Key, Node)> {
        let index = |s: &'a Side| -> HashMap<&'a (Key, Key), &'a Node> { s.assignments.iter().map(|(k, a)| (k, a)).collect() };
        let (b, n) = (index(self.b), index(self.n));
        let tasks: HashSet<&Key> = self.n.tasks.iter().map(|r| &r.key).collect();
        let held: HashSet<&Key> = self.b.tasks.iter().map(|r| &r.key).collect();
        let resources: HashSet<&Key> = self.n.resources.iter().map(|(k, _)| k).collect();
        let known: HashSet<&Key> = self.b.resources.iter().map(|(k, _)| k).collect();
        let mut out: Vec<(Key, Node)> = Vec::new();
        let mut most = self.o.assignments.iter().filter_map(|(_, a)| a.get("UID").parse::<i64>().ok()).max().unwrap_or(0);
        let mut written: HashSet<&(Key, Key)> = HashSet::new();
        const SKIP: [&str; 3] = ["UID", "TaskUID", "ResourceUID"];
        for (key, o) in &self.o.assignments {
            let (task, resource) = key;
            if held.contains(task) && !tasks.contains(task) || known.contains(resource) && !resources.contains(resource) { continue; }
            let mut node = o.clone();
            match (b.get(key), n.get(key)) {
                (Some(b), Some(n)) => {
                    let changes = changed(b, n, &SKIP);
                    if !changes.is_empty() && !written.insert(key) { continue; }
                    let moved = changes.iter().any(|c| PLACES.contains(&c.as_str()));
                    node.kids = self.elements(o, b, n, &changes, moved, &SKIP);
                }
                (Some(_), None) => continue,
                // The row of nobody spreads the work of a task over time; it is of no use once the task moved.
                (None, _) if resource == "nobody" && stale.contains(task) => { if n.contains_key(key) { continue; } node.kids.clear(); }
                _ => {}
            }
            if node.kids.is_empty() { continue; }
            for (name, uid) in [("TaskUID", o.get("TaskUID")), ("ResourceUID", o.get("ResourceUID"))] { node.set(name, uid); }
            node.set("UID", o.get("UID"));
            written.insert(key);
            out.push((task.clone(), node));
        }
        for (key, n) in &self.n.assignments {
            if written.contains(key) || b.contains_key(key) && !stale.contains(&key.0) || !written.insert(key) { continue; }
            // One that was there but not in the original is one SAM made for itself (a pause); it goes out with the task it belongs to.
            let (Some(task), resource) = (self.task_uid.get(&key.0), if key.1 == "nobody" { Some("-65535".to_owned()) } else { self.resource_uid.get(&key.1).cloned() }) else { continue };
            let Some(resource) = resource else { continue };
            let mut node = n.clone();
            most += 1;
            node.set("UID", most.to_string());
            node.set("TaskUID", task.clone());
            node.set("ResourceUID", resource);
            out.push((key.0.clone(), node));
        }
        out
    }
    fn calendars(&self, used: &HashSet<Key>) -> Vec<(Key, Node)> {
        let index = |s: &'a Side| -> HashMap<&'a Key, &'a Node> { s.calendars.iter().map(|(k, c)| (k, c)).collect() };
        let (b, n) = (index(self.b), index(self.n));
        let mut out: Vec<(Key, Node)> = Vec::new();
        const SKIP: [&str; 4] = ["UID", "Name", "IsBaseCalendar", "WorkWeeks"];
        for (key, o) in &self.o.calendars {
            let mut node = o.clone();
            match (b.get(key), n.get(key)) {
                (Some(b), Some(n)) => {
                    let changes = changed(b, n, &SKIP);
                    if !changes.is_empty() {
                        // SAM writes the days of a work week as dated ones, so they come in one piece.
                        node.drop(&["WeekDays", "Exceptions", "WorkWeeks"]);
                        node.kids.extend(n.kids.iter().filter(|k| matches!(k.name.as_str(), "WeekDays" | "Exceptions")).cloned());
                        if changes.contains("BaseCalendarUID") { node.set("BaseCalendarUID", n.get("BaseCalendarUID")); }
                    }
                }
                // Deleted in SAM, or of a resource that is; not one something still uses.
                (Some(_), None) if !used.contains(key) => continue,
                _ => {}
            }
            out.push((key.clone(), node));
        }
        let mut wanted: HashSet<Key> = used.clone();
        wanted.extend(self.n.resources.iter().filter(|(k, _)| !self.o.resources.iter().any(|(o, _)| o == k)).map(|(k, _)| format!("R:{k}")));
        for (key, n) in &self.n.calendars {
            if out.iter().any(|(k, _)| k == key) || !wanted.contains(key) && b.contains_key(key) { continue; }
            let mut node = n.clone();
            node.set("UID", self.calendar_uid.get(key).cloned().unwrap_or_default());
            out.push((key.clone(), node));
        }
        out
    }
}
/// SAM's record of an activity with the number of its calendar, the last part, made another.
fn with_calendar(record: &str, other: impl Fn(&str) -> Option<String>) -> String {
    let mut parts: Vec<String> = record.split('|').map(str::to_owned).collect();
    if let Some(calendar) = parts.get_mut(15).filter(|c| !c.is_empty()) { if let Some(new) = other(calendar) { *calendar = new; } }
    parts.join("|")
}
/// The same for the tasks its other links come from (part 20). A name may hold the signs that part the list; a link from nowhere goes.
fn with_links(record: &str, other: impl Fn(&str) -> Option<String>) -> String {
    const SIGNS: [(char, &str); 4] = [('%', "%25"), (':', "%3A"), (',', "%2C"), ('|', "%7C")];
    let mut parts: Vec<String> = record.split('|').map(str::to_owned).collect();
    if let Some(links) = parts.get_mut(19).filter(|l| !l.is_empty()) {
        *links = links.split(',').filter_map(|link| {
            let (from, rest) = link.split_once(':')?;
            let from = other(&SIGNS.iter().rev().fold(from.to_owned(), |s, (sign, said)| s.replace(said, &sign.to_string())))?;
            Some(format!("{}:{rest}", SIGNS.iter().fold(from, |s, (sign, said)| s.replace(*sign, said))))
        }).collect::<Vec<_>>().join(",");
    }
    parts.join("|")
}
/// `2d`, `16h` or `30m` as the file writes a length of time.
fn spoken_time(text: &str, day: i64) -> Option<String> {
    let unit = text.chars().last()?;
    let n: f64 = text[..text.len() - unit.len_utf8()].trim().parse().ok()?;
    let minutes = (n * match unit { 'd' => day as f64, 'h' => 60., 'm' => 1., _ => return None }).round() as i64;
    Some(format!("PT{}H{}M0S", minutes / 60, minutes % 60))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_other_links_of_a_task_keep_their_tasks_under_any_name() {
        let record = "TT_Task|DT_FixedDUR2|CP_Drtn|||||||||||||||||7:FF:8.5,12:SS:-16,99:FS:0";
        let names = |uid: &str| match uid { "7" => Some("A:1,|50%3A".to_owned()), "12" => Some("B".to_owned()), _ => None };
        let named = super::with_links(record, names);
        assert_eq!(named.split('|').count(), 20, "{named}");
        let back = super::with_links(&named, |name| match name { "A:1,|50%3A" => Some("70".to_owned()), "B" => Some("120".to_owned()), _ => None });
        assert_eq!(back, record.replace("7:FF", "70:FF").replace("12:SS", "120:SS").replace(",99:FS:0", ""));
        assert_eq!(super::with_links("TT_Task|DT_FixedDUR2", |_| None), "TT_Task|DT_FixedDUR2");
    }
}
