//! ACTIVITIES-017: the New Activity wizard's steps, defaults and finish rule. The wizard collects the
//! same values the single Add Activity dialog collects (WBS, Activity ID, name, activity type, original
//! duration), shows the project's Defaults tab (STRUCTURE-017) next to each explicit choice, and finishes
//! with the very Command the dialog sends, so a wizard-created activity equals a table-created one by
//! Activity Name, "New Activity" proposed), 2 Work Breakdown Structure, 3 Activity Type, 4 Duration Type, 5 Assign
//! Resources, 6 Activity Units and Duration (High Labor Units, High Nonlabor Units, High Duration), 7 Dependent
//! Activities ("Yes, I would like to configure relationships now." / "No, continue.", No chosen), 10 More Details
//! ("Yes, continue configuring activity information." / "No, thanks.", No chosen) and 18 Congratulations. Behind the
//! Yes answers: 11 Predecessor Activities and 12 Successor Activities (Activity ID,
//! Activity Name and Relationship Type with Assign and Remove), then 13 Expenses (Expense Item and Budgeted Cost with
//! Add and Delete), 15 Activity Codes (Activity Code, Activity Code Value and Description with Assign and Remove) and 16
//! Work Products and Documents (Title and Work Product with Assign and Remove). Pages 8, 9, 14 and 17 appear on no path.
//! The standard wizard has no calendar page: the activity takes the project's default calendar.
use crate::{Command, Result};
use sam_domain::{
    project_record::{self, ProjectDefaults},
    schedule::{Hours, SignedHours},
    workspace::{ProjectDocument, ResourceType},
};

const FIXED_TYPES: [&str; 3] = ["task_dependent", "start_milestone", "finish_milestone"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// The standard first page, "Activity Name": the Activity ID and the Activity Name together.
    Id,
    Wbs,
    Type,
    /// The standard page 4, Duration Type.
    DurationType,
    /// The standard page 5, Assign Resources: Resource ID and Resource Name with Assign and Remove.
    Resources,
    /// The standard page 6, Activity Units and Duration: High Labor Units, High Nonlabor Units and High Duration.
    Duration,
    /// The standard page 7, Dependent Activities: configure relationships now or continue.
    Relationships,
    Predecessors,
    Successors,
    /// The standard page 10, More Details: continue configuring activity information or not.
    MoreDetails,
    /// The standard page 13, Expenses.
    Expenses,
    /// The standard page 15, Activity Codes.
    ActivityCodes,
    /// The standard page 16, Work Products and Documents.
    WorkProducts,
    /// The standard last page (18), Congratulations.
    Review,
}

impl Step {
    /// Every page in the standard order, the pages behind the two Yes answers included.
    pub const ALL: [Step; 14] = [
        Step::Id, Step::Wbs, Step::Type, Step::DurationType, Step::Resources, Step::Duration,
        Step::Relationships, Step::Predecessors, Step::Successors, Step::MoreDetails,
        Step::Expenses, Step::ActivityCodes, Step::WorkProducts, Step::Review,
    ];
    /// Each page's heading, the 25.12 release's words.
    pub fn label(self) -> &'static str {
        match self {
            Step::Id => "Activity Name",
            Step::Wbs => "Work Breakdown Structure",
            Step::Type => "Activity Type",
            Step::DurationType => "Duration Type",
            Step::Resources => "Assign Resources",
            Step::Duration => "Activity Units and Duration",
            Step::Relationships => "Dependent Activities",
            Step::Predecessors => "Predecessor Activities",
            Step::Successors => "Successor Activities",
            Step::MoreDetails => "More Details",
            Step::Expenses => "Expenses",
            Step::ActivityCodes => "Activity Codes",
            Step::WorkProducts => "Work Products and Documents",
            Step::Review => "Congratulations",
        }
    }
    /// pages "Edit > Add > page <N>"). Pages 8, 9, 14 and 17 appear on no path.
    pub fn compat_page(self) -> u8 {
        match self {
            Step::Id => 1,
            Step::Wbs => 2,
            Step::Type => 3,
            Step::DurationType => 4,
            Step::Resources => 5,
            Step::Duration => 6,
            Step::Relationships => 7,
            Step::MoreDetails => 10,
            Step::Predecessors => 11,
            Step::Successors => 12,
            Step::Expenses => 13,
            Step::ActivityCodes => 15,
            Step::WorkProducts => 16,
            Step::Review => 18,
        }
    }
    pub fn number(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(0) + 1
    }
    pub fn next(self) -> Option<Step> {
        Self::ALL.get(self.number()).copied()
    }
    pub fn previous(self) -> Option<Step> {
        self.number().checked_sub(2).and_then(|i| Self::ALL.get(i)).copied()
    }
}

