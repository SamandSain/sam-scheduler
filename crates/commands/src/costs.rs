use crate::{Result, require_resource_directory_edit};
use sam_domain::{costs::Money, currencies::Dictionary, workspace::ProjectDocument};
pub fn require_edit(doc: &ProjectDocument) -> Result<()> {
    if doc.source_xer.is_some() && !sam_exchange::msp_xml::is_xml_origin(doc) {
        return Err("Costs accept local documents only; retained source schedule stays unchanged".into());
    }
    require_resource_directory_edit(doc)
}
/// The edit gate of expenses, expense categories and cost accounts. An imported project is edited like any other: its
/// file's records are typed into the document first (`adopt`), and these records do not depend on the retained schedule
///, so the retained-source refusal of the cost hub does not apply to them.
pub fn require_family_edit(doc: &ProjectDocument) -> Result<()> {
    if crate::adopt::eligible(doc) {
        return Ok(());
    }
    require_edit(doc)
}
/// The edit gate of a resource's own prices: an imported project whose resources are typed into the
/// document (the session types them before the edit) is edited like a local one, and its export writes the changed
/// RSRCRATE cells into the file's own rows; what cannot be written there is refused by `resource_writeback`.
fn require_rate_edit(doc: &ProjectDocument) -> Result<()> {
    if crate::adopt::eligible(doc) && crate::resource_copy::adopted(doc) {
        return require_resource_directory_edit(doc);
    }
    require_edit(doc)
}
pub fn set_price(doc: &mut ProjectDocument, id: &str, price: Option<Money>) -> Result<()> {
    require_rate_edit(doc)?;
    let r = doc
.resource_directory
.iter_mut()
.find(|r| r.id == id)
.ok_or("Unknown Resource ID")?;
    if r.mspdi_rates.is_some() {
        return Err("Update the Microsoft Project rate sheet to change its prices".into());
    }
    r.flat_price_per_hour = price;
    Ok(())
}
pub fn set_actual(
    doc: &mut ProjectDocument,
    activity: &str,
    resource: &str,
    cost: Option<Money>,
) -> Result<()> {
    require_edit(doc)?;
    crate::require_assignment_edit(doc, activity)?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity)
.ok_or("Unknown activity")?;
    let v = a
.resources
.iter_mut()
.find(|v| v.get("resource_id").and_then(serde_json::Value::as_str) == Some(resource))
.ok_or("Resource is not assigned to this activity")?;
    let obj = v.as_object_mut().ok_or("Malformed assignment")?;
    if let Some(cost) = cost {
        obj.insert(
            "actual_cost".into(),
            serde_json::to_value(cost).map_err(|e| e.to_string())?,
);
    } else {
        obj.remove("actual_cost");
    }
    Ok(())
}

/// The role's dated price rows as assignment price rows (Rate Source = Role). A role with no price rows is refused,
/// because an assignment priced from it would have no price on any date.
pub fn role_price_rows(doc: &ProjectDocument, role: &str) -> Result<Vec<sam_domain::dated_costs::DatedPrice>> {
    use sam_domain::resource_details::{self, Record};
    let rows = resource_details::editable(doc)?;
    if !rows.iter().any(|r| matches!(r, Record::Role { id, .. } if id == role)) {
        return Err(format!("Unknown role {role}"));
    }
    let rates = rows
.iter()
.find_map(|r| match r {
            Record::RoleRates { role_id, rates } if role_id == role => Some(rates),
            _ => None,
        })
.filter(|rates| !rates.is_empty())
.ok_or_else(|| format!("Role {role} has no prices; enter them in Enterprise > Roles > Prices first"))?;
    Ok(rates
.iter()
.map(|rate| sam_domain::dated_costs::DatedPrice {
            effective: rate.effective.clone(),
            price_per_hour: rate.price_per_hour.clone(),
            other_prices: rate.other_prices.clone(),
            max_units_per_hour: rate.max_units_per_hour.clone(),
        })
.collect())
}

/// Copy a role's current price rows into every assignment priced from it (called after the role's prices are saved).
pub fn refresh_role_priced_assignments(doc: &mut ProjectDocument, role: &str) -> Result<()> {
    let rows = role_price_rows(doc, role).unwrap_or_default();
    for activity in &mut doc.input.activities {
        for value in &mut activity.resources {
            let Some(mut pricing) = value
.get("pricing")
.and_then(|p| serde_json::from_value::<sam_domain::assignments::AssignmentPricing>(p.clone()).ok())
            else {
                continue;
            };
            if pricing.rate_role.as_deref() != Some(role) {
                continue;
            }
            pricing.role_prices = rows.clone();
            if let Some(obj) = value.as_object_mut() {
                if pricing.role_prices.is_empty() {
                    // The role lost its prices: the assignment falls back to its resource's rates.
                    pricing.rate_role = None;
                }
                if pricing.is_default() {
                    obj.remove("pricing");
                } else {
                    obj.insert("pricing".into(), serde_json::to_value(pricing).map_err(|e| e.to_string())?);
                }
            }
        }
    }
    Ok(())
}

