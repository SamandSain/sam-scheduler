//! The workspace's enterprise lists: The standard Enterprise > Resource Curves, Resource Shifts,
//! Activity Step Templates, Roles, Project / Resource / Role / Assignment Codes, Activity Codes (Global and EPS
//! scopes), User Defined Fields and Cost Accounts open with no project. SAM keeps a project's own lists in its document
//! (a project keeps its own copy of every entry it uses); this window edits the workspace's lists
//! (`sam_commands::global_dictionaries`). Code types of the four code subjects are the enterprise code dictionary, the
//! rest the global dictionaries row. The standard layout: Display, the list, Add, Delete, Modify..., Help and Close;
//! Close shows the Preview's lines, Confirm commits exactly that Preview and Back returns to the list. Rows are plain
//! text fields: curve points as percentages, shift periods as start hours, template steps one per line as
//! `ID | Name | Weight`. Project, Resource, Role and Assignment Codes are the standard code window (code_window.rs, shared with a
//! project's codes; screenblk), editing a draft of the enterprise code dictionary; Cost Accounts are the standard Cost Accounts
//! window (the tree, Close, Add, Del. / Merge, Cut, Copy, Paste, the four arrows and Help, and under the tree the
//! account's ID and name and its notes with Modify, Print and Copy; screenblk). Activity Codes are the standard code window too
//! (code_window.rs `Of::Activity`, with the Global / EPS / Project radios), each scope's code types a draft; Activity
//! Step Templates are the standard two lists, the templates over the chosen template's steps with the step's description
//!.
use crate::lang::{told, tr, trs, word};
use crate::grid_role::CellWidth;
use crate::{app::App, grid_role::GridRole};
use eframe::egui;
use std::collections::BTreeMap;
use sam_commands::{global_dictionaries as gd, lan::PreviewCommit, structure_codes::enterprise};
use sam_domain::{
    activity_codes::{ActivityCode, CodeKind, CodeValue},
    activity_details::TemplateStep,
    activity_udf,
    cost_accounts::{AccountKind, CostAccount},
    enterprise_codes::{Change, Saved},
    global_dictionaries::{CodeScope, GlobalActivityCode, GlobalCurve, GlobalDictionaries, GlobalRole, GlobalTemplate},
    shifts::Shift,
    structure_codes::{CodeType, Subject},
    subject_udf,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Curves,
    Shifts,
    Templates,
    Roles,
    /// Code types of one subject (project, resource, role or assignment): the enterprise code dictionary.
    Codes(Subject),
    /// Activity code types of the Global and EPS scopes.
    ActivityCodes,
    /// User defined field definitions of every subject area.
    Fields,
    CostAccounts,
}

/// The subject area of activity fields in the User Defined Fields window (the other areas are `Subject::area`).
const ACTIVITIES: &str = "Activities";

impl Kind {
    fn title(self) -> &'static str {
        match self {
            Kind::Curves => "Resource Curves",
            Kind::Shifts => "Resource Shifts",
            Kind::Templates => "Activity Step Templates",
            Kind::Roles => "Roles",
            Kind::Codes(Subject::Project) => "Project Codes",
            Kind::Codes(Subject::Resource) => "Resource Codes",
            Kind::Codes(Subject::Role) => "Role Codes",
            Kind::Codes(Subject::Assignment) => "Assignment Codes",
            Kind::ActivityCodes => "Activity Codes",
            Kind::Fields => "User Defined Fields",
            Kind::CostAccounts => "Cost Accounts",
        }
    }
    /// The caption above the list. It names the list; there is nothing to choose.
    fn display_caption(self) -> String {
        match self {
            Kind::Shifts => "Global Resource Shifts".into(),
            Kind::Roles => "Current Project's Roles".into(),
            other => other.title().into(),
        }
    }
    fn detail_caption(self) -> &'static str {
        match self {
            Kind::Curves => "Points (21 percentages, comma separated)",
            Kind::Shifts => "Period start hours (0 to 23, comma separated)",
            Kind::Templates => "Steps (one per line: ID | Name | Weight)",
            Kind::Roles => "Parent role ID (blank for a top-level role)",
            Kind::Codes(_) => "Values (one per line: ID | Name | Description | Parent value ID)",
            Kind::ActivityCodes => "Values (one per line: ID | Name | Description | Parent value ID | #RRGGBB color)",
            Kind::Fields => "Default value (blank for none; activity fields take none)",
            Kind::CostAccounts => "Description",
        }
    }
    /// The caption of the second field, for the kinds that have one; also the grid's third column.
    fn extra_caption(self) -> Option<&'static str> {
        match self {
            Kind::Codes(_) | Kind::ActivityCodes => Some("Max length"),
            Kind::Fields => Some("Data type"),
            Kind::CostAccounts => Some("Parent"),
            _ => None,
        }
    }
    fn extra_hint(self) -> &'static str {
        match self {
            Kind::Fields => "text, indicator, integer, number, cost, start_date or finish_date",
            Kind::CostAccounts => "parent cost account ID, blank for a top-level account",
            _ => "1 to 255 characters",
        }
    }
    fn multiline(self) -> bool {
        matches!(self, Kind::Templates | Kind::Codes(_) | Kind::ActivityCodes | Kind::CostAccounts)
    }
    /// The Enterprise command an user picks for this list.
    pub(crate) fn of(cmd: crate::menus::Cmd) -> Option<Kind> {
        use crate::menus::Cmd;
        Some(match cmd {
            Cmd::ResourceCurves => Kind::Curves,
            Cmd::ResourceShifts => Kind::Shifts,
            Cmd::StepTemplates => Kind::Templates,
            Cmd::Roles => Kind::Roles,
            Cmd::ProjectCodes => Kind::Codes(Subject::Project),
            Cmd::ResourceCodes => Kind::Codes(Subject::Resource),
            Cmd::RoleCodes => Kind::Codes(Subject::Role),
            Cmd::AssignmentCodes => Kind::Codes(Subject::Assignment),
            Cmd::ActivityCodes => Kind::ActivityCodes,
            Cmd::UserDefinedFields => Kind::Fields,
            Cmd::CostAccounts => Kind::CostAccounts,
            _ => return None,
        })
    }
}

#[derive(Clone, Default, Debug)]
struct Row {
    id: String,
    name: String,
    detail: String,
    extra: String,
    /// The activity code scope ("" for Global, else the EPS node ID) or the field's subject area; "" for other kinds.
    scope: String,
    /// The saved entry this row edits, so what the window does not show (secure marks, defaults) is kept.
    at: Option<usize>,
}

/// A Preview awaiting Confirm.
enum Review {
    Lists(gd::Request, gd::Preview),
    Codes(enterprise::Request, enterprise::Preview),
}

impl Review {
    fn lines(&self) -> &[String] {
        match self {
            Review::Lists(_, p) => &p.lines,
            Review::Codes(_, p) => &p.lines,
        }
    }
}

pub(crate) struct GlobalDictionaryWindow {
    kind: Kind,
    rows: Vec<Row>,
    selected: usize,
    /// The scope or subject area the grid shows (activity codes, fields).
    filter: String,
    all: GlobalDictionaries,
    codes: Saved,
    /// The workspace's EPS nodes (ID, name), for the EPS scope of activity codes.
    eps: Vec<(String, String)>,
    /// featwin's resource code types offered into the enterprise dictionary.
    legacy: usize,
    review: Option<Review>,
    message: Option<String>,
    /// The ID, name and detail form for the selected row (the standard behaviour opens it from Add and Modify...).
    editing: bool,
    /// Help is showing (the standard Help button; the note about the workspace's own lists is its text).
    help: bool,
    /// The code kinds: the enterprise code dictionary's types as edited (every subject) and the standard code window.
    code_types: Vec<CodeType>,
    code_ui: crate::code_window::State,
    /// Cost Accounts: folded accounts, the standard HTML editor on the selected account's notes, and the standard open message box.
    collapsed: std::collections::BTreeSet<String>,
    notes: Option<crate::html_notes::Editor>,
    notice: Option<AccountNotice>,
    filter_notice_done: bool,
    /// The standard Table Font and Row dialog over the Cost Accounts window's font and row height, while open (screenblk3).
    table: Option<crate::table_style::Editor>,
    /// Activity codes as the standard code window edits them: each scope's code types ("" is Global, else the EPS
    /// node ID) as edited and as saved, and the order the scopes were saved in.
    act_drafts: BTreeMap<String, Vec<CodeType>>,
    act_saved: BTreeMap<String, Vec<CodeType>>,
    act_order: Vec<String>,
    /// Activity Step Templates as the standard two lists edit them.
    lists: TemplateLists,
}
impl GlobalDictionaryWindow {
    /// The window's own message line (a refusal shows here, not in the main window's status).
    pub(crate) fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }
}


/// The standard Activity Step Templates lists as edited: the templates, the chosen template and step, and the standard HTML
/// editor on the chosen step's description while open. The workspace window edits the workspace's list; a shared
/// project's window edits the templates its server keeps with the project.
#[derive(Clone, Debug, Default)]
pub(crate) struct TemplateLists {
    pub(crate) templates: Vec<GlobalTemplate>,
    pub(crate) template_at: Option<usize>,
    pub(crate) step_at: Option<usize>,
    pub(crate) step_notes: Option<crate::html_notes::Editor>,
}

impl TemplateLists {
    /// The lists over `templates`, the first one chosen, as the standard behaviour opens its window.
    pub(crate) fn over(templates: Vec<GlobalTemplate>) -> Self {
        let template_at = (!templates.is_empty()).then_some(0);
        Self { templates, template_at, step_at: None, step_notes: None }
    }
}

/// The code window's draft subject for activity code types: the window keeps one scope's activity code types in each
/// list, so the subject only satisfies `code_window::apply_to` and never leaves this window.
const ACTIVITY_DRAFT: Subject = Subject::Project;

/// The scope key of an activity code: "" for Global, else its EPS node ID.
fn scope_key(scope: &CodeScope) -> String {
    match scope {
        CodeScope::Global => String::new(),
        CodeScope::Eps { eps_id } => eps_id.clone(),
    }
}

/// The workspace's activity codes as the code window's types, by scope, with the scopes in their saved order.
fn activity_drafts(all: &GlobalDictionaries) -> (Vec<String>, BTreeMap<String, Vec<CodeType>>) {
    let mut order: Vec<String> = Vec::new();
    let mut map: BTreeMap<String, Vec<CodeType>> = BTreeMap::new();
    for c in &all.activity_codes {
        let key = scope_key(&c.scope);
        if !order.contains(&key) {
            order.push(key.clone());
        }
        let d = &c.definition;
        map.entry(key).or_default().push(CodeType {
            subject: ACTIVITY_DRAFT,
            id: d.id.clone(),
            name: d.name.clone(),
            max_length: d.max_length,
            values: d.values.clone(),
            secure: d.secure,
            default_value_id: None,
        });
    }
    (order, map)
}

/// The code window's types back as the workspace's activity code list: the saved scopes in their order, then new ones.
fn activity_list(order: &[String], map: &BTreeMap<String, Vec<CodeType>>) -> Vec<GlobalActivityCode> {
    let mut keys = order.to_vec();
    keys.extend(map.keys().filter(|k| !order.contains(k)).cloned());
    keys.iter()
.flat_map(|k| {
            map.get(k).into_iter().flatten().map(move |t| GlobalActivityCode {
                scope: if k.is_empty() { CodeScope::Global } else { CodeScope::Eps { eps_id: k.clone() } },
                definition: ActivityCode { kind: CodeKind::Local, id: t.id.clone(), name: t.name.clone(), max_length: t.max_length, values: t.values.clone(), secure: t.secure, scope: None },
            })
        })
.collect()
}