/// Where a value on the Finish step came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The project's Defaults tab (or its numbering rule) supplied it and the user left it.
    ProjectDefault,
    /// The user chose or typed it.
    Explicit,
}

impl Source {
    pub fn word(self) -> &'static str {
        match self {
            Source::ProjectDefault => "project default",
            Source::Explicit => "your choice",
        }
    }
}

/// One Resources page row: the resource and its planned units (hours). Remaining equals planned for a new activity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRow {
    pub resource_id: String,
    pub planned_hours: String,
}

/// One Expenses page row (the standard Expense Item and Budgeted Cost): the item's name and its budgeted cost in the
/// project's base currency (blank: not known).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExpenseRow {
    pub name: String,
    pub cost: String,
}

/// One Activity Codes page row: the code type and the value assigned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeRow {
    pub code_id: String,
    pub value_id: String,
}

/// One Predecessors or Successors page row: the other activity, the relationship type and the lag in hours
/// (blank is zero).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkRow {
    pub activity_id: String,
    pub relationship_type: String,
    pub lag_hours: String,
}

impl LinkRow {
    pub fn blank() -> LinkRow {
        LinkRow { activity_id: String::new(), relationship_type: crate::default_relationship_type(), lag_hours: String::new() }
    }
    fn lag(&self) -> Result<SignedHours> {
        let text = self.lag_hours.trim();
        SignedHours::parse(if text.is_empty() { "0" } else { text })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: &'static str,
    pub value: String,
    pub source: Source,
}

/// The wizard's working values. `proposed_*` keep what the project's defaults supplied so the Finish
/// step can say which values were left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub step: Step,
    pub wbs: String,
    pub id: String,
    pub name: String,
    pub activity_type: String,
    pub hours: String,
    /// Page 6's High Labor Units and High Nonlabor Units while no resource of that kind is assigned (the standard behaviour keeps the boxes
    /// live then). SAM keeps units on assignments, so a value other than zero here is refused with the way to keep it
    /// (assign a resource of the kind on page 5) rather than dropped (wizard2).
    pub loose_labor_units: String,
    pub loose_nonlabor_units: String,
    /// The Calendar page's choice; the project's default calendar until changed.
    pub calendar: String,
    pub resources: Vec<ResourceRow>,
    /// The Assign Resources grid's selected row (Remove acts on it).
    pub resource_selected: Option<usize>,
    pub predecessors: Vec<LinkRow>,
    pub successors: Vec<LinkRow>,
    /// Page 4's Duration Type; the project's Defaults tab value until changed.
    pub duration_type: String,
    /// Page 7: "Yes, I would like to configure relationships now." (the standard behaviour opens on "No, continue.").
    pub relationships: bool,
    /// Page 10: "Yes, continue configuring activity information." (the standard behaviour opens on "No, thanks.").
    pub more_details: bool,
    /// Page 13's expenses, page 15's activity codes and page 16's work products and documents (document IDs).
    pub expenses: Vec<ExpenseRow>,
    pub codes: Vec<CodeRow>,
    pub documents: Vec<String>,
    /// The selected row of the page's grid (Remove and Delete act on it); pages reset it.
    pub row_selected: Option<usize>,
    /// The currency of page 13's Budgeted Cost: the workspace's base currency (the standard base currency).
    pub currency: String,
    pub defaults: ProjectDefaults,
    pub numbering_error: Option<String>,
    proposed_wbs: String,
    proposed_id: String,
    proposed_hours: String,
    proposed_calendar: String,
}

