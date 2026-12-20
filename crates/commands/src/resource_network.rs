//! Reviewed native resource operations, reusing Session commands and save guards.
use crate::{Command, Session, lan::ProjectRevision};
use sam_domain::{resource_details, workspace::LocalResource};
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub changes: Vec<Change>,
    #[serde(default)]
    pub schedule: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    AddCalendar { calendar: sam_domain::schedule::Calendar },
    CalendarUpdate { calendar: sam_domain::schedule::Calendar },
    AssignResourceCalendar { resource_id: String, #[serde(deserialize_with="Option::deserialize")] calendar_id: Option<String> },
    EditResourceDistribution { edit:sam_domain::resource_distribution::Edit },
    EditFinance {edit:sam_domain::finance::Edit},
    SaveExpense {expense:sam_domain::expenses::ActivityExpense,replace:bool},
    RemoveExpense {id:String},
    SaveExpenseCategory {category:sam_domain::expense_categories::ExpenseCategory,replace:bool},
    RemoveExpenseCategory {id:String},
    SaveCostAccount {account:sam_domain::cost_accounts::CostAccount,replace:bool},
    RemoveCostAccount {id:String},
    SetResourceCostAccount {activity_id:String,resource_id:String,#[serde(deserialize_with="Option::deserialize")]account_id:Option<String>},
    /// UI-03 delete with replacement and merge; see `crate::replacement`.
    ReplaceCalendar { id: String, replacement: String, resource_ids: Vec<String> },
    ReplaceCostAccount { id: String, #[serde(default)] replacement: Option<String>, resource_ids: Vec<String> },
    ReplaceFundingSource { id: String, #[serde(default)] replacement: Option<String> },
    ReplaceRole { id: String, #[serde(default)] replacement: Option<String>, resource_ids: Vec<String> },
    ReplaceActivityRole { activity_id: String, role_id: String, replacement: String, resource_ids: Vec<String> },
    MergeResource { from_resource_id: String, to_resource_id: String },

    AddResource {
        id: String,
        name: String,
        resource_type: sam_domain::workspace::ResourceType,
    },
    EditResource {
        id: String,
        name: String,
        resource_type: sam_domain::workspace::ResourceType,
    },
    /// A new Resource ID: every record naming the resource follows it.
    RenameResource {
        id: String,
        new_id: String,
    },
    DeleteResource {
        id: String,
    },
    SetResourceCapacity {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        units_per_hour: Option<String>,
    },
    SetDatedResourceCapacities {
        resource_id: String,
        capacities: Vec<sam_domain::resource_usage::DatedCapacity>,
    },
    /// B29: set or clear the resource a resource sits under, on a shared project.
    SetResourceParent {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        parent_id: Option<String>,
    },
    /// X11: set or clear a resource's notes (plain text with line breaks).
    SetResourceNotes {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        notes: Option<String>,
    },
    /// The Resources window's General tab: Active and the contact fields, replaced as a set.
    SetResourceGeneral {
        resource_id: String,
        active: bool,
        employee_id: String,
        title: String,
        email: String,
        office_phone: String,
    },
    /// SHIFTS-2: set or clear a resource's shift and its rate rows per shift period on a shared project.
    SetResourceShift {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        shift: Option<sam_domain::shifts::ResourceShift>,
    },
    SetResourcePrice {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        price: Option<sam_domain::costs::Money>,
    },
    SetMspdiResourceRates {
        resource_id: String,
        sheet: sam_domain::mspdi::RateSheet,
    },
    SetDatedResourcePrices {
        resource_id: String,
        prices: Vec<sam_domain::dated_costs::DatedPrice>,
    },
    AddResourceAssignment {
        activity_id: String,
        resource_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    AssignRole {
        activity_id: String,
        role_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    EditResourceAssignment {
        activity_id: String,
        resource_id: String,
        planned_units_hours: String,
        remaining_units_hours: String,
    },
    RemoveResourceAssignment {
        activity_id: String,
        resource_id: String,
    },
    /// RES-16: add, remove or replace an assignment as the user's Calculations preferences direct.
    EditAssignmentWithPreferences {
        edit: crate::assignment_preferences::Edit,
    },
    SetAssignmentFixedRate {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        units_per_hour: Option<String>,
    },
    SetAssignmentDriving {
        activity_id: String,
        resource_id: String,
        drives_activity: bool,
    },
    SetOvertimeFactor {
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        activity_id: Option<String>,
        #[serde(deserialize_with = "Option::deserialize")]
        factor: Option<String>,
    },
    RecalculateAssignmentCosts { synchronize_overtime_factor: bool },
    SetAssignmentOvertimeHours {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        hours: Option<String>,
    },
    SetAssignmentPricing {
        activity_id: String,
        resource_id: String,
        price_type: u8,
        #[serde(deserialize_with = "Option::deserialize")]
        override_price_per_hour: Option<sam_domain::costs::Money>,
        #[serde(default)]
        rate_role: Option<String>,
    },
    SetPrimaryResource {
        activity_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        resource_id: Option<String>,
    },
    SetAssignmentActualCost {
        activity_id: String,
        resource_id: String,
        #[serde(deserialize_with = "Option::deserialize")]
        cost: Option<sam_domain::costs::Money>,
    },
    AssignedActivityProgress {
        id: String,
        status: String,
        actual_start: Option<String>,
        actual_finish: Option<String>,
        remaining_duration_hours: sam_domain::schedule::Hours,
        assignments: Vec<sam_domain::assignments::AssignmentProgress>,
    },
    UpsertActivityPrecise {
        previous_id: Option<String>,
        id: String,
        name: String,
        wbs: String,
        duration_hours: sam_domain::schedule::Hours,
        activity_type: Option<String>,
    },
    SetActivityWorkType {
        activity_id: String,
        activity_type: String,
        duration_type: String,
    },
    EditResourceDetails {
        edit: resource_details::Edit,
    },
    ImportResourceDirectory {
        resources: Vec<LocalResource>,
    },
}
#[derive(Serialize, Deserialize)]
pub struct Report {
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub distribution:Option<sam_domain::resource_distribution::Report>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub availability: Option<sam_domain::resource_usage::ResourceUsageReport>,
    pub directory: Vec<LocalResource>,
    pub details: resource_details::Report,
    pub activities: Vec<sam_domain::ActivityResult>,
    /// Commit (`enterprise_sharing::shared_with`). Absent without them, so such a report hashes exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_with: Option<serde_json::Value>,
}
#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub project: ProjectRevision,
    pub resource_report: Report,
    pub preview_sha256: String,
}

impl Preview {
    /// computes it (revision, state, report), so a Commit made after any of them changed refuses as a Preview mismatch.
    pub fn bind_followers(&mut self, followers: &[crate::enterprise_sharing::Follower]) -> Result<(), String> {
        if followers.is_empty() {
            return Ok(());
        }
        self.resource_report.shared_with = Some(crate::enterprise_sharing::shared_with(followers)?);
        self.preview_sha256 = sam_domain::sha256(
            &serde_json::to_vec(&(self.project.revision, &self.project.state, &self.resource_report)).map_err(|e| e.to_string())?,
);
        Ok(())
    }
}
pub fn report(s: &Session) -> Result<Report, String> {
    // An imported project shows its file's resources, roles and rates at once (resource_copy::file_view).
    let shown = crate::resource_copy::view_document(s.document());
    Ok(Report {
        shared_with: None,
        distribution:None,
        availability: None,
        directory: shown.resource_directory.clone(),
        details: resource_details::report_with_starts(&shown, &|id| {
            let rows: Vec<_> = s
.state()
.calculation
.as_ref()?
.activities
.iter()
.filter(|r| r.key.activity == id && r.key.project == s.document().input.project.id)
.collect();
            (rows.len() == 1).then(|| rows[0].values.get("early_start_date").cloned()).flatten().filter(|v| !v.is_empty())
        })?,
        activities: s
.state()
.calculation
.as_ref()
.map(|c| c.activities.clone())
.unwrap_or_default(),
    })
}
pub fn preview(s: &Session) -> Result<Preview, String> {
    preview_with_availability(s, false)
}
pub fn preview_with_availability(s: &Session, availability: bool) -> Result<Preview, String> {
    let mut resource_report = report(s)?;
    if availability { resource_report.availability = Some(crate::resource_usage(s.document())?); }
    let preview_sha256 = sam_domain::sha256(
        &serde_json::to_vec(&(s.revision(), s.state(), &resource_report))
.map_err(|e| e.to_string())?,
);
    Ok(Preview {
        project: ProjectRevision {
            revision: s.revision(),
            state: s.state().clone(),
        },
        resource_report,
        preview_sha256,
    })
}
pub fn preview_distribution(s:&Session)->Result<Preview,String>{
    let mut resource_report=report(s)?;resource_report.distribution=Some(crate::resource_distribution::report(s.document())?);
    let preview_sha256=sam_domain::sha256(&serde_json::to_vec(&(s.revision(),s.state(),&resource_report)).map_err(|e|e.to_string())?);
    Ok(Preview{project:ProjectRevision{revision:s.revision(),state:s.state().clone()},resource_report,preview_sha256})
}
pub fn stage(current: ProjectRevision, r: &Request) -> Result<Session, String> {
    stage_inner(current, r, false)
}
/// Staging for the dedicated full-state/distribution-report approval routes only.
pub fn stage_distribution(current: ProjectRevision, r: &Request) -> Result<Session, String> {
    stage_inner(current, r, true)
}
fn stage_inner(current: ProjectRevision, r: &Request, distribution_review: bool) -> Result<Session, String> {
    if current.revision != r.expected_revision {
        return Err(format!("Revision conflict: currently {}. Nothing was saved. Preview the change again on the current revision.", current.revision));
    }
    if r.changes.is_empty() && !(r.schedule && (crate::resource_schedule_review::contains_rd(&current.state.document) || crate::resource_local_review::contains_hours(&current.state.document))) {
        return Err("Enter at least one resource change".into());
    }
    let mut s = Session::from_persisted_state(current.state, current.revision)?;
    if s.dirty() {
        return Err("Save current state before resource editing".into());
    }
    if !s.document().interproject_relationships.is_empty() {
        return Err(
            "Resource editing of linked projects requires a reviewed group workflow".into(),
);
    }
    for change in &r.changes {
        if let Change::ImportResourceDirectory { resources } = change {
            if resources.is_empty() {
                return Err(
                    "Reviewed resource directory import requires at least one resource".into(),
);
            }
            for resource in resources {
                if resource.mspdi_rates.is_some() {
                    return Err("Use reviewed Microsoft Project XML import to create Microsoft Project rate sheets".into());
                }
                if resource.calendar_id.is_some() {
                    return Err("Reviewed directory import excludes calendar binding; use the calendar workflow".into());
                }
                s.execute_resource_review(Command::AddResource {
                    id: resource.id.clone(),
                    name: resource.name.clone(),
                    resource_type: resource.resource_type,
                }, distribution_review)?;
                s.execute_resource_review(Command::SetResourcePrice {
                    resource_id: resource.id.clone(),
                    price: resource.flat_price_per_hour.clone(),
                }, distribution_review)?;
                s.execute_resource_review(Command::SetResourceCapacity {
                    resource_id: resource.id.clone(),
                    units_per_hour: resource.capacity_units_per_hour.clone(),
                }, distribution_review)?;
                s.execute_resource_review(Command::SetDatedResourcePrices {
                    resource_id: resource.id.clone(),
                    prices: resource.dated_prices.clone(),
                }, distribution_review)?;
                s.execute_resource_review(Command::SetDatedResourceCapacities {
                    resource_id: resource.id.clone(), capacities: resource.dated_capacities.clone(),
                }, distribution_review)?;
            }
        } else {
            let c = serde_json::from_value::<Command>(
                serde_json::to_value(change).map_err(|e| e.to_string())?,
)
.map_err(|e| e.to_string())?;
            s.execute_resource_review(c, distribution_review)?;
        }
    }
    if r.schedule || crate::activity_network::automatic_due(&s, r.changes.iter().any(affects_dates)) {
        s.schedule()?;
    }
    Ok(s)
}

/// Whether a resource-route change can move dates: decided once by `activity_network::change_affects_dates`.
pub fn affects_dates(change: &Change) -> bool {
    crate::activity_network::change_affects_dates(change)
}