/// The two by-scope lists hold the same types (a scope with no types counts as absent).
fn same_scopes(a: &BTreeMap<String, Vec<CodeType>>, b: &BTreeMap<String, Vec<CodeType>>) -> bool {
    let kept = |m: &BTreeMap<String, Vec<CodeType>>| m.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.clone(), v.clone())).collect::<BTreeMap<_, _>>();
    kept(a) == kept(b)
}

/// The standard message boxes of the Cost Accounts window: the filter notice before the first Add, the question of Del. / Merge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccountNotice {
    Add,
    Delete,
}

fn percent_text(weights: &[u32]) -> String {
    weights
.iter()
.map(|w| {
            let whole = w / 10_000;
            let frac = w % 10_000;
            if frac == 0 { whole.to_string() } else { format!("{whole}.{frac:04}").trim_end_matches('0').to_owned() }
        })
.collect::<Vec<_>>()
.join(", ")
}

fn parse_percents(text: &str) -> Result<Vec<u32>, String> {
    text.split(',')
.map(|p| {
            let p = p.trim();
            let (whole, frac) = p.split_once('.').unwrap_or((p, ""));
            if whole.is_empty() && frac.is_empty() || frac.len() > 4 || !whole.bytes().chain(frac.bytes()).all(|b| b.is_ascii_digit()) {
                return Err(format!("{p:?} is not a percentage"));
            }
            let whole: u32 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| format!("{p:?} is not a percentage"))? };
            let frac: u32 = format!("{frac:0<4}").parse().unwrap_or(0);
            whole.checked_mul(10_000).and_then(|w| w.checked_add(frac)).ok_or_else(|| format!("{p:?} is too large"))
        })
.collect()
}

fn parse_hours(text: &str) -> Result<Vec<u8>, String> {
    text.split(',').map(|h| h.trim().parse::<u8>().map_err(|_| format!("{:?} is not an hour from 0 to 23", h.trim()))).collect()
}

fn parse_steps(text: &str) -> Result<Vec<TemplateStep>, String> {
    text.lines()
.filter(|l| !l.trim().is_empty())
.map(|l| {
            let parts: Vec<&str> = l.split('|').map(str::trim).collect();
            let [id, name, weight] = parts[..] else { return Err(format!("{l:?}: write each step as ID | Name | Weight")) };
            let weight = weight.parse::<u32>().map_err(|_| format!("{l:?}: the weight is a whole number"))?;
            Ok(TemplateStep { id: id.into(), name: name.into(), weight, description: String::new() })
        })
.collect()
}

/// One code value as `ID | Name | Description | Parent value ID` (and `| #RRGGBB` with colors), empty parts at the
/// end left out.
fn value_text(v: &CodeValue, color: bool) -> String {
    let mut parts = vec![v.id.clone(), v.name.clone(), v.description.clone(), v.parent_id.clone().unwrap_or_default()];
    if color {
        parts.push(v.color.clone().unwrap_or_default());
    }
    while parts.len() > 2 && parts.last().is_some_and(String::is_empty) {
        parts.pop();
    }
    parts.join(" | ")
}

fn values_text(values: &[CodeValue], color: bool) -> String {
    values.iter().map(|v| value_text(v, color)).collect::<Vec<_>>().join("\n")
}

fn parse_code_values(text: &str, color: bool) -> Result<Vec<CodeValue>, String> {
    let most = if color { 5 } else { 4 };
    text.lines()
.filter(|l| !l.trim().is_empty())
.map(|l| {
            let parts: Vec<&str> = l.split('|').map(str::trim).collect();
            if parts.len() < 2 || parts.len() > most {
                return Err(format!(
                    "{l:?}: write each value as ID | Name | Description | Parent value ID{}",
                    if color { " | #RRGGBB" } else { "" }
));
            }
            let part = |i: usize| parts.get(i).copied().unwrap_or("");
            Ok(CodeValue {
                id: part(0).into(),
                name: part(1).into(),
                description: part(2).into(),
                parent_id: Some(part(3).to_owned()).filter(|p| !p.is_empty()),
                color: Some(part(4).to_ascii_uppercase()).filter(|c| !c.is_empty()),
            })
        })
.collect()
}

fn max_length(text: &str) -> Result<u16, String> {
    text.trim().parse::<u16>().ok().filter(|n| (1..=255).contains(n)).ok_or_else(|| "Enter a maximum value length from 1 to 255".to_owned())
}