impl Draft {
    /// Start from the project: the next Activity ID by its numbering rule, the selected WBS (or the root)
    /// and the Defaults tab's activity type and duration. Same proposals as the Add Activity dialog.
    pub fn start(doc: &ProjectDocument, selected_wbs: &str, root_wbs: &str) -> Draft {
        let (id, numbering_error) = match crate::next_activity_id(doc) {
            Ok(id) => (id, None),
            Err(error) => (String::new(), Some(error)),
        };
        let defaults = project_record::effective(doc).defaults;
        let wbs = if doc.wbs_names.contains_key(selected_wbs) { selected_wbs.to_string() } else { root_wbs.to_string() };
        let hours = defaults.duration_hours.to_string();
        Draft {
            step: Step::Id,
            proposed_wbs: wbs.clone(),
            proposed_id: id.clone(),
            proposed_hours: hours.clone(),
            wbs,
            id,
            // proposes "New Activity" as the name.
            name: "New Activity".into(),
            activity_type: defaults.activity_type.clone(),
            hours,
            calendar: doc.input.calendar.id.clone(),
            proposed_calendar: doc.input.calendar.id.clone(),
            resources: Vec::new(),
            resource_selected: None,
            loose_labor_units: "0".into(),
            loose_nonlabor_units: "0".into(),
            predecessors: Vec::new(),
            successors: Vec::new(),
            duration_type: defaults.duration_type.clone(),
            relationships: false,
            more_details: false,
            expenses: Vec::new(),
            codes: Vec::new(),
            documents: Vec::new(),
            row_selected: None,
            currency: "USD".into(),
            defaults,
            numbering_error,
        }
    }

    /// The page Next opens: The standard order, the relationships pages only after "Yes, I would like to configure
    /// relationships now." and the further details only after "Yes, continue configuring activity information.".
    pub fn next_step(&self) -> Option<Step> {
        let mut step = self.step.next()?;
        while !self.shows(step) {
            step = step.next()?;
        }
        Some(step)
    }

    /// The page Prev opens (the pages a No answer skipped are skipped back too).
    pub fn previous_step(&self) -> Option<Step> {
        let mut step = self.step.previous()?;
        while !self.shows(step) {
            step = step.previous()?;
        }
        Some(step)
    }

    fn shows(&self, step: Step) -> bool {
        match step {
            Step::Predecessors | Step::Successors => self.relationships,
            Step::Expenses | Step::ActivityCodes | Step::WorkProducts => self.more_details,
            _ => true,
        }
    }

    /// The Duration Types page 4 offers, the standard four (SAM's names), the project default among them.
    pub fn duration_type_choices(&self) -> Vec<String> {
        let mut list: Vec<String> = ["fixed_duration_and_units", "fixed_duration", "fixed_units", "fixed_units_per_time"]
.iter().map(|t| t.to_string()).collect();
        if !list.contains(&self.defaults.duration_type) {
            list.push(self.defaults.duration_type.clone());
        }
        list
    }

    /// Page 6's High Labor Units (labor) or High Nonlabor Units: SAM keeps units on assignments, so the field is the
    /// planned units of the one assigned resource of that kind, and has none (`None`) when no resource of that kind,
    /// or more than one, is assigned (each assignment's units are then edited in the Resources tab).
    pub fn units_row(&mut self, doc: &ProjectDocument, labor: bool) -> Option<&mut ResourceRow> {
        let kind = |id: &str| doc.resource_directory.iter().find(|r| r.id == id).map(|r| r.resource_type);
        let wanted = |t: Option<ResourceType>| if labor { t == Some(ResourceType::Labor) } else { t == Some(ResourceType::Nonlabor) };
        let mut rows = self.resources.iter_mut().filter(|r| wanted(kind(&r.resource_id)));
        let first = rows.next()?;
        if rows.next().is_some() {
            return None;
        }
        Some(first)
    }

    /// How many assigned resources are Labor (`labor`) or Nonlabor.
    pub fn assigned_of_kind(&self, doc: &ProjectDocument, labor: bool) -> usize {
        let want = if labor { ResourceType::Labor } else { ResourceType::Nonlabor };
        self.resources.iter().filter(|r| doc.resource_directory.iter().any(|d| d.id == r.resource_id && d.resource_type == want)).count()
    }

