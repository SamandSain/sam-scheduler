use crate::{Result, Session, json};
use sam_domain::{
    expenses::{ActivityExpense, ExpenseReport, recognized_rows},
    sha256,
    workspace::ProjectDocument,
};

pub fn require_edit(doc: &ProjectDocument) -> Result<()> {
    crate::costs::require_family_edit(doc)?;
    recognized_rows(doc)?;
    sam_domain::expense_categories::recognized_rows(doc)?;
    Ok(())
}
pub fn save(doc: &mut ProjectDocument, mut expense: ActivityExpense, replace: bool) -> Result<()> {
    require_edit(doc)?;
    expense.validate()?;
    let rows = recognized_rows(doc)?;
    let index = rows.iter().position(|r| r.id == expense.id);
    if index.is_some() != replace {
        return Err(if replace {
            "Unknown Expense ID to replace"
        } else {
            "Expense ID already exists; explicitly choose replace"
        }
.into());
    }
    // Older clients cannot silently clear a newly supported choice.
    if let Some(index) = index
        && expense.accrual_type.is_none()
    {
        expense.accrual_type = rows[index].accrual_type;
    }
    if let Some(index) = index
        && expense.category.is_none()
    {
        expense.category = rows[index].category.clone();
    }
    if let Some(index) = index
        && expense.cost_account.is_none()
    {
        expense.cost_account = rows[index].cost_account.clone();
    }
    // A new expense that names no account takes the project's Default Cost Account (STRUCTURE-017).
    if index.is_none() && expense.cost_account.is_none() {
        expense.cost_account = crate::project_record::default_cost_account(doc);
    }
    let value = serde_json::to_value(expense).map_err(|e| e.to_string())?;
    if let Some(index) = index {
        doc.activity_expenses[index] = value;
    } else {
        doc.activity_expenses.push(value);
    }
    Ok(())
}
pub fn remove(doc: &mut ProjectDocument, id: &str) -> Result<()> {
    require_edit(doc)?;
    let index = recognized_rows(doc)?
.iter()
.position(|r| r.id == id)
.ok_or("Unknown Expense ID")?;
    doc.activity_expenses.remove(index);
    Ok(())
}
/// Every expense is readable and names an activity that exists. An Activity ID edit checks this
/// before the carry moves the expenses to the new ID (the carry itself is
/// `activity_clipboard::carry_keyed_records`, the one a Renumber uses).
pub(crate) fn require_known_references(doc: &ProjectDocument) -> Result<()> {
    recognized_rows(doc).map(|_| ())
}
pub fn require_activity_delete(doc: &ProjectDocument, id: &str) -> Result<()> {
    if recognized_rows(doc)?.iter().any(|r| r.activity_id == id) {
        return Err(
            "Remove this activity's expenses explicitly before deleting it; nothing was discarded"
.into(),
);
    }
    Ok(())
}
impl Session {
    pub fn expense_report(&self) -> Result<ExpenseReport> {
        if self.dirty() || self.revision() < 1 {
            return Err("Commit current changes before reporting expenses".into());
        }
        self.expense_report_for_review()
    }
    pub(crate) fn expense_report_for_review(&self) -> Result<ExpenseReport> {
        crate::validate(self.document())?;
        // An imported project's expenses are read as the file types them.
        let typed = crate::adopt::typed_view(self.document());
        let doc = &*typed;
        require_edit(doc)?;
        let categories = sam_domain::expense_categories::recognized_rows(doc)?;
        let cost_accounts = sam_domain::cost_accounts::recognized_rows(doc)?;
        Ok(ExpenseReport {
            kind: "sam_manual_activity_expense_report_v1".into(),
            scope: sam_domain::expenses::SCOPE.into(),
            project_id: doc.input.project.id.clone(),
            current_revision: self.revision(),
            data_date: doc.input.project.data_date.clone(),
            document_sha256: sha256(&json(doc)?),
            state_sha256: sha256(&json(self.state())?),
            engine_source_sha256: sam_engine::source_hash(),
            categories: categories.clone(),
            cost_accounts: cost_accounts.clone(),
            rows: recognized_rows(doc)?
.into_iter()
.map(|input| {
                    let mut row = sam_domain::expenses::calculate(input)?;
                    row.planned_accrual = self.planned_expense_accrual(&row);
                    if let Some(sam_domain::expense_categories::CategoryAssignment::Category {
                        id,
                    }) = &row.input.category
                    {
                        row.category_name = categories
.iter()
.find(|c| c.id == *id)
.map(|c| c.name.clone());
                    }
                    if let Some(sam_domain::cost_accounts::AccountAssignment::Account { id }) =
                        &row.input.cost_account
                    {
                        row.cost_account_name = cost_accounts
.iter()
.find(|c| c.id == *id)
.map(|c| c.name.clone());
                    }
                    Ok(row)
                })
.collect::<Result<_>>()?,
        })
    }
    pub fn export_expenses(&self, path: &std::path::Path) -> Result<()> {
        crate::write_new(path, &json(&self.expense_report()?)?)
    }