/// The serialized name of a field data type (text, start_date,...).
fn type_name(serialized: serde_json::Result<serde_json::Value>) -> String {
    serialized.ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn area_subject(area: &str) -> Option<subject_udf::Subject> {
    subject_udf::Subject::ALL.into_iter().find(|s| s.area() == area)
}

fn optional(text: &str) -> Option<String> {
    Some(text.trim().to_owned()).filter(|t| !t.is_empty())
}

impl Row {
    fn from_store(all: &GlobalDictionaries, codes: &Saved, kind: Kind) -> Vec<Row> {
        let row = |at: usize, id: &str, name: &str, detail: String| Row { id: id.into(), name: name.into(), detail, at: Some(at), ..Row::default() };
        match kind {
            Kind::Curves => all.curves.iter().enumerate().map(|(i, c)| row(i, &c.id, &c.name, percent_text(&c.weights))).collect(),
            Kind::Shifts => all
.shifts
.iter()
.enumerate()
.map(|(i, s)| row(i, &s.id, &s.name, s.period_starts.iter().map(u8::to_string).collect::<Vec<_>>().join(", ")))
.collect(),
            Kind::Templates => all
.step_templates
.iter()
.enumerate()
.map(|(i, t)| row(i, &t.id, &t.name, t.steps.iter().map(|s| format!("{} | {} | {}", s.id, s.name, s.weight)).collect::<Vec<_>>().join("\n")))
.collect(),
            // A role's Responsibilities note rides in `extra`.
            Kind::Roles => all.roles.iter().enumerate().map(|(i, r)| Row { extra: r.responsibilities.clone().unwrap_or_default(), ..row(i, &r.id, &r.name, r.parent_id.clone().unwrap_or_default()) }).collect(),
            Kind::Codes(subject) => codes
.types
.iter()
.enumerate()
.filter(|(_, t)| t.subject == subject)
.map(|(i, t)| Row { extra: t.max_length.to_string(), ..row(i, &t.id, &t.name, values_text(&t.values, false)) })
.collect(),
            Kind::ActivityCodes => all
.activity_codes
.iter()
.enumerate()
.map(|(i, c)| Row {
                    extra: c.definition.max_length.to_string(),
                    scope: match &c.scope {
                        CodeScope::Global => String::new(),
                        CodeScope::Eps { eps_id } => eps_id.clone(),
                    },
..row(i, &c.definition.id, &c.definition.name, values_text(&c.definition.values, true))
                })
.collect(),
            Kind::Fields => all
.activity_udf_definitions
.iter()
.map(|d| Row { id: d.id.clone(), name: d.name.clone(), extra: type_name(serde_json::to_value(&d.data_type)), scope: ACTIVITIES.into(), ..Row::default() })
.chain(all.udf_definitions.iter().map(|d| Row {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    detail: d.default_value.clone().unwrap_or_default(),
                    extra: type_name(serde_json::to_value(&d.data_type)),
                    scope: d.subject.area().into(),
                    at: None,
                }))
.collect(),
            Kind::CostAccounts => all
.cost_accounts
.iter()
.enumerate()
.map(|(i, a)| Row { extra: a.parent_id.clone().unwrap_or_default(), ..row(i, &a.id, &a.name, a.description.clone()) })
.collect(),
        }
    }

    /// The window's rows written back into `all`'s list for `kind` (not for the code kinds).
    fn into_all(rows: &[Row], all: &mut GlobalDictionaries, kind: Kind) -> Result<(), String> {
        let id = |r: &Row| r.id.trim().to_owned();
        let name = |r: &Row| r.name.trim().to_owned();
        match kind {
            Kind::Curves => {
                all.curves = rows.iter().map(|r| Ok(GlobalCurve { id: id(r), name: name(r), weights: parse_percents(&r.detail)? })).collect::<Result<_, String>>()?;
            }
            Kind::Shifts => {
                all.shifts = rows.iter().map(|r| Ok(Shift { id: id(r), name: name(r), period_starts: parse_hours(&r.detail)? })).collect::<Result<_, String>>()?;
            }
            Kind::Templates => {
                all.step_templates = rows.iter().map(|r| Ok(GlobalTemplate { id: id(r), name: name(r), steps: parse_steps(&r.detail)? })).collect::<Result<_, String>>()?;
            }
            Kind::Roles => {
                all.roles = rows.iter().map(|r| GlobalRole { id: id(r), name: name(r), parent_id: optional(&r.detail), responsibilities: optional(&r.extra) }).collect();
            }
            Kind::ActivityCodes => {
                let before = all.activity_codes.clone();
                all.activity_codes = rows
.iter()
.map(|r| {
                        let secure = r.at.and_then(|i| before.get(i)).is_some_and(|c| c.definition.secure);
                        Ok(GlobalActivityCode {
                            scope: match optional(&r.scope) {
                                None => CodeScope::Global,
                                Some(eps_id) => CodeScope::Eps { eps_id },
                            },
                            definition: ActivityCode {
                                kind: CodeKind::Local,
                                id: id(r),
                                name: name(r),
                                max_length: max_length(&r.extra)?,
                                values: parse_code_values(&r.detail, true)?,
                                secure,
                                scope: None,
                            },
                        })
                    })
.collect::<Result<_, String>>()?;
            }
            Kind::Fields => {
                let (mut fields, mut activity) = (vec![], vec![]);
                for r in rows {
                    if r.scope == ACTIVITIES {
                        if !r.detail.trim().is_empty() {
                            return Err(format!("Activity field {}: activity fields take no default value", id(r)));
                        }
                        activity.push(activity_udf::Definition {
                            kind: activity_udf::DefinitionKind::Local,
                            id: id(r),
                            name: name(r),
                            data_type: activity_udf::DataType::try_from(r.extra.trim().to_owned())?,
                        });
                    } else {
                        let subject = area_subject(&r.scope).ok_or_else(|| format!("Field {}: pick a subject area", id(r)))?;
                        fields.push(subject_udf::Definition {
                            subject,
                            id: id(r),
                            name: name(r),
                            data_type: subject_udf::DataType::try_from(r.extra.trim().to_owned())?,
                            default_value: optional(&r.detail),
                        });
                    }
                }
                all.udf_definitions = fields;
                all.activity_udf_definitions = activity;
            }
            Kind::CostAccounts => {
                all.cost_accounts = rows
.iter()
.map(|r| CostAccount { kind: AccountKind::Local, id: id(r), name: name(r), description: r.detail.trim_end().to_owned(), parent_id: optional(&r.extra) })
.collect();
            }
            Kind::Codes(_) => return Err("Code types are kept in the enterprise code dictionary.".into()),
        }
        Ok(())
    }
}

impl App {
    /// The Enterprise list `cmd` names, when the workspace window is where it opens: standalone (a shared server keeps
    /// its own dictionaries and routes) and no project open, as the standard behaviour enables these lists with no project.
    pub(crate) fn open_workspace_list(&mut self, cmd: crate::menus::Cmd) -> bool {
        if self.session.is_some() || self.lan.active() {
            return false;
        }
        match Kind::of(cmd) {
            Some(kind) => {
                self.open_global_dictionary(kind);
                true
            }
            None => false,
        }
    }

    /// Opens Enterprise > Activity Step Templates over the workspace's list, from a workspace project's Steps
    /// tab. With `new` (a name and steps: Save this activity's steps as template) a template holding them is added at
    /// the end and chosen, with the first free `TMPL<n>` ID; Close lists it for review and Confirm keeps it.
    pub(crate) fn open_step_templates_with(&mut self, new: Option<(String, Vec<TemplateStep>)>) {
        self.open_global_dictionary(Kind::Templates);
        let (Some(w), Some((name, steps))) = (self.global_dictionary_window.as_mut(), new) else {
            return;
        };
        let lists = &mut w.lists;
        let id = free_id("TMPL", |c| lists.templates.iter().any(|t| t.id.eq_ignore_ascii_case(c)));
        // The standard names take up to 256 bytes; an activity name can be longer. The steps are numbered S1, S2,... (an
        // activity's steps and weighted steps may share an ID; the standard template grid shows no step IDs).
        let mut cut = name.len().min(256);
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        let steps = steps.into_iter().enumerate().map(|(i, s)| TemplateStep { id: format!("S{}", i + 1), ..s }).collect();
        lists.templates.push(GlobalTemplate { id, name: name[..cut].to_owned(), steps });
        lists.template_at = Some(lists.templates.len() - 1);
        lists.step_at = None;
        lists.step_notes = None;
    }

    /// Opens the workspace window on `kind` (also with a project open, from the Activity Codes dialog's Global and
    /// EPS scopes: the workspace's lists, each project keeping its own copies).
    pub(crate) fn open_global_dictionary(&mut self, kind: Kind) {
        let Some(store) = &self.store else {
            self.report(Err("Open a workspace first: the lists are kept in it.".into()));
            return;
        };
        let read = || -> Result<GlobalDictionaryWindow, String> {
            let all = store.global_dictionaries()?;
            let codes = store.enterprise_codes()?;
            let eps = store.eps_directory()?.nodes.into_iter().map(|(id, node)| (id, node.name)).collect();
            let mut rows = Row::from_store(&all, &codes, kind);
            let mut legacy = 0;
            let mut code_types = codes.types.clone();
            if kind == Kind::Codes(Subject::Resource) {
                for t in gd::legacy_resource_code_offer(&all, &codes) {
                    legacy += 1;
                    rows.push(Row { id: t.id.clone(), name: t.name.clone(), detail: values_text(&t.values, false), extra: t.max_length.to_string(), ..Row::default() });
                    code_types.push(t);
                }
            }
            let filter = if kind == Kind::Fields { ACTIVITIES.to_owned() } else { String::new() };
            let selected = rows.iter().position(|r| r.scope == filter).unwrap_or(0);
            let (act_order, act_saved) = activity_drafts(&all);
            // The standard behaviour selects the first template when the window opens.
            let lists = TemplateLists::over(all.step_templates.clone());
            Ok(GlobalDictionaryWindow {
                kind,
                rows,
                selected,
                filter,
                all,
                codes,
                eps,
                legacy,
                review: None,
                message: None,
                editing: false,
                help: false,
                code_types,
                code_ui: crate::code_window::State::default(),
                collapsed: Default::default(),
                notes: None,
                notice: None,
                filter_notice_done: false,
                table: None,
                act_drafts: act_saved.clone(),
                act_saved,
                act_order,
                lists,
            })
        };
        match read() {
            Ok(window) => self.global_dictionary_window = Some(window),
            Err(e) => self.report(Err(e)),
        }
    }

    /// Draws the window while it is open (called once a frame). The standard window: the Display menu button, the
    /// list, and the button column Add, Delete, Modify... (Shift up and Shift down for step templates), then Help and
    /// Close; a shift's Modify... opens Define Resource Shifts over the list. Close lists the changes for review (with
    /// nothing changed it just closes); Confirm commits exactly that Preview, Back returns to the list.
    pub(crate) fn show_global_dictionary_window(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.global_dictionary_window.take() else { return };
        let (mut close, mut cancel, mut confirm, mut back) = (false, false, false, false);
        let (mut copy, mut to_project) = (false, false);
        // A page to print (file stem, HTML) and a note to print (file stem, title, note).
        let (mut print_page, mut print_note): (Option<(&'static str, String)>, Option<(&'static str, &'static str, String)>) = (None, None);
        // The Roles window's Print Preview.
        let mut print_roles: Option<String> = None;
        // A window over this one (the code definitions, the notes editor, a message box) takes Escape for itself.
        let overlay = w.code_ui.definitions || w.notes.is_some() || w.notice.is_some() || w.table.is_some() || w.lists.step_notes.is_some();
        let workspace = self.workspace_path.clone();
        let project_open = self.session.is_some();
        let modal = crate::theme::Modal::new(egui::Id::new("compat-global-dictionary")).show(ctx, |ui| {
            if w.review.is_some() || !matches!(w.kind, Kind::Curves | Kind::Shifts | Kind::Fields) {
                crate::kit::set_min_width(ui, 640.);
            }
            crate::theme::heading(ui, w.kind.title());
            if let Some(review) = &w.review {
                crate::theme::strong(ui, tr("Review Changes"));
                egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                    for line in review.lines() {
                        ui.label(told(line));
                    }
                });
                if let Some(m) = &w.message {
                    ui.colored_label(crate::theme::CRITICAL, told(m));
                }
                crate::kit::rule(ui);
                crate::kit::row(ui, |ui| {
                    confirm = ui.add(crate::kit::cmd("Confirm")).clicked();
                    back = ui.add(crate::kit::cmd("Back")).clicked();
                });
                return;
            }
            // The standard Roles window: its own pane, as Cost Accounts has.
            if w.kind == Kind::Roles {
                close = roles_pane(ui, &mut w, &mut print_roles, &mut print_note);
                return;
            }
            match w.kind {
                Kind::Codes(subject) => {
                    close = codes_pane(ui, &mut w, subject);
                    return;
                }
                Kind::CostAccounts => {
                    close = cost_accounts_pane(ui, &mut w, &mut print_page, &mut print_note, &workspace);
                    return;
                }
                Kind::ActivityCodes => {
                    close = activity_codes_pane(ui, &mut w, project_open, &mut to_project, &mut copy);
                    return;
                }
                Kind::Templates => {
                    close = templates_pane(ui, &mut w.lists, w.message.as_deref(), &mut print_page, &mut print_note);
                    return;
                }
                _ => {}
            }
            // The reference's list window: the framed list with its
            // Display bar at the left, the command column at the right, the window exactly as big as the two (kit::list_window).
            // Curves, Shifts and User Defined Fields reach here; the other kinds have their own panes above.
            if w.legacy > 0 {
                ui.weak(trs(format!(
                    "{} resource code types saved by an earlier SAM build are listed; Close and Confirm save them into the enterprise code dictionary.",
                    w.legacy
)));
            }
            to_project = scope_choice(ui, &mut w, project_open);
            let (kind, selected) = (w.kind, w.selected);
            let cols = list_cols(kind);
            let icon = list_icon(kind);
            let shown: Vec<usize> = w.rows.iter().enumerate().filter(|(_, r)| r.scope == w.filter).map(|(i, _)| i).collect();
            let empty = shown.is_empty().then_some("This list is empty. Press Add to create the first entry.");
            let has = w.rows.get(selected).is_some_and(|r| r.scope == w.filter);
            let display = kind.display_caption();
            let (mut add, mut delete, mut modify, mut help) = (false, false, false, false);
            let mut pick: Option<(usize, bool)> = None;
            let rows = &w.rows;
            let (_, ()) = crate::kit::list_window(
                ui,
                ("global-dictionary", kind.title()),
                &cols,
                8,
                Some(&display),
                empty,
                |ui| {
                    for &i in &shown {
                        let cells = row_cells(kind, &rows[i]);
                        let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
                        let row = crate::kit::list_row(ui, &cols, selected == i, icon, &cells);
                        if row.double_clicked() {
                            pick = Some((i, true));
                        } else if row.clicked() {
                            pick = Some((i, false));
                        }
                    }
                },
                |col| {
                    use crate::kit::Btn;
                    // The reference's column:
                    // Close | Add, Delete | Modify... | Help. User Defined Fields has no Modify...: its rows open the field.
                    close = col.button(Btn::new("Close"));
                    col.gap();
                    add = col.button(Btn::new("Add"));
                    delete = col.button(Btn::new("Delete").enabled(has).why("Select a row in the list first."));
                    if kind != Kind::Fields {
                        col.gap();
                        modify = col.button(Btn::new("Modify...").enabled(has).why("Select a row in the list first."));
                    }
                    col.gap();
                    help = col.button(Btn::new("Help"));
                },
);
            if let Some((i, open)) = pick {
                w.selected = i;
                // The reference's User Defined Fields edits a field from its row (no Modify... in its column): a double click
                // opens the field's window; in the other lists a double click is Modify....
                if open {
                    w.editing = true;
                }
            }
            if add {
                let mut row = Row { scope: w.filter.clone(), ..Row::default() };
                let (stem, word) = match kind {
                    Kind::Shifts => ("SHIFT", "Shift"),
                    Kind::Curves => ("CURVE", "Curve"),
                    _ => ("FIELD", "Field"),
                };
                row.id = free_id(stem, |c| w.rows.iter().any(|r| r.id.trim() == c));
                row.name = format!("{word} {}", row.id.trim_start_matches(stem));
                match kind {
                    Kind::Fields => row.extra = "text".into(),
                    Kind::Shifts => row.detail = "0".into(),
                    _ => {}
                }
                w.rows.push(row);
                w.selected = w.rows.len() - 1;
                w.editing = true;
            }
            if delete {
                let at = w.selected;
                w.rows.remove(at);
                w.selected = at.saturating_sub(1);
                w.editing = false;
            }
            if modify {
                w.editing = true;
            }
            if help {
                w.help = !w.help;
            }
            if w.help {
                ui.add_space(crate::layout::SP_SM);
                ui.weak(if project_open {
                    tr("These are the workspace's lists. Each project keeps its own copy of the entries it uses. Close lists the changes for review; Confirm keeps them.")
                } else {
                    tr("No project is open: these are the workspace's own lists. A project keeps its own in its document. Close lists the changes for review; Confirm keeps them.")
                });
            }
            if let Some(m) = &w.message {
                ui.colored_label(crate::theme::CRITICAL, told(m));
            }
        });
        cancel |= crate::kit::dismissed(&modal);
        if overlay {
            cancel = false;
        }
        if let Some((stem, page)) = print_page {
            let result = crate::compat_dictionary::write_print(&self.workspace_path, stem, &page);
            self.report(result);
        }
        if let Some(page) = print_roles {
            let result = crate::compat_dictionary::write_print(&self.workspace_path, "roles", &page);
            self.report(result);
        }
        if let Some((stem, title, note)) = print_note {
            let result = crate::html_notes::print(&self.workspace_path, stem, title, &note);
            self.report(result);
        }
        // The reference's Modify... on a shift opens its own window, "Define Resource Shifts: <shift>", over the list (capture
        // ent-resource-shifts-modify): the "Define Shifts" panel (Shift, Start Hour, Duration (Hrs)) with Add and Delete under
        // it, and Close and Help in the column at the right.
        if w.review.is_none() && w.editing && w.kind == Kind::Shifts && w.selected < w.rows.len() && !close && !cancel {
            let at = w.selected;
            let (mut done, mut help) = (false, false);
            let define = crate::theme::Modal::new(egui::Id::new("compat-define-shift")).show(ctx, |ui| {
                use crate::kit::{Btn, Col};
                let r = &mut w.rows[at];
                let shown = if r.name.trim().is_empty() { "(New Shift)".to_owned() } else { r.name.trim().to_owned() };
                crate::theme::heading(ui, format!("Define Resource Shifts: {shown}"));
                crate::layout::form_grid("define-shift-name").show(ui, |ui| {
                    crate::layout::text_row(ui, "Shift Name", &mut r.name, crate::layout::Width::Medium);
                });
                ui.add_space(crate::layout::SP_SM);
                let mut starts: Vec<u8> = parse_hours(&r.detail).unwrap_or_default();
                if starts.first() != Some(&0) {
                    starts.insert(0, 0);
                }
                let key = egui::Id::new(("define-shift-period", at));
                let mut period: usize = ui.ctx().data(|d| d.get_temp::<usize>(key)).unwrap_or(0).min(starts.len() - 1);
                let cols = [Col::new("Shift", 64.), Col::new("Start Hour", 104.), Col::new("Duration (Hrs)", 120.)];
                let periods = starts.clone();
                crate::kit::list_window(
                    ui,
                    ("define-shift", at),
                    &cols,
                    4,
                    Some("Define Shifts"),
                    None,
                    |ui| {
                        for (n, &start) in periods.iter().enumerate() {
                            let end = periods.get(n + 1).copied().unwrap_or(24);
                            let cells = [(n + 1).to_string(), format!("{start:02}:00"), (end - start).to_string()];
                            if crate::kit::list_row(ui, &cols, period == n, Some(crate::icons::IconId::Shifts), &[&cells[0], &cells[1], &cells[2]]).clicked() {
                                period = n;
                            }
                        }
                    },
                    |col| {
                        done = col.button(Btn::new("Close"));
                        col.gap();
                        help = col.button(Btn::new("Help"));
                    },
);
                // Under the panel: Add, Delete and the chosen period's start hour (the first period starts the day at 00:00).
                let last = *starts.last().unwrap_or(&0);
                let next = last + (24 - last) / 2;
                ui.add_space(crate::layout::SP_SM);
                crate::kit::row(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = crate::layout::SP_SM;
                    let add = crate::kit::button(ui, Btn::new("Add").enabled(next > last).why("The last period is one hour long: there is no room for another."));
                    if crate::kit::pressed(ui, &add) {
                        starts.push(next);
                        period = starts.len() - 1;
                    }
                    let delete = crate::kit::button(ui, Btn::new("Delete").enabled(period > 0).why("The first period starts the day; pick a later one to delete."));
                    if crate::kit::pressed(ui, &delete) {
                        starts.remove(period);
                        period -= 1;
                    }
                    if period > 0 {
                        let low = starts[period - 1] + 1;
                        let high = starts.get(period + 1).map_or(23, |h| h - 1);
                        let mut hour = starts[period];
                        let label = ui.label(tr("Start Hour"));
                        if ui.add(egui::DragValue::new(&mut hour).range(low..=high).suffix(":00")).labelled_by(label.id).changed() {
                            starts[period] = hour;
                        }
                    }
                });
                r.detail = starts.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
                ui.ctx().data_mut(|d| d.insert_temp(key, period));
                if w.help {
                    ui.add_space(crate::layout::SP_SM);
                    ui.weak(tr("A shift is a day split into periods: each period starts at its start hour and runs to the next one's (the last to midnight). Close returns to the list; the list's Close lists the changes for review."));
                }
            });
            if help {
                w.help = !w.help;
            }
            if done || crate::kit::dismissed(&define) {
                w.editing = false;
            }
        }
        // A curve's or a field's own window over the list (the reference's Modify... and a field row's double click): its
        // fields in one form, Close and Help in the column at the right.
        if w.review.is_none() && w.editing && matches!(w.kind, Kind::Curves | Kind::Fields) && w.selected < w.rows.len() && !close && !cancel {
            let (at, kind) = (w.selected, w.kind);
            let (mut done, mut help) = (false, false);
            let entry = crate::theme::Modal::new(egui::Id::new("compat-dictionary-entry")).show(ctx, |ui| {
                use crate::kit::Btn;
                let r = &mut w.rows[at];
                let what = if kind == Kind::Curves { "Resource Curve" } else { "User Defined Field" };
                let shown = if r.name.trim().is_empty() { "(new)".to_owned() } else { r.name.trim().to_owned() };
                crate::theme::heading(ui, format!("{what}: {shown}"));
                crate::kit::beside(ui, |ui| {
                    ui.vertical(|ui| {
                        crate::layout::form_grid("dictionary-entry").show(ui, |ui| {
                            crate::layout::text_row(ui, "ID", &mut r.id, crate::layout::Width::Medium);
                            crate::layout::text_row(ui, if kind == Kind::Fields { "Title" } else { "Name" }, &mut r.name, crate::layout::Width::Long);
                            if let Some(extra) = kind.extra_caption() {
                                let c = ui.label(extra);
                                // A field's data type is one of the reference's types, picked, not typed.
                                egui::ComboBox::from_id_salt("dictionary-entry-type")
.width(crate::kit::within(ui, crate::layout::W_MEDIUM))
.selected_text(told(data_type_label(&r.extra)))
.show_ui(ui, |ui| {
                                        for (value, label) in DATA_TYPES {
                                            ui.selectable_value(&mut r.extra, (*value).to_owned(), told(*label));
                                        }
                                    })
.response
.labelled_by(c.id);
                                ui.end_row();
                            }
                        });
                        ui.add_space(crate::layout::SP_SM);
                        crate::layout::stacked(ui, kind.detail_caption(), |ui| ui.add(egui::TextEdit::singleline(&mut r.detail).desired_width(crate::kit::within(ui, crate::layout::W_LONG + crate::layout::LABEL_COLUMN))));
                    });
                    ui.add_space(crate::kit::COLUMN_GAP);
                    crate::kit::command_column(ui, |col| {
                        done = col.button(Btn::new("Close"));
                        col.gap();
                        help = col.button(Btn::new("Help"));
                    });
                });
                if w.help {
                    ui.add_space(crate::layout::SP_SM);
                    ui.weak(tr("Close returns to the list; the list's Close lists the changes for review and Confirm keeps them."));
                }
            });
            if help {
                w.help = !w.help;
            }
            if done || crate::kit::dismissed(&entry) {
                w.editing = false;
            }
        }
        if to_project {
            // The standard Project radio: the open project's own codes, in its Activity Codes dialog.
            self.open_dialog(crate::dialogs::Dialog::ActivityCodes { manager: Box::default() });
            return;
        }
        if copy {
            match self.copy_code_to_project(&w) {
                Ok(done) => {
                    self.report(Ok(done));
                    w.message = None;
                }
                Err(e) => w.message = Some(e),
            }
        }
        if back {
            w.review = None;
            w.message = None;
        }
        if close {
            match self.review_workspace_lists(&w) {
                // Nothing changed: Close just closes, as in the standard behaviour.
                Ok(None) => return,
                Ok(Some(review)) => {
                    w.review = Some(review);
                    w.editing = false;
                    w.message = None;
                }
                Err(e) => w.message = Some(e),
            }
        }
        if confirm && let Some(review) = w.review.take() {
            match self.commit_workspace_lists(&w, review) {
                Ok(done) => {
                    self.report(Ok(done));
                    return;
                }
                Err(e) => w.message = Some(e),
            }
        }
        if !cancel {
            self.global_dictionary_window = Some(w);
        }
    }

    /// Copies the selected saved workspace activity code type into the open project (Command::SaveActivityCodeDirectoryEntry,
    /// replacing the project's copy of the same ID); the working copy holds it until Commit.
    fn copy_code_to_project(&mut self, w: &GlobalDictionaryWindow) -> Result<String, String> {
        let id = w.code_ui.type_id.clone();
        if id.is_empty() {
            return Err("Select a code type.".into());
        }
        let entry = w
.all
.activity_codes
.iter()
.find(|c| scope_key(&c.scope) == w.filter && c.definition.id == id)
.ok_or("Save the code type first: a project copies the saved workspace entry.")?;
        let session = self.session.as_ref().ok_or("Open a project to copy the code type into it.")?;
        let replace = sam_commands::activity_code_directory(session.document())?.iter().any(|c| c.id == entry.definition.id);
        self.apply(sam_commands::Command::SaveActivityCodeDirectoryEntry { code: entry.definition.clone(), replace })?;
        Ok(format!(
            "Activity code {} ({} scope) copied into this project. Commit to keep it.",
            entry.definition.id,
            entry.scope.label()
))
    }

    /// The Preview of the window's rows (nothing saved); None when the rows change nothing.
    fn review_workspace_lists(&self, w: &GlobalDictionaryWindow) -> Result<Option<Review>, String> {
        let store = self.store.as_ref().ok_or("No workspace is open.")?;
        match w.kind {
            Kind::Codes(subject) => {
                let types = w.code_types.clone();
                let mine = |list: &[CodeType]| list.iter().filter(|t| t.subject == subject).cloned().collect::<Vec<_>>();
                if mine(&types) == mine(&w.codes.types) {
                    return Ok(None);
                }
                let request = enterprise::Request { change: Change { expected_revision: w.codes.revision, types } };
                let preview = enterprise::preview(store, &request)?;
                Ok(Some(Review::Codes(request, preview)))
            }
            Kind::Templates => {
                if w.lists.templates == w.all.step_templates {
                    return Ok(None);
                }
                let mut lists = w.all.clone();
                lists.step_templates = w.lists.templates.clone();
                let request = gd::Request { expected_revision: w.all.revision, lists };
                let preview = gd::preview(store, &request)?;
                Ok(Some(Review::Lists(request, preview)))
            }
            Kind::ActivityCodes => {
                if same_scopes(&w.act_drafts, &w.act_saved) {
                    return Ok(None);
                }
                let mut lists = w.all.clone();
                lists.activity_codes = activity_list(&w.act_order, &w.act_drafts);
                let request = gd::Request { expected_revision: w.all.revision, lists };
                let preview = gd::preview(store, &request)?;
                Ok(Some(Review::Lists(request, preview)))
            }
            kind => {
                let mut lists = w.all.clone();
                Row::into_all(&w.rows, &mut lists, kind)?;
                if lists == w.all {
                    return Ok(None);
                }
                let request = gd::Request { expected_revision: w.all.revision, lists };
                let preview = gd::preview(store, &request)?;
                Ok(Some(Review::Lists(request, preview)))
            }
        }
    }

    /// Commits exactly the reviewed Preview; for Resource Codes, featwin's resource code types the enterprise
    /// dictionary now holds then leave the global dictionaries (through their own Preview and Commit).
    fn commit_workspace_lists(&mut self, w: &GlobalDictionaryWindow, review: Review) -> Result<String, String> {
        let store = self.store.as_mut().ok_or("No workspace is open.")?;
        let title = w.kind.title();
        match review {
            Review::Lists(request, preview) => {
                let saved = gd::commit(store, PreviewCommit { request, preview_sha256: preview.preview_sha256 })?;
                self.workspace_lists_cache = None;
                // The open projects apply the workspace's step templates.
                self.share_workspace_step_templates(&saved.step_templates);
                Ok(format!("{title} saved in the workspace."))
            }
            Review::Codes(request, preview) => {
                let saved = enterprise::commit(store, PreviewCommit { request, preview_sha256: preview.preview_sha256 })?;
                if w.legacy == 0 {
                    return Ok(format!("{title} saved in the enterprise code dictionary."));
                }
                let mut lists = store.global_dictionaries()?;
                let held = |id: &str| saved.types.iter().any(|t| t.subject == Subject::Resource && t.id.eq_ignore_ascii_case(id));
                let before = lists.resource_codes.len();
                lists.resource_codes.retain(|t| !held(t.id.as_str()));
                let moved = before - lists.resource_codes.len();
                if moved > 0 {
                    let request = gd::Request { expected_revision: lists.revision, lists };
                    let preview = gd::preview(store, &request)?;
                    gd::commit(store, PreviewCommit { request, preview_sha256: preview.preview_sha256 })?;
                }
                Ok(format!("{title} saved in the enterprise code dictionary; {moved} earlier resource code types are now kept there."))
            }
        }
    }

    /// applied from the session). A shared project's server keeps its own, so a shared session is left alone.
    pub(crate) fn share_workspace_step_templates(&mut self, templates: &[GlobalTemplate]) {
        if self.lan.active() {
            return;
        }
        for session in self.session.iter_mut().chain(self.open_projects.other.values_mut()) {
            session.set_workspace_step_templates(templates.to_vec());
        }
    }
}