/// Choose which price type prices an assignment and, optionally, a price of its own that replaces the
/// resource's rates. Price type 1 with no override is the default and removes the stored choice.
pub fn set_pricing(
    doc: &mut ProjectDocument,
    activity: &str,
    resource: &str,
    price_type: u8,
    override_price: Option<Money>,
    rate_role: Option<String>,
) -> Result<()> {
    require_edit(doc)?;
    crate::require_assignment_edit(doc, activity)?;
    let role_prices = match &rate_role {
        Some(role) => role_price_rows(doc, role)?,
        None => Vec::new(),
    };
    let pricing = sam_domain::assignments::AssignmentPricing {
        price_type,
        override_price_per_hour: override_price,
        rate_role,
        role_prices,
    };
    pricing.validate()?;
    let a = doc
.input
.activities
.iter_mut()
.find(|a| a.id == activity)
.ok_or("Unknown activity")?;
    let v = a
.resources
.iter_mut()
.find(|v| v.get("resource_id").and_then(serde_json::Value::as_str) == Some(resource))
.ok_or("Resource is not assigned to this activity")?;
    let obj = v.as_object_mut().ok_or("Malformed assignment")?;
    if pricing.is_default() {
        obj.remove("pricing");
    } else {
        obj.insert("pricing".into(), serde_json::to_value(pricing).map_err(|e| e.to_string())?);
    }
    Ok(())
}

pub fn set_dated_prices(
    doc: &mut ProjectDocument,
    id: &str,
    prices: Vec<sam_domain::dated_costs::DatedPrice>,
) -> Result<()> {
    require_rate_edit(doc)?;
    let r = doc
.resource_directory
.iter_mut()
.find(|r| r.id == id)
.ok_or("Unknown Resource ID")?;
    if r.mspdi_rates.is_some() {
        return Err("Update the Microsoft Project rate sheet to change its prices".into());
    }
    // Max Units/Time of the rate rows is the resource's dated capacity: when every row states it, the capacity
    // table is written from the rows (same effective dates), so usage and leveling read one source. A flat
    // capacity and a Max Units/Time on rate rows cannot both stand.
    if prices.iter().any(|row| row.max_units_per_hour.is_some()) {
        if prices.iter().any(|row| row.max_units_per_hour.is_none()) {
            return Err("Max Units/Time must be stated on every rate row of a table or on none".into());
        }
        if r.capacity_units_per_hour.is_some() {
            return Err("Max Units/Time on rate rows replaces a flat capacity; clear the flat capacity first".into());
        }
        r.dated_capacities = prices
.iter()
.map(|row| sam_domain::resource_usage::DatedCapacity {
                effective: row.effective.clone(),
                units_per_hour: row.max_units_per_hour.clone().unwrap_or_default(),
            })
.collect();
    } else if r.dated_prices.iter().any(|row| row.max_units_per_hour.is_some()) {
        // The old rows' Max Units/Time goes with them.
        r.dated_capacities.clear();
    }
    r.dated_prices = prices;
    Ok(())
}

pub(crate) fn set_mspdi_rates(doc: &mut ProjectDocument, id: &str, sheet: sam_domain::mspdi::RateSheet) -> Result<()> {
    require_edit(doc)?;
    let r = doc.resource_directory.iter_mut().find(|r| r.id == id).ok_or("Unknown Resource ID")?;
    if r.mspdi_rates.is_none() || r.shift.is_some() {
        return Err("Choose a resource with a Microsoft Project rate sheet".into());
    }
    let (flat, dated) = sheet.sam_prices(r.resource_type)?;
    r.flat_price_per_hour = flat;
    r.dated_prices = dated;
    r.mspdi_rates = Some(sheet);
    Ok(())
}

pub fn dated_costs(doc: &ProjectDocument) -> Result<sam_domain::dated_costs::DatedCostReport> {
    dated_costs_in(doc, None)
}

/// Dated costs read against the currency dictionary (unknown currencies refused; a mixed-currency at-completion
/// is added in the base currency).
pub fn dated_costs_with_dictionary(
    doc: &ProjectDocument,
    dictionary: &Dictionary,
) -> Result<sam_domain::dated_costs::DatedCostReport> {
    dated_costs_in(doc, Some(dictionary))
}

fn dated_costs_in(
    doc: &ProjectDocument,
    dictionary: Option<&Dictionary>,
) -> Result<sam_domain::dated_costs::DatedCostReport> {
    crate::validate(doc)?;
    require_edit(doc)?;
    crate::require_local_assignment_calculation(doc)?;
    Ok(sam_domain::dated_costs::DatedCostReport {
        kind: "sam_dated_remaining_costs_v1".into(),
        document_sha256: sam_domain::sha256(&serde_json::to_vec(doc).map_err(|e| e.to_string())?),
        engine_source_sha256: sam_engine::source_hash(),
        project_id: doc.input.project.id.clone(),
        data_date: doc.input.project.data_date.clone(),
        scope: sam_domain::dated_costs::SCOPE.into(),
        assignments: match dictionary {
            Some(d) => sam_engine::dated_resource_costs_in(&doc.input, &doc.settings, &doc.resource_directory, d)?,
            None => sam_engine::dated_resource_costs(&doc.input, &doc.settings, &doc.resource_directory)?,
        },
    })
}