    /// The box page 6 shows for High Labor / Nonlabor Units while none of that kind is assigned.
    pub fn loose_units_mut(&mut self, labor: bool) -> &mut String {
        if labor { &mut self.loose_labor_units } else { &mut self.loose_nonlabor_units }
    }

    /// Assign: one more Labor or Nonlabor resource with the standard default units (one an hour over the Original Duration,
    /// as the Assign Resources window assigns); a resource already listed is not added twice.
    pub fn assign(&mut self, resource_id: &str) {
        if self.resources.iter().any(|r| r.resource_id == resource_id) {
            return;
        }
        let planned = Hours::parse(self.hours.trim()).map(|h| h.to_string()).unwrap_or_else(|_| "0".into());
        self.resources.push(ResourceRow { resource_id: resource_id.to_string(), planned_hours: planned });
        self.resource_selected = Some(self.resources.len() - 1);
    }

    /// Remove: the selected Assign Resources row.
    pub fn remove_selected(&mut self) {
        if let Some(i) = self.resource_selected.take().filter(|i| *i < self.resources.len()) {
            self.resources.remove(i);
        }
    }

    /// Assign on the Predecessor or Successor Activities page: the activity with the standard default relationship type, once.
    pub fn assign_link(&mut self, successor: bool, activity_id: &str) {
        let rows = if successor { &mut self.successors } else { &mut self.predecessors };
        if !rows.iter().any(|r| r.activity_id == activity_id) {
            rows.push(LinkRow { activity_id: activity_id.to_string(), ..LinkRow::blank() });
            self.row_selected = Some(rows.len() - 1);
        }
    }

    /// Assign on the Activity Codes page: the value for its code type (one value per type; another replaces it).
    pub fn assign_code(&mut self, code_id: &str, value_id: &str) {
        match self.codes.iter_mut().find(|c| c.code_id == code_id) {
            Some(row) => row.value_id = value_id.to_string(),
            None => self.codes.push(CodeRow { code_id: code_id.to_string(), value_id: value_id.to_string() }),
        }
    }

    /// Assign on the Work Products and Documents page: the document, once.
    pub fn assign_document(&mut self, document_id: &str) {
        if !self.documents.iter().any(|d| d == document_id) {
            self.documents.push(document_id.to_string());
        }
    }

    /// Remove (or the Expenses page's Delete): the selected row of the page's grid.
    pub fn remove_row(&mut self) {
        let Some(i) = self.row_selected.take() else { return };
        let len = match self.step {
            Step::Predecessors => self.predecessors.len(),
            Step::Successors => self.successors.len(),
            Step::Expenses => self.expenses.len(),
            Step::ActivityCodes => self.codes.len(),
            Step::WorkProducts => self.documents.len(),
            _ => 0,
        };
        if i >= len {
            return;
        }
        match self.step {
            Step::Predecessors => { self.predecessors.remove(i); }
            Step::Successors => { self.successors.remove(i); }
            Step::Expenses => { self.expenses.remove(i); }
            Step::ActivityCodes => { self.codes.remove(i); }
            Step::WorkProducts => { self.documents.remove(i); }
            _ => {}
        }
    }