/// The standard code window over the enterprise code dictionary's draft (screenblk): each edit changes the draft; Close lists
/// the changes for review. True when Close was pressed.
fn codes_pane(ui: &mut egui::Ui, w: &mut GlobalDictionaryWindow, subject: Subject) -> bool {
    if w.legacy > 0 {
        ui.weak(trs(format!(
            "{} resource code types saved by an earlier SAM build are listed; Close and Confirm save them into the enterprise code dictionary.",
            w.legacy
)));
    }
    let types: Vec<CodeType> = w.code_types.iter().filter(|t| t.subject == subject).cloned().collect();
    let shown = crate::code_window::show(ui, &mut w.code_ui, subject, &types, &[], "dlg-dictionaries");
    for edit in shown.edits {
        if let Err(e) = crate::code_window::apply_to(&mut w.code_types, subject, edit) {
            w.message = Some(e);
        }
    }
    if let Some(m) = &w.message {
        ui.colored_label(crate::theme::CRITICAL, told(m));
    }
    shown.close
}

/// The rows' parent (a cost account's parent ID), None at the top.
fn parent_of(r: &Row) -> Option<&str> {
    Some(r.extra.trim()).filter(|p| !p.is_empty())
}

/// Row `at` and every row under it.
fn account_branch(rows: &[Row], at: usize) -> Vec<usize> {
    let mut out = vec![at];
    let mut i = 0;
    while i < out.len() {
        let id = rows[out[i]].id.trim().to_owned();
        for (n, r) in rows.iter().enumerate() {
            if parent_of(r) == Some(id.as_str()) && !out.contains(&n) {
                out.push(n);
            }
        }
        i += 1;
    }
    out
}