    fn planned_expense_accrual(
        &self,
        row: &sam_domain::expenses::ExpenseCostRow,
) -> sam_domain::expenses::PlannedAccrual {
        use sam_domain::expenses::{AccrualType as T, PlannedAccrual as A, PlannedExpenseEvent};
        let key = match row.input.accrual_type {
            None | Some(T::Unspecified) => return A::unavailable("Accrual type is not specified"),
            Some(T::UniformOverActivity) => "early_start_date",
            Some(T::StartOfActivity) => "early_start_date",
            Some(T::EndOfActivity) => "early_end_date",
        };
        let Some(amount) = row.planned.clone() else {
            return A::unavailable("Planned cost is unknown; no dated amount is inferred");
        };
        let Some(activity) = self
.document()
.input
.activities
.iter()
.find(|a| a.id == row.input.activity_id)
        else {
            return A::unavailable("Activity reference is unavailable");
        };
        if activity.status != "not_started"
            || activity.actual_start.is_some()
            || activity.actual_finish.is_some()
            || activity.activity_type != "task_dependent"
        {
            return A::unavailable(
                "Planned accrual supports only unstarted Task Dependent activities without actual dates",
);
        }
        if self.state().accepted_leveling.is_some() {
            return A::unavailable(
                "Accepted leveling is present; expense date basis is unresolved",
);
        }
        let Some(calc) = self
.state()
.calculation
.as_ref()
.filter(|c| crate::current(self.document(), c).unwrap_or(false))
        else {
            return A::unavailable(
                "No current ordinary CPM calculation; Schedule and Commit first",
);
        };
        let mut matches = calc.activities.iter().filter(|r| {
            r.key.project == self.document().input.project.id && r.key.activity == activity.id
        });
        let result = matches.next();
        let value = result.and_then(|r| r.values.get(key));
        if matches.next().is_some() {
            return A::unavailable("Ambiguous calculated activity endpoint");
        }
        let Some(date) = value.filter(|v| {
            chrono::NaiveDateTime::parse_from_str(v, "%Y-%m-%d %H:%M")
.is_ok_and(|d| d.format("%Y-%m-%d %H:%M").to_string() == **v)
        }) else {
            return A::unavailable("Calculated activity endpoint is missing or invalid");
        };
        if row.input.accrual_type == Some(T::UniformOverActivity) {
            let Some(finish) = result.and_then(|r| r.values.get("early_end_date")) else {
                return A::unavailable("Calculated activity finish is missing");
            };
            let Some(calendar) = self.document().input.calendar_by_id(&activity.calendar) else {
                return A::unavailable("Activity calendar is unavailable");
            };
            let Some(hours) = activity.duration_hours.whole() else {
                return A::unavailable("Expense spreading uses whole hours; this duration holds part of an hour");
            };
            return match sam_engine::uniform_planned_expense(
                &row.input,
                calendar,
                hours,
                date,
                finish,
) {
                Ok(distribution) => A {
                    event: None,
                    distribution: Some(distribution),
                    unavailable: None,
                },
                Err(reason) => A::unavailable(&reason),
            };
        }
        A {
            distribution: None,
            event: Some(PlannedExpenseEvent {
                date: date.clone(),
                amount,
                basis: format!("Local ordinary CPM {key}; entire planned cost; not reference-verified"),
            }),
            unavailable: None,
        }
    }
}