    /// The commands that follow the confirmed new activity, each the very command its own window sends: page 4's
    /// Duration Type (SetActivityWorkType), and after "Yes, continue configuring activity information." page 13's
    /// expenses (SaveExpense: one unit at the Budgeted Cost), page 15's codes (AssignActivityCode) and page 16's work
    /// products and documents (the activity's document link).
    pub fn follow_steps(&self, doc: &ProjectDocument) -> Result<Vec<(String, Command)>> {
        let mut steps: Vec<(String, Command)> = self.duration_type_command().into_iter().map(|c| ("Duration Type".to_string(), c)).collect();
        if !self.more_details {
            return Ok(steps);
        }
        let taken: Vec<String> = sam_domain::expenses::recognized_rows(doc).unwrap_or_default().into_iter().map(|e| e.id.to_ascii_lowercase()).collect();
        let mut n = 0;
        for row in &self.expenses {
            let id = loop {
                n += 1;
                let id = format!("{}-E{n}", self.id);
                if !taken.contains(&id.to_ascii_lowercase()) {
                    break id;
                }
            };
            let cost = row.cost.trim();
            let price = (!cost.is_empty()).then(|| sam_domain::costs::Money { currency: self.currency.clone(), amount: cost.to_string() });
            let expense = sam_domain::expenses::ActivityExpense {
                kind: sam_domain::expenses::ExpenseKind::Manual,
                id,
                activity_id: self.id.clone(),
                name: row.name.trim().to_string(),
                vendor: String::new(),
                accrual_type: None,
                category: None,
                cost_account: None,
                planned_units: Some("1".into()),
                price_per_unit: price,
                actual_cost: None,
                remaining_cost: None,
            };
            expense.validate()?;
            steps.push(("Expenses".into(), Command::SaveExpense { expense, replace: false }));
        }
        for row in &self.codes {
            steps.push(("Activity Codes".into(), Command::AssignActivityCode { activity_id: self.id.clone(), code_id: row.code_id.clone(), value_id: row.value_id.clone(), replace: false }));
        }
        for document_id in &self.documents {
            let record = sam_domain::activity_details::Record::Link {
                activity_id: self.id.clone(),
                document_id: document_id.clone(),
                wbs_id: None,
                work_product: None,
                source_id: None,
            };
            steps.push(("Work Products and Documents".into(), Command::EditActivityDetails { edit: sam_domain::activity_details::Edit::Save { record, replace: false } }));
        }
        Ok(steps)
    }

    /// The activity types the Type step offers: the three native types and the project default.
    pub fn type_choices(&self) -> Vec<String> {
        let mut types: Vec<String> = FIXED_TYPES.iter().map(|t| t.to_string()).collect();
        if !types.contains(&self.defaults.activity_type) {
            types.push(self.defaults.activity_type.clone());
        }
        types
    }

    /// Check one step against the document; the Next button and Finish call it.
    pub fn check_step(&self, step: Step, doc: &ProjectDocument) -> Result<()> {
        match step {
            Step::Wbs => {
                if !doc.wbs_names.contains_key(&self.wbs) {
                    return Err("Select a WBS element from this project.".into());
                }
            }
            Step::Id => {
                if self.id.trim().is_empty() {
                    return Err(match &self.numbering_error {
                        Some(e) => format!("Auto-numbering unavailable: {e}. Enter an Activity ID manually or edit the project defaults."),
                        None => "Enter an Activity ID.".into(),
                    });
                }
                if doc.input.activities.iter().any(|a| a.id.eq_ignore_ascii_case(&self.id)) {
                    return Err("Activity ID already exists (ignoring ASCII letter case)".into());
                }
            }
            Step::Type => {
                if !self.type_choices().contains(&self.activity_type) {
                    return Err("Choose one of the listed activity types.".into());
                }
            }
            Step::DurationType => {
                if !self.duration_type_choices().contains(&self.duration_type) {
                    return Err("Choose one of the listed duration types.".into());
                }
                if self.duration_type != self.defaults.duration_type && !crate::supported_work_type(&self.activity_type, &self.duration_type) {
                    return Err("This Activity Type with this Duration Type cannot be calculated in this version.".into());
                }
            }
            Step::Relationships | Step::MoreDetails => {}
            Step::Duration => {
                Hours::parse(self.hours.trim())?;
                for (labor, caption, text) in [(true, "High Labor Units", &self.loose_labor_units), (false, "High Nonlabor Units", &self.loose_nonlabor_units)] {
                    let text = text.trim();
                    if self.assigned_of_kind(doc, labor) == 0 && !text.is_empty() && Hours::parse(text)? != Hours::from_whole(0) {
                        return Err(format!("{caption}: SAM keeps units on resource assignments. Assign a {} resource on the Assign Resources page to keep these units, or set the box to 0.", if labor { "Labor" } else { "Nonlabor" }));
                    }
                }
            }
            Step::Expenses => {
                for row in &self.expenses {
                    if row.name.trim().is_empty() {
                        return Err("Enter an Expense Item for every row on the Expenses page, or delete the row.".into());
                    }
                    let cost = row.cost.trim();
                    if !cost.is_empty() {
                        sam_domain::costs::Money { currency: self.currency.clone(), amount: cost.to_string() }.validate()?;
                    }
                }
            }
            Step::ActivityCodes => {
                let codes = crate::activity_codes::read(doc)?;
                for row in &self.codes {
                    let known = codes.iter().find(|c| c.id == row.code_id).is_some_and(|c| c.values.iter().any(|v| v.id == row.value_id));
                    if !known {
                        return Err("Choose an activity code value of this project for every row on the Activity Codes page.".into());
                    }
                }
            }
            Step::WorkProducts => {
                let documents: Vec<String> = sam_domain::activity_details::editable(doc)?.into_iter()
.filter_map(|r| match r { sam_domain::activity_details::Record::Document { id, .. } => Some(id), _ => None })
.collect();
                if self.documents.iter().any(|d| !documents.contains(d)) {
                    return Err("Choose a work product or document of this project for every row.".into());
                }
            }
            Step::Resources => {
                let mut seen: Vec<&str> = Vec::new();
                for row in &self.resources {
                    let Some(resource) = doc.resource_directory.iter().find(|r| r.id == row.resource_id) else {
                        return Err("Choose a resource for every row on the Resources page, or remove the row.".into());
                    };
                    if resource.resource_type == ResourceType::Material {
                        return Err("Only Labor and Nonlabor resources can be assigned here.".into());
                    }
                    if seen.contains(&row.resource_id.as_str()) {
                        return Err(format!("Resource {} is listed twice.", row.resource_id));
                    }
                    seen.push(&row.resource_id);
                    Hours::parse(row.planned_hours.trim())?;
                }
            }
            Step::Predecessors => self.check_links(&self.predecessors, doc, "predecessor")?,
            Step::Successors => self.check_links(&self.successors, doc, "successor")?,
            Step::Review => {
                for earlier in Step::ALL.iter().copied().filter(|s| *s < Step::Review && self.shows(*s)) {
                    self.check_step(earlier, doc)?;
                }
                if doc.input.calendar_by_id(&self.calendar).is_none() {
                    return Err("Unknown Calendar ID".into());
                }
                // A dry run on a copy: the milestone and whole-hour rules refuse here, not after Finish.
                for p in self.predecessors.iter().filter(|_| self.relationships) {
                    if self.successors.iter().any(|s| s.activity_id == p.activity_id) {
                        return Err(format!("{} is both a predecessor and a successor.", p.activity_id));
                    }
                }
                let mut copy = doc.clone();
                for command in self.commands(doc)? {
                    crate::change(&mut copy, command)?;
                }
            }
        }
        Ok(())
    }