/// A cost account ID not yet in the rows: `stem` followed by the first free number.
fn free_account_id(rows: &[Row], stem: &str) -> String {
    (1..).map(|n| format!("{stem}{n}")).find(|c| !rows.iter().any(|r| r.id.trim().eq_ignore_ascii_case(c))).unwrap_or_default()
}

/// The standard Cost Accounts window over the workspace's accounts:
/// "Display: Current Project's Cost Account" over the account tree (Cost Account ID, Cost Account Name); the button
/// column Close, Add, Del. / Merge, Cut, Copy, Paste, the four arrows and Help; under the tree the selected account's
/// Cost Account ID and Cost Account Name, then its notes with Modify, Print and Copy. Add first shows the standard filter
/// notice, Del. / Merge the standard question. True when Close was pressed.
fn cost_accounts_pane(
    ui: &mut egui::Ui,
    w: &mut GlobalDictionaryWindow,
    print_page: &mut Option<(&'static str, String)>,
    print_note: &mut Option<(&'static str, &'static str, String)>,
    workspace: &std::path::Path,
) -> bool {
    use crate::compat_dictionary::{Answer, DisplayAct};
    let tree = w.rows.iter().any(|r| parent_of(r).is_some());
    let act = crate::compat_dictionary::display_menu(ui, "ws-cost-accounts", "Display: Current Project's Cost Account", &crate::compat_dictionary::cost_account_items("Cost Accounts Details", tree));
    let order = crate::compat_dictionary::tree_order(&w.rows, |r| r.id.as_str(), parent_of);
    match act {
        Some(DisplayAct::ExpandAll) => w.collapsed.clear(),
        Some(DisplayAct::CollapseAll) => w.collapsed = w.rows.iter().filter_map(|r| parent_of(r).map(str::to_owned)).collect(),
        Some(DisplayAct::TableFont) => w.table = Some(crate::table_style::Editor::new("cost-accounts", crate::table_style::look(ui.ctx(), workspace, "cost-accounts"))),
        Some(DisplayAct::Print) => {
            let table: Vec<Vec<String>> = order
.iter()
.map(|&(depth, i)| vec![format!("{}{}", "    ".repeat(depth), w.rows[i].id), w.rows[i].name.clone(), crate::html_notes::plain(&w.rows[i].detail)])
.collect();
            *print_page = Some(("cost-accounts", crate::compat_dictionary::print_html("Cost Accounts", &["Cost Account ID", "Cost Account Name", "Description"], &table)));
        }
        _ => {}
    }
    if w.selected >= w.rows.len() {
        w.selected = order.first().map_or(0, |&(_, i)| i);
    }
    let look = crate::table_style::look(ui.ctx(), workspace, "cost-accounts");
    if let Some(editor) = w.table.as_mut()
        && let Some(result) = crate::table_style::show(ui.ctx(), workspace, editor)
    {
        w.table = None;
        if let Err(e) = result {
            w.message = Some(e);
        }
    }
    let chosen = (w.selected < w.rows.len()).then_some(w.selected);
    let (mut close, mut add, mut delete, mut cut, mut copy, mut paste) = (false, false, false, false, false, false);
    let (mut left, mut right, mut up, mut down) = (false, false, false, false);
    let siblings = |rows: &[Row], i: usize| -> Vec<usize> { (0..rows.len()).filter(|&n| parent_of(&rows[n]) == parent_of(&rows[i])).collect() };
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 413.);
            let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(401., 163.));
                crate::kit::row(ui, |ui| {
                    crate::theme::left_cell(ui, [180., 18.], egui::Label::new(egui::RichText::new(tr("Cost Account ID")).family(crate::theme::semibold_family())));
                    ui.label(egui::RichText::new(tr("Cost Account Name")).family(crate::theme::semibold_family()));
                });
                egui::ScrollArea::vertical().id_salt("ws-cost-accounts-tree").max_height(150.).show(ui, |ui| {
                    let mut hide_below: Option<usize> = None;
                    for &(depth, i) in &order {
                        if let Some(d) = hide_below {
                            if depth > d {
                                continue;
                            }
                            hide_below = None;
                        }
                        let id = w.rows[i].id.clone();
                        if w.collapsed.contains(&id) {
                            hide_below = Some(depth);
                        }
                        let has_kids = w.rows.iter().any(|r| parent_of(r) == Some(id.as_str()));
                        let row = crate::file_grid::columns_row(ui, chosen == Some(i), &id, |ui| {
                            ui.add_space(14. * depth as f32);
                            if has_kids {
                                let shut = w.collapsed.contains(&id);
                                if crate::theme::tree_toggle(ui, shut).accessible_name(format!("{} {id}", if shut { "Expand" } else { "Collapse" })).clicked() {
                                    if shut {
                                        w.collapsed.remove(&id);
                                    } else {
                                        w.collapsed.insert(id.clone());
                                    }
                                }
                            }
                            let shown = if id.is_empty() { "(new)".to_owned() } else { id.clone() };
                            crate::theme::left_cell(ui, [(170. - 14. * depth as f32).max(60.), look.row_height_points()], egui::Label::new(crate::table_style::text(&look, &shown)).selectable(false).truncate());
                            ui.label(crate::table_style::text(&look, &w.rows[i].name));
                        });
                        if row.clicked() {
                            w.selected = i;
                        }
                    }
                });
            });
            crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Cost Accounts");
        });
        ui.vertical(|ui| {
            let size = egui::vec2(108., 25.);
            close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
            add = crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked();
            delete = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Del. / Merge").min_size(size)).clicked();
            let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "ws-cost-accounts");
            cut = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Cut").min_size(size)).clicked();
            copy = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Copy").min_size(size)).clicked();
            paste = crate::dialogs::side_button(ui, kept.is_some(), crate::kit::cmd("Paste").min_size(size)).clicked();
            ui.add_space(crate::layout::SP_XS);
            let (can_left, can_right, can_up, can_down) = match chosen {
                Some(i) => {
                    let sib = siblings(&w.rows, i);
                    let at = sib.iter().position(|&n| n == i).unwrap_or(0);
                    (parent_of(&w.rows[i]).is_some(), at > 0, at > 0, at + 1 < sib.len())
                }
                None => (false, false, false, false),
            };
            let pressed = crate::list_dialog::move_buttons(ui, crate::compat_dictionary::TreeArrows { left: can_left, right: can_right, up: can_up, down: can_down });
            (left, up, down, right) = (pressed.left, pressed.up, pressed.down, pressed.right);
            ui.add_space(crate::layout::SP_XS);
            crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
        });
    });
    // The selected account under the tree: Cost Account ID and Cost Account Name over
    // their boxes, then the Cost Account Description with Modify, Print and Copy.
    if crate::compat_dictionary::details_shown(ui.ctx(), "ws-cost-accounts") {
        crate::kit::beside(ui, |ui| match chosen {
            Some(i) => {
                let before = w.rows[i].id.clone();
                ui.vertical(|ui| {
                    let l = ui.label(tr("Cost Account ID"));
                    if ui.add(egui::TextEdit::singleline(&mut w.rows[i].id).desired_width(crate::layout::W_SHORT)).labelled_by(l.id).changed() {
                        // The accounts under it follow its new ID.
                        let now = w.rows[i].id.clone();
                        for r in w.rows.iter_mut() {
                            if r.extra.trim() == before.trim() && !before.trim().is_empty() {
                                r.extra = now.clone();
                            }
                        }
                    }
                });
                ui.vertical(|ui| {
                    let l = ui.label(tr("Cost Account Name"));
                    ui.add(egui::TextEdit::singleline(&mut w.rows[i].name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                });
            }
            None => {
                ui.vertical(|ui| {
                    let l = ui.label(tr("Cost Account ID"));
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::layout::W_SHORT)).labelled_by(l.id);
                });
                ui.vertical(|ui| {
                    let l = ui.label(tr("Cost Account Name"));
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                });
            }
        });
        ui.label(tr("Cost Account Description"));
        let note = chosen.map(|i| w.rows[i].detail.clone()).unwrap_or_default();
        crate::html_notes::show_note(ui, "ws-cost-accounts", &note, egui::vec2(389., 114.));
        match crate::html_notes::buttons(ui, chosen.is_some() && w.notes.is_none(), !note.trim().is_empty()) {
            Some(crate::html_notes::Act::Modify) => w.notes = Some(crate::html_notes::editor(&note)),
            Some(crate::html_notes::Act::Print) => *print_note = Some(("cost-account-notes", "Cost Account", note.clone())),
            Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
            None => {}
        }
    }
    crate::dialog_help::topic_text(ui, "dlg-dictionaries");
    if let Some(editor) = w.notes.as_mut() {
        match crate::html_notes::show_editor(ui.ctx(), "ws-cost-accounts", editor) {
            Some(crate::html_notes::Done::Keep(html)) => {
                if let Some(i) = chosen {
                    w.rows[i].detail = html;
                }
                w.notes = None;
            }
            Some(crate::html_notes::Done::Cancel) => w.notes = None,
            None => {}
        }
    }
    if let Some(i) = chosen {
        let sib = siblings(&w.rows, i);
        let at = sib.iter().position(|&n| n == i).unwrap_or(0);
        if left {
            // Out one level: under the parent's own parent.
            let parent = parent_of(&w.rows[i]).map(str::to_owned);
            w.rows[i].extra = parent.and_then(|p| w.rows.iter().find(|r| r.id.trim() == p).map(|r| r.extra.clone())).unwrap_or_default();
        } else if right && at > 0 {
            // In one level: under the account above it at the same level.
            w.rows[i].extra = w.rows[sib[at - 1]].id.trim().to_owned();
        } else if up && at > 0 {
            w.rows.swap(i, sib[at - 1]);
            w.selected = sib[at - 1];
        } else if down && at + 1 < sib.len() {
            w.rows.swap(i, sib[at + 1]);
            w.selected = sib[at + 1];
        }
        if copy || cut {
            crate::dictionary_clipboard::keep(ui.ctx(), "ws-cost-accounts", (w.rows[i].name.clone(), w.rows[i].detail.clone()));
        }
        if cut {
            let mut branch = account_branch(&w.rows, i);
            branch.sort_unstable_by(|a, b| b.cmp(a));
            for n in branch {
                w.rows.remove(n);
            }
            w.selected = 0;
        }
    }
    if paste && let Some((name, detail)) = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "ws-cost-accounts") {
        let parent = chosen.map(|i| w.rows[i].extra.clone()).unwrap_or_default();
        let id = free_account_id(&w.rows, "CA");
        w.rows.push(Row { id, name, detail, extra: parent, ..Row::default() });
        w.selected = w.rows.len() - 1;
    }
    if add {
        if w.filter_notice_done {
            let id = free_account_id(&w.rows, "CA");
            let parent = chosen.map(|i| w.rows[i].extra.clone()).unwrap_or_default();
            w.rows.push(Row { id, name: "New Cost Account".into(), extra: parent, ..Row::default() });
            w.selected = w.rows.len() - 1;
        } else {
            w.notice = Some(AccountNotice::Add);
        }
    }
    if delete {
        w.notice = Some(AccountNotice::Delete);
    }
    match w.notice {
        Some(AccountNotice::Add) => match crate::compat_dictionary::message_box(ui.ctx(), "ws-cost-accounts", "Information", "In order to add a cost account, the filter will be changed to display all cost accounts.", &[Answer::Ok, Answer::Cancel]) {
            Some(Answer::Ok) => {
                w.notice = None;
                w.filter_notice_done = true;
                let id = free_account_id(&w.rows, "CA");
                let parent = chosen.map(|i| w.rows[i].extra.clone()).unwrap_or_default();
                w.rows.push(Row { id, name: "New Cost Account".into(), extra: parent, ..Row::default() });
                w.selected = w.rows.len() - 1;
            }
            Some(_) => w.notice = None,
            None => {}
        },
        Some(AccountNotice::Delete) => match crate::compat_dictionary::message_box(ui.ctx(), "ws-cost-accounts", "SAM Scheduler", "Are you sure you want to delete the selected cost account(s)?  This cannot be undone.", &[Answer::Yes, Answer::No, Answer::Cancel]) {
            Some(Answer::Yes) => {
                w.notice = None;
                if let Some(i) = chosen {
                    let mut branch = account_branch(&w.rows, i);
                    branch.sort_unstable_by(|a, b| b.cmp(a));
                    for n in branch {
                        w.rows.remove(n);
                    }
                    w.selected = 0;
                }
            }
            Some(_) => w.notice = None,
            None => {}
        },
        None => {}
    }
    if let Some(m) = &w.message {
        ui.colored_label(crate::theme::CRITICAL, told(m));
    }
    close
}