/// Attach the flat cost rows to calculated results, read against the currency dictionary.
pub fn attach_with_dictionary(
    doc: &ProjectDocument,
    results: &mut [sam_domain::ActivityResult],
    dictionary: &Dictionary,
) -> Result<()> {
    sam_engine::attach_costs_in(&doc.input, &doc.resource_directory, results, dictionary)
}

/// Every money amount stored in the document as (where, currency): resource prices, dated prices, assignment
/// actual costs, expenses and material prices. Found by shape (an object with a currency and an amount), so a
/// record added later is covered without a change here.
pub fn stored_currencies(doc: &ProjectDocument) -> Vec<(String, String)> {
    fn walk(path: &str, v: &serde_json::Value, out: &mut Vec<(String, String)>) {
        match v {
            serde_json::Value::Object(map) => {
                if let (Some(serde_json::Value::String(c)), Some(serde_json::Value::String(_))) =
                    (map.get("currency"), map.get("amount"))
                {
                    out.push((path.to_string(), c.clone()));
                }
                for (k, child) in map {
                    walk(&format!("{path}/{k}"), child, out);
                }
            }
            serde_json::Value::Array(items) => {
                for (i, child) in items.iter().enumerate() {
                    walk(&format!("{path}[{i}]"), child, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for r in &doc.resource_directory {
        if let Ok(v) = serde_json::to_value(r) {
            walk(&format!("Resource {}", r.id), &v, &mut out);
        }
    }
    for a in &doc.input.activities {
        for (i, v) in a.resources.iter().enumerate() {
            walk(&format!("Activity {} assignment {}", a.id, i + 1), v, &mut out);
        }
    }
    for (i, v) in doc.activity_expenses.iter().enumerate() {
        walk(&format!("Expense {}", i + 1), v, &mut out);
    }
    for (i, v) in doc.resource_details.iter().enumerate() {
        walk(&format!("Resource detail {}", i + 1), v, &mut out);
    }
    out
}

/// Plain-words lines for stored money whose currency is not in the dictionary (empty when all are known).
pub fn unknown_currency_lines(doc: &ProjectDocument, dictionary: &Dictionary) -> Vec<String> {
    stored_currencies(doc)
.into_iter()
.filter(|(_, c)| !dictionary.knows(c))
.map(|(at, c)| format!("{at} uses {c}, which is not in the currency dictionary."))
.collect()
}

fn require_known(dictionary: &Dictionary, money: &Option<Money>) -> Result<()> {
    money.as_ref().map_or(Ok(()), |m| m.validate_in(dictionary).map_err(Into::into))
}

/// The money a command would store must name a currency in the dictionary; refused before anything is staged.
pub fn require_command_currencies(command: &crate::Command, dictionary: &Dictionary) -> Result<()> {
    match command {
        crate::Command::SetResourcePrice { price, .. } => require_known(dictionary, price),
        crate::Command::SetDatedResourcePrices { prices, .. } => prices
.iter()
.try_for_each(|p| p.price_per_hour.validate_in(dictionary).map_err(Into::into)),
        crate::Command::SetAssignmentActualCost { cost, .. } => require_known(dictionary, cost),
        crate::Command::SetMspdiResourceRates { sheet, .. } => {
            require_known(dictionary, &Some(Money { currency: sheet.currency.clone(), amount: "0".into() }))
        }
        crate::Command::SetAssignmentPricing { override_price_per_hour, .. } => require_known(dictionary, override_price_per_hour),
        _ => Ok(()),
    }
}

impl crate::Session {
    /// `execute`, but money in a cost command must name a currency in the dictionary (Administration >
    /// Currencies). Nothing is staged when it does not.
    pub fn execute_with_dictionary(&mut self, command: crate::Command, dictionary: &Dictionary) -> Result<()> {
        require_command_currencies(&command, dictionary)?;
        // A material record's price currency and, when the dictionary lists units, its units are checked the same way.
        if let crate::Command::EditResourceDetails { edit } = &command {
            crate::resource_details::apply_with_dictionary(&mut self.document().clone(), edit.clone(), dictionary)?;
        }
        self.execute(command)
    }
}

impl crate::Session {
    /// `export_xer` for a SAM-native project, with CURRTYPE and UMEASURE written from the currency dictionary
    /// (ADMINISTRATION-015 part 3). The export currency is the dictionary's base. An imported project writes
    /// its retained source's own tables, so it is refused here.
    pub fn export_xer_with_dictionary(
        &self,
        path: &std::path::Path,
        exported_on: &str,
        dictionary: &Dictionary,
) -> Result<sam_exchange::project_export::ExportReport> {
        crate::validate(self.document())?;
        if self.document().source_xer.is_some() {
            return Err("An imported project keeps its retained source's own currency tables; export it with the ordinary XER export.".into());
        }
        let mut export = sam_exchange::project_export::export_with_dictionary(self.document(), exported_on, &dictionary.base, dictionary)?;
        crate::write_new(path, &export.bytes)?;
        Ok(export.report)
    }
}