    fn check_links(&self, rows: &[LinkRow], doc: &ProjectDocument, what: &str) -> Result<()> {
        let mut seen: Vec<&str> = Vec::new();
        for row in rows {
            if !doc.input.activities.iter().any(|a| a.id == row.activity_id) {
                return Err(format!("Choose an existing activity for every {what} row, or remove the row."));
            }
            if seen.contains(&row.activity_id.as_str()) {
                return Err(format!("{} is listed twice as a {what}.", row.activity_id));
            }
            seen.push(&row.activity_id);
            sam_engine::validate_relationship_type(&row.relationship_type)?;
            row.lag()?;
        }
        Ok(())
    }

    /// Every Command Finish sends, in order: the Add Activity dialog's own command first, then the very
    /// commands the ordinary dialogs use for the extra pages (Activity Calendar, Assign Resource and Add
    /// Relationship). Pages left alone send nothing, so a defaults-only wizard is exactly the dialog.
    pub fn commands(&self, _doc: &ProjectDocument) -> Result<Vec<Command>> {
        let mut commands: Vec<Command> = self.network_changes()?.into_iter().map(Command::from).collect();
        commands.extend(self.follow_steps(_doc)?.into_iter().map(|(_, c)| c));
        Ok(commands)
    }

    pub fn network_changes(&self) -> Result<Vec<crate::activity_network::Change>> {
        use crate::activity_network::Change;
        let mut commands = vec![self.activity_change()?];
        if self.more_details && self.calendar != self.proposed_calendar {
            commands.push(Change::AssignActivityCalendar { activity_id: self.id.clone(), calendar_id: self.calendar.clone() });
        }
        let resources: &[ResourceRow] = if self.shows(Step::Resources) { &self.resources } else { &[] };
        for row in resources {
            commands.push(Change::AddResourceAssignment {
                activity_id: self.id.clone(),
                resource_id: row.resource_id.clone(),
                planned_units_hours: row.planned_hours.trim().to_string(),
                remaining_units_hours: row.planned_hours.trim().to_string(),
            });
        }
        // The relationships pages count only after "Yes, I would like to configure relationships now."
        let (predecessors, successors): (&[LinkRow], &[LinkRow]) =
            if self.relationships { (&self.predecessors, &self.successors) } else { (&[], &[]) };
        for row in predecessors {
            commands.push(Change::AddRelationship {
                predecessor: row.activity_id.clone(),
                successor: self.id.clone(),
                relationship_type: row.relationship_type.clone(),
                lag_hours: row.lag()?,
            });
        }
        for row in successors {
            commands.push(Change::AddRelationship {
                predecessor: self.id.clone(),
                successor: row.activity_id.clone(),
                relationship_type: row.relationship_type.clone(),
                lag_hours: row.lag()?,
            });
        }
        Ok(commands)
    }