/// The first ID `stem<n>` that `taken` does not hold.
fn free_id(stem: &str, taken: impl Fn(&str) -> bool) -> String {
    (1..).map(|n| format!("{stem}{n}")).find(|c| !taken(c)).unwrap_or_default()
}

/// Add, Delete, Shift up, Shift down and Help beside it; under it the chosen template's steps (Step Name, Step Weight)
/// with their own Add and Delete and the two arrows, and beside them the chosen step's description with Modify (the standard
/// HTML editor), Print and Copy. Rows are edited in place, as edits its grids; Close lists the changes for review.
/// True when Close was pressed.
pub(crate) fn templates_pane(
    ui: &mut egui::Ui,
    lists: &mut TemplateLists,
    message: Option<&str>,
    print_page: &mut Option<(&'static str, String)>,
    print_note: &mut Option<(&'static str, &'static str, String)>,
) -> bool {
    use crate::compat_dictionary::DisplayAct;
    if lists.template_at.is_some_and(|i| i >= lists.templates.len()) || (lists.template_at.is_none() && !lists.templates.is_empty()) {
        // The standard behaviour keeps a row chosen: the first one when the chosen row is gone.
        lists.template_at = (!lists.templates.is_empty()).then_some(0);
        lists.step_at = None;
    }
    let steps_len = lists.template_at.map_or(0, |i| lists.templates[i].steps.len());
    if lists.step_at.is_some_and(|s| s >= steps_len) || (lists.step_at.is_none() && steps_len > 0) {
        lists.step_at = (steps_len > 0).then_some(0);
        lists.step_notes = None;
    }
    let size = egui::vec2(108., 25.);
    let (mut close, mut add, mut delete, mut up, mut down) = (false, false, false, false, false);
    let act = crate::compat_dictionary::display_menu(ui, "ws-step-templates", "Display: Activity Step Templates", &crate::compat_dictionary::list_items(None));
    if act == Some(DisplayAct::Print) {
        let rows: Vec<Vec<String>> = lists
.templates
.iter()
.flat_map(|t| {
                std::iter::once(vec![t.name.clone(), t.steps.len().to_string(), String::new()])
.chain(t.steps.iter().map(|s| vec![format!("    {}", s.name), String::new(), s.weight.to_string()]))
            })
.collect();
        *print_page = Some(("step-templates", crate::compat_dictionary::print_html("Activity Step Templates", &["Step Template Name", "Step Count", "Step Weight"], &rows)));
    }
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 490.);
            let mut picked: Option<usize> = None;
            crate::list_dialog::caption(ui, "Step templates");
            let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(478., 165.));
                egui::ScrollArea::vertical().id_salt("ws-step-templates-grid").max_height(165.).show(ui, |ui| {
                    let _rows = crate::kit::ListRows::begin(ui);
                    crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("ws-step-templates-rows").num_columns(2).striped(true).min_col_width(80.).show(ui, |ui| {
                        crate::theme::strong(ui, tr("Step Template Name"));
                        crate::theme::strong(ui, tr("Step Count"));
                        ui.end_row();
                        if lists.templates.is_empty() {
                            ui.label(egui::RichText::new(tr("No step templates yet. Choose Add to create one.")).color(crate::theme::SECONDARY));
                            ui.end_row();
                        }
                        for (i, t) in lists.templates.iter_mut().enumerate() {
                            if lists.template_at == Some(i) {
                                ui.add(egui::TextEdit::singleline(&mut t.name).cell_width(crate::kit::within(ui, 320.))).accessible_name(tr("Step Template Name"));
                            } else if ui.selectable_label(false, &t.name).clicked() {
                                picked = Some(i);
                            }
                            ui.label(t.steps.len().to_string());
                            ui.end_row();
                        }
                    }));
                });
            });
            crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Activity Step Templates");
            if let Some(i) = picked {
                lists.template_at = Some(i);
                lists.step_at = None;
                lists.step_notes = None;
            }
        });
        ui.vertical(|ui| {
            let chosen = lists.template_at;
            close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
            add = crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked();
            delete = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Delete").min_size(size)).clicked();
            up = crate::dialogs::side_button(ui, chosen.is_some_and(|i| i > 0), crate::kit::cmd("Shift up").min_size(size)).clicked();
            down = crate::dialogs::side_button(ui, chosen.is_some_and(|i| i + 1 < lists.templates.len()), crate::kit::cmd("Shift down").min_size(size)).clicked();
            crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
        });
    });
    ui.add_space(crate::layout::SP_SM);
    let (mut step_add, mut step_delete, mut step_up, mut step_down) = (false, false, false, false);
    let mut note_act: Option<crate::html_notes::Act> = None;
    let ti = lists.template_at;
    let note = match (ti, lists.step_at) {
        (Some(t), Some(s)) => lists.templates[t].steps[s].description.clone(),
        _ => String::new(),
    };
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 292.);
            let mut picked: Option<usize> = None;
            crate::list_dialog::caption(ui, "Steps of the chosen template");
            let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(280., 155.));
                egui::ScrollArea::vertical().id_salt("ws-template-steps-grid").max_height(155.).show(ui, |ui| {
                    let _rows = crate::kit::ListRows::begin(ui);
                    crate::kit::with_heading_band(ui, |ui| crate::layout::table_grid("ws-template-steps-rows").num_columns(2).striped(true).min_col_width(70.).show(ui, |ui| {
                        crate::theme::strong(ui, tr("Step Name"));
                        crate::theme::strong(ui, tr("Step Weight"));
                        ui.end_row();
                        if ti.is_none() || lists.templates[ti.unwrap_or(0)].steps.is_empty() {
                            ui.label(egui::RichText::new(if ti.is_none() { tr("Choose a template to see its steps.") } else { tr("This template has no steps yet.") }).color(crate::theme::SECONDARY));
                            ui.end_row();
                        }
                        if let Some(t) = ti {
                            for (n, s) in lists.templates[t].steps.iter_mut().enumerate() {
                                if lists.step_at == Some(n) {
                                    ui.add(egui::TextEdit::singleline(&mut s.name).cell_width(170.)).accessible_name(tr("Step Name"));
                                    ui.add(egui::DragValue::new(&mut s.weight).range(0..=1_000_000)).accessible_name(tr("Step Weight"));
                                } else {
                                    if ui.selectable_label(false, &s.name).clicked() {
                                        picked = Some(n);
                                    }
                                    ui.label(s.weight.to_string());
                                }
                                ui.end_row();
                            }
                        }
                    }));
                });
            });
            crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Steps");
            if let Some(n) = picked {
                lists.step_at = Some(n);
                lists.step_notes = None;
            }
            let step = lists.step_at;
            let count = ti.map_or(0, |t| lists.templates[t].steps.len());
            crate::kit::row(ui, |ui| {
                let small = egui::vec2(84., 21.);
                step_add = crate::dialogs::side_button(ui, ti.is_some(), crate::kit::cmd("Add").min_size(small)).clicked();
                step_delete = crate::dialogs::side_button(ui, step.is_some(), crate::kit::cmd("Delete").min_size(small)).clicked();
                ui.add_space(crate::layout::SP_XS);
                let arrow = egui::vec2(29., 21.);
                let _ = arrow;
                step_up = ui.add_enabled(step.is_some_and(|s| s > 0), egui::Button::new((crate::icons::atom(crate::icons::IconId::MoveUp, 14.), tr("Move Up"))).min_size(egui::vec2(96., 21.))).on_hover_text(tr("Move the step up")).clicked();
                step_down = ui.add_enabled(step.is_some_and(|s| s + 1 < count), egui::Button::new((crate::icons::atom(crate::icons::IconId::MoveDown, 14.), tr("Move Down"))).min_size(egui::vec2(96., 21.))).on_hover_text(tr("Move the step down")).clicked();
            });
        });
        ui.vertical(|ui| {
            crate::list_dialog::caption(ui, "Step description");
            crate::html_notes::show_note(ui, "ws-step-notes", &note, egui::vec2(264., 150.));
            note_act = crate::html_notes::buttons(ui, lists.step_at.is_some() && lists.step_notes.is_none(), !note.trim().is_empty());
        });
    });
    crate::dialog_help::topic_text(ui, "dlg-dictionaries");
    match note_act {
        Some(crate::html_notes::Act::Modify) => lists.step_notes = Some(crate::html_notes::editor(&note)),
        Some(crate::html_notes::Act::Print) => *print_note = Some(("step-notes", "Step", note.clone())),
        Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
        None => {}
    }
    if let Some(editor) = lists.step_notes.as_mut() {
        match crate::html_notes::show_editor(ui.ctx(), "ws-step-notes", editor) {
            Some(crate::html_notes::Done::Keep(html)) => {
                if let (Some(t), Some(s)) = (lists.template_at, lists.step_at) {
                    lists.templates[t].steps[s].description = html;
                }
                lists.step_notes = None;
            }
            Some(crate::html_notes::Done::Cancel) => lists.step_notes = None,
            None => {}
        }
    }
    // The templates' buttons.
    if let Some(i) = lists.template_at {
        if up && i > 0 {
            lists.templates.swap(i, i - 1);
            lists.template_at = Some(i - 1);
        } else if down && i + 1 < lists.templates.len() {
            lists.templates.swap(i, i + 1);
            lists.template_at = Some(i + 1);
        } else if delete {
            lists.templates.remove(i);
            lists.template_at = None;
            lists.step_at = None;
            lists.step_notes = None;
        }
    }
    if add {
        let id = free_id("TMPL", |c| lists.templates.iter().any(|t| t.id.eq_ignore_ascii_case(c)));
        lists.templates.push(GlobalTemplate { id, name: "New Step Template".into(), steps: vec![] });
        lists.template_at = Some(lists.templates.len() - 1);
        lists.step_at = None;
        lists.step_notes = None;
    }
    // The steps' buttons.
    if let Some(t) = lists.template_at.filter(|t| *t < lists.templates.len()) {
        let steps = &mut lists.templates[t].steps;
        if let Some(s) = lists.step_at.filter(|s| *s < steps.len()) {
            if step_up && s > 0 {
                steps.swap(s, s - 1);
                lists.step_at = Some(s - 1);
            } else if step_down && s + 1 < steps.len() {
                steps.swap(s, s + 1);
                lists.step_at = Some(s + 1);
            } else if step_delete {
                steps.remove(s);
                lists.step_at = None;
                lists.step_notes = None;
            }
        }
        if step_add {
            let id = free_id("S", |c| steps.iter().any(|s| s.id.eq_ignore_ascii_case(c)));
            steps.push(TemplateStep { id, name: "New Step".into(), weight: 1, description: String::new() });
            lists.step_at = Some(steps.len() - 1);
            lists.step_notes = None;
        }
    }
    if let Some(m) = message {
        ui.colored_label(crate::theme::CRITICAL, told(m));
    }
    close
}