    /// Page 4's Duration Type when it differs from the project default: the Add Activity dialog's own follow-on
    /// command (SetActivityWorkType), sent after the new activity is confirmed, as the dialog sends it.
    pub fn duration_type_command(&self) -> Option<Command> {
        (self.duration_type != self.defaults.duration_type).then(|| Command::SetActivityWorkType {
            activity_id: self.id.clone(),
            activity_type: self.activity_type.clone(),
            duration_type: self.duration_type.clone(),
        })
    }

    /// The Command Finish sends. It is the Add Activity dialog's command, built by the same rule: the
    /// activity type is sent only when it differs from the project default.
    pub fn command(&self, _doc: &ProjectDocument) -> Result<Command> {
        Ok(self.activity_change()?.into())
    }

    fn activity_change(&self) -> Result<crate::activity_network::Change> {
        let duration_hours = Hours::parse(self.hours.trim())?;
        Ok(crate::activity_network::Change::UpsertActivityPrecise {
            previous_id: None,
            id: self.id.clone(),
            name: self.name.clone(),
            wbs: self.wbs.clone(),
            duration_hours,
            activity_type: (self.activity_type != self.defaults.activity_type).then(|| self.activity_type.clone()),
        })
    }

    fn count_text(n: usize) -> String {
        if n == 0 { "none".into() } else { n.to_string() }
    }

    /// The Finish step's list: every value and whether the project default or the user's choice gave it.
    /// Duration type and % Complete Type are not editable in this version; they come from the Defaults tab.
    pub fn lines(&self, doc: &ProjectDocument) -> Vec<Line> {
        let source = |same: bool| if same { Source::ProjectDefault } else { Source::Explicit };
        let wbs_name = doc.wbs_names.get(&self.wbs).cloned().unwrap_or_default();
        vec![
            Line { label: "WBS", value: format!("{}  {}", self.wbs, wbs_name), source: source(self.wbs == self.proposed_wbs) },
            Line { label: "Activity ID", value: self.id.clone(), source: source(self.id == self.proposed_id) },
            Line { label: "Activity Name", value: self.name.clone(), source: Source::Explicit },
            Line {
                label: "Activity Type",
                value: self.activity_type.clone(),
                source: source(self.activity_type == self.defaults.activity_type),
            },
            Line { label: "Original Duration", value: format!("{} hours", self.hours.trim()), source: source(self.hours == self.proposed_hours) },
            Line { label: "Calendar", value: self.calendar.clone(), source: source(self.calendar == self.proposed_calendar) },
            Line { label: "Resources", value: Self::count_text(self.resources.len()), source: Source::Explicit },
            Line { label: "Predecessors", value: Self::count_text(self.predecessors.len()), source: Source::Explicit },
            Line { label: "Successors", value: Self::count_text(self.successors.len()), source: Source::Explicit },
            Line { label: "Duration Type", value: self.duration_type.clone(), source: source(self.duration_type == self.defaults.duration_type) },
            Line { label: "% Complete Type", value: self.defaults.percent_complete_type.clone(), source: Source::ProjectDefault },
        ]
    }
}