/// Project / Resource / Role Codes) over the chosen scope's code types: the code type drop-down and Modify... ("Activity
/// Code Definitions - Global"), "Display: Current Project's Values" over Code Value, Description and Color, and Close,
/// Add, Delete, Cut, Copy, Paste, the four arrows and Help. Each edit changes the scope's draft; Close lists the changes
/// for review. With a project open, SAM's Copy to Project sits in the Display: menu. True when Close was pressed.
fn activity_codes_pane(ui: &mut egui::Ui, w: &mut GlobalDictionaryWindow, project_open: bool, to_project: &mut bool, copy: &mut bool) -> bool {
    *to_project = scope_choice(ui, w, project_open);
    let scope = w.filter.clone();
    let types = w.act_drafts.get(&scope).cloned().unwrap_or_default();
    let word = if scope.is_empty() { "Global" } else { "EPS" };
    let extras: &[&str] = if project_open { &["Copy to Project"] } else { &[] };
    let shown = crate::code_window::show_for(ui, &mut w.code_ui, crate::code_window::Of::Activity(word), &types, extras, "dlg-dictionaries");
    if !shown.edits.is_empty() {
        let list = w.act_drafts.entry(scope).or_default();
        for edit in shown.edits {
            if let Err(e) = crate::code_window::apply_to(list, ACTIVITY_DRAFT, edit) {
                w.message = Some(e);
            }
        }
    }
    *copy = shown.extra == Some(0);
    if let Some(m) = &w.message {
        ui.colored_label(crate::theme::CRITICAL, told(m));
    }
    shown.close
}

/// The data types a user defined field takes: the stored word and the reference's caption.
const DATA_TYPES: &[(&str, &str)] = &[
    ("text", "Text"),
    ("start_date", "Start Date"),
    ("finish_date", "Finish Date"),
    ("cost", "Cost"),
    ("indicator", "Indicator"),
    ("integer", "Integer"),
    ("number", "Number"),
];

/// A stored data type word in the reference's words.
fn data_type_label(value: &str) -> String {
    DATA_TYPES.iter().find(|(v, _)| *v == value.trim()).map_or_else(|| value.to_owned(), |(_, l)| (*l).to_owned())
}

/// The list panel's columns of a list window (the reference's: Shift Name; Curve Name; Title and Data Type).
fn list_cols(kind: Kind) -> Vec<crate::kit::Col<'static>> {
    use crate::kit::Col;
    match kind {
        Kind::Shifts => vec![Col::new("Shift Name", 260.)],
        Kind::Curves => vec![Col::new("Curve Name", 260.)],
        Kind::Fields => vec![Col::new("Title", 200.), Col::new("Data Type", 120.)],
        _ => vec![Col::new("ID", 110.), Col::new("Name", 200.)],
    }
}

/// The icon of a list window's rows.
fn list_icon(kind: Kind) -> Option<crate::icons::IconId> {
    use crate::icons::IconId;
    Some(match kind {
        Kind::Shifts => IconId::Shifts,
        Kind::Curves => IconId::Curves,
        Kind::Fields => IconId::Udf,
        _ => return None,
    })
}

/// A row's cells in its list window: the name (the ID while the name is blank), and a field's data type.
fn row_cells(kind: Kind, r: &Row) -> Vec<String> {
    let name = if !r.name.trim().is_empty() {
        r.name.clone()
    } else if !r.id.trim().is_empty() {
        r.id.clone()
    } else {
        "(new)".into()
    };
    match kind {
        Kind::Fields => vec![name, data_type_label(&r.extra)],
        _ => vec![name],
    }
}

/// Activity Codes: The standard Global and EPS scope radios (with the EPS node), and Project when a project is open (true when
/// picked: the project's own codes open in its dialog); User Defined Fields: the subject area.
fn scope_choice(ui: &mut egui::Ui, w: &mut GlobalDictionaryWindow, project_open: bool) -> bool {
    let mut to_project = false;
    match w.kind {
        Kind::ActivityCodes => {
            crate::kit::row(ui, |ui| {
                if ui.radio(w.filter.is_empty(), tr("Global")).clicked() {
                    w.filter.clear();
                }
                // The standard behaviour offers EPS whenever the window opens; EPS codes belong to an EPS node, so with none in the
                // workspace the choice says where to add one.
                let first = w.eps.first().map(|(id, _)| id.clone());
                if ui.radio(!w.filter.is_empty(), tr("EPS")).clicked() && w.filter.is_empty() {
                    match first {
                        Some(id) => w.filter = id,
                        None => w.message = Some("Add an EPS node in Enterprise > Enterprise Project Structure first.".into()),
                    }
                }
                to_project = ui
.add_enabled(project_open, egui::RadioButton::new(false, tr("Project")))
.on_disabled_hover_text(tr("Open a project to see its own codes."))
.clicked();
                if !w.filter.is_empty() {
                    let label = ui.label(tr("EPS node"));
                    let shown = w.eps.iter().find(|(id, _)| *id == w.filter).map_or_else(|| w.filter.clone(), |(id, name)| format!("{id} · {name}"));
                    egui::ComboBox::from_id_salt("global-dictionary-eps")
.selected_text(word(shown))
.show_ui(ui, |ui| {
                            for (id, name) in &w.eps {
                                ui.selectable_value(&mut w.filter, id.clone(), format!("{id} · {name}"));
                            }
                        })
.response
.labelled_by(label.id);
                }
            });
        }
        Kind::Fields => {
            crate::kit::row(ui, |ui| {
                let label = ui.label(tr("Subject area"));
                egui::ComboBox::from_id_salt("global-dictionary-area")
.selected_text(word(w.filter.clone()))
.show_ui(ui, |ui| {
                        ui.selectable_value(&mut w.filter, ACTIVITIES.to_owned(), told(ACTIVITIES));
                        for subject in subject_udf::Subject::ALL {
                            ui.selectable_value(&mut w.filter, subject.area().to_owned(), word(subject.area()));
                        }
                    })
.response
.labelled_by(label.id);
            });
        }
        _ => {}
    }
    to_project
}

/// A role row's parent role ID (kept in `detail`), when it has one.
fn role_parent(r: &Row) -> Option<&str> {
    let parent = r.detail.trim();
    (!parent.is_empty()).then_some(parent)
}

/// The row at `at` and every row under it.
fn role_branch(rows: &[Row], at: usize) -> Vec<usize> {
    let mut out = vec![at];
    let mut i = 0;
    while i < out.len() {
        let id = rows[out[i]].id.trim().to_owned();
        for (n, r) in rows.iter().enumerate() {
            if role_parent(r) == Some(id.as_str()) && !out.contains(&n) {
                out.push(n);
            }
        }
        i += 1;
    }
    out
}

/// The standard Roles window over the workspace's roles: "Display: Current
/// Project's Roles" over the role tree (Role ID, Role Name); the button column Close, Add, Del. / Merge, Cut, Copy, Paste,
/// the four arrows and Help; under the tree the General tab: Role ID and Role Name, then the role's Responsibilities
/// note with Modify, Print and Copy. True when Close was pressed.
fn roles_pane(ui: &mut egui::Ui, w: &mut GlobalDictionaryWindow, print_roles: &mut Option<String>, print_note: &mut Option<(&'static str, &'static str, String)>) -> bool {
    use crate::compat_dictionary::DisplayAct;
    let act = crate::compat_dictionary::display_menu(ui, "ws-roles", "Display: Current Project's Roles", &crate::compat_dictionary::tree_items("Role Details"));
    let order = crate::compat_dictionary::tree_order(&w.rows, |r| r.id.as_str(), role_parent);
    match act {
        Some(DisplayAct::ExpandAll) => w.collapsed.clear(),
        Some(DisplayAct::CollapseAll) => w.collapsed = w.rows.iter().filter_map(|r| role_parent(r).map(str::to_owned)).collect(),
        Some(DisplayAct::Print) => {
            let table: Vec<Vec<String>> = order
.iter()
.map(|&(depth, i)| vec![format!("{}{}", "    ".repeat(depth), w.rows[i].id), w.rows[i].name.clone()])
.collect();
            *print_roles = Some(crate::compat_dictionary::print_html("Roles", &["Role ID", "Role Name"], &table));
        }
        _ => {}
    }
    if w.selected >= w.rows.len() {
        w.selected = order.first().map_or(0, |&(_, i)| i);
    }
    let chosen = (w.selected < w.rows.len()).then_some(w.selected);
    let (mut close, mut add, mut delete, mut cut, mut copy, mut paste) = (false, false, false, false, false, false);
    let (mut left, mut right, mut up, mut down) = (false, false, false, false);
    let siblings = |rows: &[Row], i: usize| -> Vec<usize> { (0..rows.len()).filter(|&n| role_parent(&rows[n]) == role_parent(&rows[i])).collect() };
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 413.);
            let frame = crate::layout::group_frame(ui).show(ui, |ui| {
                crate::kit::set_min_size(ui, egui::vec2(401., 163.));
                crate::kit::row(ui, |ui| {
                    crate::theme::left_cell(ui, [180., 18.], egui::Label::new(egui::RichText::new(tr("Role ID")).family(crate::theme::semibold_family())));
                    ui.label(egui::RichText::new(tr("Role Name")).family(crate::theme::semibold_family()));
                });
                egui::ScrollArea::vertical().id_salt("ws-roles-tree").max_height(150.).show(ui, |ui| {
                    let mut hide_below: Option<usize> = None;
                    for &(depth, i) in &order {
                        if let Some(d) = hide_below {
                            if depth > d {
                                continue;
                            }
                            hide_below = None;
                        }
                        let id = w.rows[i].id.clone();
                        if w.collapsed.contains(&id) {
                            hide_below = Some(depth);
                        }
                        let has_kids = w.rows.iter().any(|r| role_parent(r) == Some(id.as_str()));
                        let row = crate::file_grid::columns_row(ui, chosen == Some(i), &id, |ui| {
                            ui.add_space(14. * depth as f32);
                            if has_kids {
                                let shut = w.collapsed.contains(&id);
                                if crate::theme::tree_toggle(ui, shut).accessible_name(format!("{} {id}", if shut { "Expand" } else { "Collapse" })).clicked() {
                                    if shut {
                                        w.collapsed.remove(&id);
                                    } else {
                                        w.collapsed.insert(id.clone());
                                    }
                                }
                            }
                            let shown = if id.is_empty() { "(new)".to_owned() } else { id.clone() };
                            crate::theme::left_cell(ui, [(170. - 14. * depth as f32).max(60.), 18.], egui::Label::new(shown).selectable(false).truncate());
                            ui.label(&w.rows[i].name);
                        });
                        if row.clicked() {
                            w.selected = i;
                        }
                    }
                });
            });
            crate::compat_dictionary::mark_grid(ui, frame.response.rect, "Roles");
        });
        ui.vertical(|ui| {
            let size = egui::vec2(108., 25.);
            close = crate::dialogs::side_button(ui, true, crate::kit::cmd("Close").min_size(size)).clicked();
            add = crate::dialogs::side_button(ui, true, crate::kit::cmd("Add").min_size(size)).clicked();
            delete = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Del. / Merge").min_size(size)).clicked();
            let kept = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "ws-roles");
            cut = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Cut").min_size(size)).clicked();
            copy = crate::dialogs::side_button(ui, chosen.is_some(), crate::kit::cmd("Copy").min_size(size)).clicked();
            paste = crate::dialogs::side_button(ui, kept.is_some(), crate::kit::cmd("Paste").min_size(size)).clicked();
            ui.add_space(crate::layout::SP_XS);
            let (can_left, can_right, can_up, can_down) = match chosen {
                Some(i) => {
                    let sib = siblings(&w.rows, i);
                    let at = sib.iter().position(|&n| n == i).unwrap_or(0);
                    (role_parent(&w.rows[i]).is_some(), at > 0, at > 0, at + 1 < sib.len())
                }
                None => (false, false, false, false),
            };
            let pressed = crate::list_dialog::move_buttons(ui, crate::compat_dictionary::TreeArrows { left: can_left, right: can_right, up: can_up, down: can_down });
            (left, up, down, right) = (pressed.left, pressed.up, pressed.down, pressed.right);
            ui.add_space(crate::layout::SP_XS);
            crate::dialog_help::column_button(ui, "dlg-dictionaries", size);
        });
    });
    // The selected role's General tab under the tree (the standard details): Role ID and Role Name over their boxes, then the
    // Responsibilities note with Modify, Print and Copy. With no role selected the boxes are empty and greyed.
    if crate::compat_dictionary::details_shown(ui.ctx(), "ws-roles") {
        crate::kit::row(ui, |ui| {
            let _ = crate::theme::tab(ui, true, "General");
        });
        crate::kit::beside(ui, |ui| match chosen {
            Some(i) => {
                let before = w.rows[i].id.clone();
                ui.vertical(|ui| {
                    let l = ui.label(tr("Role ID"));
                    if ui.add(egui::TextEdit::singleline(&mut w.rows[i].id).desired_width(crate::layout::W_SHORT)).labelled_by(l.id).changed() {
                        // The roles under it follow its new ID.
                        let now = w.rows[i].id.clone();
                        for r in w.rows.iter_mut() {
                            if r.detail.trim() == before.trim() && !before.trim().is_empty() {
                                r.detail = now.clone();
                            }
                        }
                    }
                });
                ui.vertical(|ui| {
                    let l = ui.label(tr("Role Name"));
                    ui.add(egui::TextEdit::singleline(&mut w.rows[i].name).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                });
            }
            None => {
                ui.vertical(|ui| {
                    let l = ui.label(tr("Role ID"));
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::layout::W_SHORT)).labelled_by(l.id);
                });
                ui.vertical(|ui| {
                    let l = ui.label(tr("Role Name"));
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut String::new()).desired_width(crate::kit::within(ui, crate::layout::W_LONG))).labelled_by(l.id);
                });
            }
        });
        ui.label(tr("Responsibilities"));
        let note = chosen.map(|i| w.rows[i].extra.clone()).unwrap_or_default();
        crate::html_notes::show_note(ui, "ws-roles", &note, egui::vec2(389., 114.));
        match crate::html_notes::buttons(ui, chosen.is_some() && w.notes.is_none(), !note.trim().is_empty()) {
            Some(crate::html_notes::Act::Modify) => w.notes = Some(crate::html_notes::editor(&note)),
            Some(crate::html_notes::Act::Print) => *print_note = Some(("role-responsibilities", "Role", note.clone())),
            Some(crate::html_notes::Act::Copy) => crate::html_notes::copy(ui.ctx(), &note),
            None => {}
        }
    }
    crate::dialog_help::topic_text(ui, "dlg-dictionaries");
    if let Some(editor) = w.notes.as_mut() {
        match crate::html_notes::show_editor(ui.ctx(), "ws-roles", editor) {
            Some(crate::html_notes::Done::Keep(html)) => {
                if let Some(i) = chosen {
                    w.rows[i].extra = html;
                }
                w.notes = None;
            }
            Some(crate::html_notes::Done::Cancel) => w.notes = None,
            None => {}
        }
    }
    if let Some(i) = chosen {
        let sib = siblings(&w.rows, i);
        let at = sib.iter().position(|&n| n == i).unwrap_or(0);
        if left {
            // Out one level: under the parent's own parent.
            let parent = role_parent(&w.rows[i]).map(str::to_owned);
            w.rows[i].detail = parent.and_then(|p| w.rows.iter().find(|r| r.id.trim() == p).map(|r| r.detail.clone())).unwrap_or_default();
        } else if right && at > 0 {
            // In one level: under the role above it at the same level.
            w.rows[i].detail = w.rows[sib[at - 1]].id.trim().to_owned();
        } else if up && at > 0 {
            w.rows.swap(i, sib[at - 1]);
            w.selected = sib[at - 1];
        } else if down && at + 1 < sib.len() {
            w.rows.swap(i, sib[at + 1]);
            w.selected = sib[at + 1];
        }
        if copy || cut {
            crate::dictionary_clipboard::keep(ui.ctx(), "ws-roles", (w.rows[i].name.clone(), w.rows[i].extra.clone()));
        }
        if cut || delete {
            // Workspace roles carry no assignments, so Del. / Merge has nothing to merge: the role and the roles under it
            // go, and Close lists the removal for review.
            let mut branch = role_branch(&w.rows, i);
            branch.sort_unstable_by(|a, b| b.cmp(a));
            for n in branch {
                w.rows.remove(n);
            }
            w.selected = 0;
        }
    }
    if paste && let Some((name, extra)) = crate::dictionary_clipboard::kept::<(String, String)>(ui.ctx(), "ws-roles") {
        let parent = chosen.and_then(|i| w.rows.get(i)).map(|r| r.detail.clone()).unwrap_or_default();
        let id = free_account_id(&w.rows, "ROLE");
        w.rows.push(Row { id, name, detail: parent, extra, ..Row::default() });
        w.selected = w.rows.len() - 1;
    }
    if add {
        let parent = chosen.and_then(|i| w.rows.get(i)).map(|r| r.detail.clone()).unwrap_or_default();
        let id = free_account_id(&w.rows, "ROLE");
        w.rows.push(Row { id, name: "New Role".into(), detail: parent, ..Row::default() });
        w.selected = w.rows.len() - 1;
    }
    if let Some(m) = &w.message {
        ui.colored_label(crate::theme::CRITICAL, told(m));
    }
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_text_round_trips_and_bad_text_is_refused() {
        let weights = vec![0, 50_000, 12_500, 1_000_000];
        assert_eq!(parse_percents(&percent_text(&weights)).unwrap(), weights);
        assert!(parse_percents("5, x").is_err());
        assert_eq!(parse_hours("8, 16").unwrap(), vec![8, 16]);
        assert!(parse_hours("8, noon").is_err());
        assert_eq!(parse_steps("1 | Form | 2\n2 | Pour | 3").unwrap().len(), 2);
        assert!(parse_steps("1 | Form").is_err());
    }

    #[test]
    fn code_value_text_round_trips_with_parents_and_colors() {
        let values = vec![
            CodeValue { id: "A".into(), name: "Above".into(), description: String::new(), parent_id: None, color: Some("#3366CC".into()) },
            CodeValue { id: "B".into(), name: "Below".into(), description: "Under A".into(), parent_id: Some("A".into()), color: None },
        ];
        assert_eq!(parse_code_values(&values_text(&values, true), true).unwrap(), values);
        assert_eq!(values_text(&values[1..], false), "B | Below | Under A | A");
        assert!(parse_code_values("A", false).is_err());
        assert!(parse_code_values("A | B | C | D | #FFFFFF", false).is_err(), "no colors outside activity codes");
        assert_eq!(max_length("20").unwrap(), 20);
        assert!(max_length("0").is_err() && max_length("256").is_err());
    }

    /// Rows read from the stores and written back give the same lists (what the window does not show is kept).
    #[test]
    fn rows_written_back_keep_every_list_unchanged() {
        let mut all = GlobalDictionaries::default();
        all.activity_codes.push(GlobalActivityCode {
            scope: CodeScope::Eps { eps_id: "E1".into() },
            definition: ActivityCode {
                kind: CodeKind::Local,
                id: "AREA".into(),
                name: "Area".into(),
                max_length: 12,
                values: vec![CodeValue { id: "N".into(), name: "North".into(), description: String::new(), parent_id: None, color: Some("#00FF00".into()) }],
                secure: true,
                scope: None,
            },
        });
        all.cost_accounts.push(CostAccount { kind: AccountKind::Local, id: "100".into(), name: "Labour".into(), description: "All labour".into(), parent_id: None });
        all.udf_definitions.push(subject_udf::Definition {
            subject: subject_udf::Subject::Wbs,
            id: "STAGE".into(),
            name: "Stage".into(),
            data_type: subject_udf::DataType::Integer,
            default_value: Some("1".into()),
        });
        all.activity_udf_definitions.push(activity_udf::Definition {
            kind: activity_udf::DefinitionKind::Local,
            id: "NOTE".into(),
            name: "Note".into(),
            data_type: activity_udf::DataType::Text,
        });
        let codes = Saved {
            revision: 2,
            types: vec![CodeType {
                subject: Subject::Role,
                id: "TRADE".into(),
                name: "Trade".into(),
                max_length: 10,
                values: vec![CodeValue { id: "E".into(), name: "Electrical".into(), description: String::new(), parent_id: None, color: None }],
                secure: true,
                default_value_id: Some("E".into()),
            }],
        };
        for kind in [Kind::ActivityCodes, Kind::CostAccounts, Kind::Fields] {
            let mut back = all.clone();
            Row::into_all(&Row::from_store(&all, &codes, kind), &mut back, kind).unwrap();
            assert_eq!(back, all, "{kind:?}");
        }
        // The code kinds edit the dictionary's types through code_window.rs (screenblk): its tests hold the rules.
        let rows = Row::from_store(&all, &codes, Kind::Codes(Subject::Role));
        assert_eq!(rows.len(), 1);
    }

    /// colors, order); a scope left empty is no change, and a new scope's codes follow the saved ones.
    #[test]
    fn activity_codes_by_scope_round_trip_and_an_empty_scope_changes_nothing() {
        let code = |scope: CodeScope, id: &str| GlobalActivityCode {
            scope,
            definition: ActivityCode {
                kind: CodeKind::Local,
                id: id.into(),
                name: format!("Code {id}"),
                max_length: 8,
                values: vec![CodeValue { id: "V".into(), name: "Value".into(), description: String::new(), parent_id: None, color: Some("#00FF00".into()) }],
                secure: id == "B",
                scope: None,
            },
        };
        let mut all = GlobalDictionaries::default();
        all.activity_codes = vec![code(CodeScope::Global, "A"), code(CodeScope::Global, "B"), code(CodeScope::Eps { eps_id: "E1".into() }, "C")];
        let (order, map) = activity_drafts(&all);
        assert_eq!(order, ["", "E1"]);
        assert_eq!(activity_list(&order, &map), all.activity_codes);
        let mut edited = map.clone();
        edited.entry("E2".into()).or_default();
        assert!(same_scopes(&edited, &map), "an empty scope is no change");
        let add = crate::code_window::Edit::SaveType { id: "D".into(), name: "Code D".into(), max_length: 4, secure: false, replace: false };
        crate::code_window::apply_to(edited.get_mut("E2").unwrap(), ACTIVITY_DRAFT, add).unwrap();
        assert!(!same_scopes(&edited, &map));
        let list = activity_list(&order, &edited);
        assert_eq!(list.len(), 4);
        assert_eq!(list[3].scope, CodeScope::Eps { eps_id: "E2".into() });
    }
}
