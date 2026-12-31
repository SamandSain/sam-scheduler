//! selected assignment.
//!
//! - General: Activity Name, Resource and Role, Cost Account (each a box with its "..." button), then Price / Unit,
//!   Rate Type and Primary Resource. The boxes are the standard read-only lookups (enabled, read only, also without a row, as
//!   reports them); Price / Unit, Rate Type and Primary Resource are greyed until an assignment is selected. A price
//!   typed in Price / Unit becomes the assignment's own price (the standard Override rate source) and Rate Type picks which of
//!   the resource's five prices applies, both through the reviewed pricing command (`Command::SetAssignmentPricing`);
//!   Role's "..." opens Assignment Pricing, where the pricing role is chosen. Cost Account's "..." picks one of the
//!   project's cost accounts (or none) for the assignment, through the reviewed resource route's
//!   `Command::SetResourceCostAccount` (the assignment's cost-account link, `sam_domain::resource_cost_accounts`; the
//!   assignment cost accounts as they are, so there the button is greyed. SAM moves no assignment to another activity
//!   or resource here, so those "..." buttons are greyed.
//! - Planning: the assignment's Budgeted, Actual and Remaining Units, Remaining Units / Time and its actual dates, read
//! - User Defined Fields: the assignment fields (`subject_udf_tab.rs`).
//! - Codes: the assignment's code values (Enterprise > Assignment Codes types) in a grid, with Assign opening the
//!   Assignment Codes window on this assignment.
//!
//! The window's top bar has the standard "Layout: <name>" and "Display" buttons (planner_profiles.rs).
use crate::lang::{told, tr};
use crate::app::App;
use crate::grid_role::GridRole;
use crate::compat_fields;
use crate::project_fields_ui::inplace::above;
use eframe::egui;
use sam_commands::Command;
use sam_domain::{
    assignments::ResourceAssignment,
    costs::Money,
    resource_details::Record,
    subject_udf::Subject,
};

/// The standard Details tabs of the Resource Assignments window, in its order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Planning,
    UserDefinedFields,
    Codes,
}

impl Tab {
    pub const ALL: [(Tab, &'static str); 4] =
        [(Tab::General, "General"), (Tab::Planning, "Planning"), (Tab::UserDefinedFields, "User Defined Fields"), (Tab::Codes, "Codes")];
}

/// What the tabs show for one assignment.
struct Info {
    activity_name: String,
    resource: String,
    role: String,
    /// The price the assignment is priced at for its rate type: its own price, else the resource's.
    price: Option<Money>,
    own_price: bool,
    currency: String,
    price_type: u8,
    rate_role: Option<String>,
    /// The assignment's cost account as the standard behaviour shows it ("ID | Name"), and its ID.
    cost_account: String,
    cost_account_id: Option<String>,
    primary: bool,
    planned: String,
    remaining: String,
    actual: String,
    units_per_time: String,
    actual_start: String,
    actual_finish: String,
    /// resassign-RES1-A1010-Planning).
    budgeted_rate: String,
    original_duration: String,
    remaining_duration: String,
}

fn info(app: &App, activity_id: &str, resource_id: &str) -> Option<Info> {
    let doc = app.session.as_ref()?.document();
    let activity = doc.input.activities.iter().find(|a| a.id == activity_id)?;
    let assignment = activity
.resources
.iter()
.filter_map(|v| ResourceAssignment::read(v).ok())
.find(|r| r.resource_id == resource_id)?;
    let resource = doc.resource_directory.iter().find(|r| r.id == resource_id);
    let resource_name = resource.map_or("", |r| r.name.as_str());
    let pricing = assignment.pricing.clone().unwrap_or_default();
    let price_type = pricing.price_type.clamp(1, 5);
    let details = sam_domain::resource_details::read(doc).unwrap_or_default();
    let role_id = pricing.rate_role.clone().or_else(|| {
        details.iter().find_map(|r| match r {
            Record::RoleAssignment { activity_id: a, resource_id: p, role_id, .. } if a == activity_id && p == resource_id => Some(role_id.clone()),
            _ => None,
        })
    });
    let role = role_id.map_or_else(String::new, |id| {
        let name = details.iter().find_map(|r| match r {
            Record::Role { id: i, name, .. } if *i == id => Some(name.clone()),
            _ => None,
        });
        name.map_or(id.clone(), |name| format!("{id} | {name}"))
    });
    let resource_price = resource.and_then(|r| {
        r.dated_prices.last().and_then(|d| d.price_of_type(price_type).cloned()).or_else(|| r.flat_price_per_hour.clone().filter(|_| price_type == 1))
    });
    let cost_account_id = sam_domain::resource_cost_accounts::read(doc).ok().and_then(|links| {
        links.into_iter().find(|l| l.activity_id == activity_id && l.resource_id == resource_id).map(|l| l.account_id)
    });
    let cost_account = cost_account_id.as_ref().map_or_else(String::new, |id| {
        let name = sam_domain::cost_accounts::recognized_rows(doc).ok()
.and_then(|rows| rows.into_iter().find(|a| a.id == *id)).map(|a| a.name);
        name.map_or_else(|| id.clone(), |name| format!("{id} | {name}"))
    });
    let currency = pricing.override_price_per_hour.as_ref().map(|m| m.currency.clone())
.or_else(|| resource.and_then(|r| r.flat_price_per_hour.as_ref().or_else(|| r.dated_prices.first().map(|p| &p.price_per_hour)).map(|m| m.currency.clone())))
.unwrap_or_default();
    // Budgeted Units / Time: the budgeted units over the activity's original duration (the standard behaviour keeps it as the assignment's
    // target quantity per hour); the fixed rate when the duration is zero.
    let calendar = doc.input.calendar_by_id(&activity.calendar);
    let duration_minutes = i64::from(activity.duration_hours.minutes());
    let budgeted_rate = match assignment.planned_units_hours.trim().parse::<f64>() {
        Ok(units) if duration_minutes > 0 => {
            let rate = units / (duration_minutes as f64 / 60.);
            crate::rate_display::units_per_time(format!("{rate:.6}").trim_end_matches('0').trim_end_matches('.'))
        }
        _ => assignment.fixed_units_per_hour.as_deref().map(crate::rate_display::units_per_time).unwrap_or_default(),
    };
    let original_duration = crate::cell_edit::duration_text(activity.duration_hours, calendar);
    let remaining_duration = crate::cell_edit::duration_text(activity.remaining_duration_hours.unwrap_or(activity.duration_hours), calendar);
    Some(Info {
        activity_name: doc.activity_names.get(activity_id).cloned().unwrap_or_default(),
        resource: if resource_name.is_empty() { resource_id.to_owned() } else { resource_name.to_owned() },
        role,
        own_price: pricing.override_price_per_hour.is_some(),
        price: pricing.override_price_per_hour.clone().or(resource_price),
        currency,
        price_type,
        rate_role: pricing.rate_role.clone(),
        cost_account,
        cost_account_id,
        primary: assignment.primary,
        planned: crate::rate_display::units(&assignment.planned_units_hours),
        remaining: crate::rate_display::units(&assignment.remaining_units_hours),
        actual: crate::rate_display::units(assignment.actual_units_hours.as_deref().unwrap_or("0")),
        units_per_time: assignment.fixed_units_per_hour.as_deref().map(crate::rate_display::units_per_time).unwrap_or_default(),
        actual_start: assignment.actual_start.as_deref().map(|d| crate::gantt::display_date(d, false)).unwrap_or_default(),
        actual_finish: assignment.actual_finish.as_deref().map(|d| crate::gantt::display_date(d, false)).unwrap_or_default(),
        budgeted_rate,
        original_duration,
        remaining_duration,
    })
}

/// Price / Unit as the standard behaviour shows it in its box ("$120.00/h"), in the user's Currency format (fmtsweep).
fn price_shown(price: &Option<Money>) -> String {
    price.as_ref().map_or_else(String::new, |m| format!("{}/h", crate::rate_display::money(&m.currency, &m.amount)))
}

/// A typed Price / Unit: the amount (a currency code or sign, separators and "/h" dropped; a decimal comma when the
/// Currency preference uses one).
fn price_typed(text: &str) -> String {
    let amount = text.split_once('/').map_or(text, |(a, _)| a);
    crate::rate_display::amount_typed(amount)
}

/// The detail tabs for the assignment `app.selected_assignment` names ("activity\nresource").
pub(crate) fn details(app: &mut App, ui: &mut egui::Ui, tab: &mut Tab) {
    crate::kit::rule(ui);
    crate::kit::row(ui, |ui| {
        for (t, caption) in Tab::ALL {
            if crate::theme::tab(ui, *tab == t, caption).clicked() {
                *tab = t;
            }
        }
    });
    // The standard behaviour shows the tabs' fields empty while no assignment is selected: its
    // lookup boxes stay read-only boxes, the other fields are greyed.
    let selected = app.selected_assignment.split_once('\n').map(|(a, r)| (a.to_owned(), r.to_owned()));
    let found = selected.as_ref().and_then(|(a, r)| info(app, a, r));
    let enabled = found.is_some();
    let (activity, resource) = if enabled { selected.unwrap_or_default() } else { Default::default() };
    let info = found.unwrap_or(Info {
        activity_name: String::new(), resource: String::new(), role: String::new(), price: None, own_price: false,
        currency: String::new(), price_type: 1, rate_role: None, cost_account: String::new(), cost_account_id: None,
        primary: false, planned: String::new(),
        remaining: String::new(), actual: String::new(), units_per_time: String::new(), actual_start: String::new(),
        actual_finish: String::new(), budgeted_rate: String::new(), original_duration: String::new(), remaining_duration: String::new(),
    });
    let editable = enabled && app.session.as_ref().is_some_and(|s| sam_commands::require_assignment_edit(s.document(), &activity).is_ok());
    crate::kit::tab_body(ui, |ui| match tab {
        Tab::General => general(app, ui, &activity, &resource, &info, enabled, editable),
        Tab::Planning => {
            ui.add_enabled_ui(enabled, |ui| {
                // The standard Planning tab: three boxes a row, each caption above its box, laid out with the
                // same `above` helper as the General tab and the Projects and WBS Details (project_fields_ui/inplace.rs).
                let remaining_rate = if info.units_per_time.is_empty() { info.budgeted_rate.as_str() } else { info.units_per_time.as_str() };
                for row in [
                    vec![("Budgeted Units", info.planned.as_str()), ("Budgeted Units / Time", info.budgeted_rate.as_str()), ("Original Duration", info.original_duration.as_str())],
                    vec![("Actual Units", info.actual.as_str())],
                    vec![("Remaining Early Units", info.remaining.as_str()), ("Remaining Units / Time", remaining_rate), ("Remaining Duration", info.remaining_duration.as_str())],
                ] {
                    crate::kit::row(ui, |ui| {
                        for (caption, value) in row {
                            above(ui, caption, |ui| compat_fields::shown_field(ui, value, caption, 160.));
                            ui.add_space(crate::layout::SP_LG);
                        }
                    });
                    ui.add_space(crate::layout::SP_SM);
                }
            });
        }
        Tab::UserDefinedFields => {
            app.subject_udf_tab(ui, Subject::Assignment, &(if enabled { sam_domain::assignment_codes::key(&activity, &resource) } else { String::new() }));
        }
        Tab::Codes => codes(app, ui, &activity, &resource, enabled, editable),
    });
}

fn general(app: &mut App, ui: &mut egui::Ui, activity: &str, resource: &str, info: &Info, enabled: bool, editable: bool) {
    let mut pricing: Option<(u8, Option<Money>)> = None;
    let mut open_pricing = false;
    above(ui, "Activity Name", |ui| {
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            compat_fields::shown_field(ui, &info.activity_name, "Activity Name", 560.);
            compat_fields::lookup_button(ui, "Select Activity", false);
        });
    });
    ui.add_space(crate::layout::SP_XS);
    crate::kit::row(ui, |ui| {
        above(ui, "Resource", |ui| {
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                compat_fields::shown_field(ui, &info.resource, "Resource", 300.);
                compat_fields::lookup_button(ui, "Select Resource", false);
            });
        });
        ui.add_space(crate::layout::SP_XL);
        above(ui, "Role", |ui| {
            crate::kit::row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.;
                compat_fields::shown_field(ui, &info.role, "Role", 300.);
                open_pricing = compat_fields::lookup_button(ui, "Select Role", editable);
            });
        });
    });
    ui.add_space(crate::layout::SP_XS);
    // The project's cost accounts for the "..." list (a project that keeps its file keeps the file's links).
    let accounts: Vec<(String, String)> = app.session.as_ref().map(|s| s.document())
.filter(|d| d.source_xer.is_none() && d.original_source_xer.is_none() && sam_commands::require_cost_edit(d).is_ok())
.and_then(|d| sam_domain::cost_accounts::recognized_rows(d).ok())
.map(|rows| rows.into_iter().map(|a| (a.id.clone(), format!("{} | {}", a.id, a.name))).collect())
.unwrap_or_default();
    let mut picked_account: Option<Option<String>> = None;
    above(ui, "Cost Account", |ui| {
        crate::kit::row(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.;
            compat_fields::shown_field(ui, &info.cost_account, "Cost Account", 300.);
            ui.add_enabled_ui(editable && !accounts.is_empty(), |ui| {
                ui.menu_button("...", |ui| {
                    if ui.add_enabled(info.cost_account_id.is_some(), crate::kit::cmd("(none)")).clicked() {
                        picked_account = Some(None);
                        ui.close();
                    }
                    for (id, label) in &accounts {
                        if ui.add_enabled(info.cost_account_id.as_ref() != Some(id), egui::Button::new(told(label.as_str()))).clicked() {
                            picked_account = Some(Some(id.clone()));
                            ui.close();
                        }
                    }
                })
.response
.accessible_name(tr("Select Cost Account"))
.on_hover_text(tr("Select Cost Account"));
            });
        });
    });
    if let Some(account_id) = picked_account {
        let result = app
.review_resource_changes(vec![Command::SetResourceCostAccount {
                activity_id: activity.to_owned(),
                resource_id: resource.to_owned(),
                account_id,
            }])
.map(|()| "Assignment cost account ready to review.".to_owned());
        app.report(result);
    }
    ui.add_space(crate::layout::SP_XS);
    crate::kit::row(ui, |ui| {
        ui.add_enabled_ui(enabled, |ui| {
            above(ui, "Price / Unit", |ui| {
                if let Some(typed) = compat_fields::commit_field(ui, ("assignment-price", activity, resource), &price_shown(&info.price), "Price / Unit", 160., editable) {
                    let amount = price_typed(&typed);
                    let price = (!amount.is_empty()).then(|| Money { currency: info.currency.clone(), amount });
                    pricing = Some((info.price_type, price));
                }
            });
            ui.add_space(crate::layout::SP_XL);
            above(ui, "Rate Type", |ui| {
                let titles = crate::rate_display::rate_types();
                let mut chosen = info.price_type;
                ui.add_enabled_ui(editable, |ui| {
                    egui::ComboBox::from_id_salt(("assignment-rate-type", activity, resource))
.selected_text(if enabled { titles[usize::from(chosen) - 1].clone() } else { String::new() })
.width(180.)
.show_ui(ui, |ui| {
                            for (i, title) in titles.iter().enumerate() {
                                ui.selectable_value(&mut chosen, i as u8 + 1, told(title.as_str()));
                            }
                        })
.response
.accessible_name(tr("Rate Type"));
                });
                if chosen != info.price_type {
                    let own = info.own_price.then(|| info.price.clone()).flatten();
                    pricing = Some((chosen, own));
                }
            });
            ui.add_space(crate::layout::SP_XL);
            let mut primary = info.primary;
            let toggled = ui.add_enabled(editable, egui::Checkbox::new(&mut primary, tr("Primary Resource"))).changed();
            if toggled {
                let result = app
.review_resource_changes(vec![Command::SetPrimaryResource {
                        activity_id: activity.to_owned(),
                        resource_id: primary.then(|| resource.to_owned()),
                    }])
.map(|()| "Primary resource change ready to review.".to_owned());
                app.report(result);
            }
        });
    });
    if let Some((price_type, own)) = pricing {
        // An own price replaces the role's prices (the standard Rate Source Override); a cleared one goes back to the role or the
        // resource.
        let rate_role = if own.is_some() { None } else { info.rate_role.clone() };
        let result = app
.review_resource_changes(vec![Command::SetAssignmentPricing {
                activity_id: activity.to_owned(),
                resource_id: resource.to_owned(),
                price_type,
                override_price_per_hour: own,
                rate_role,
            }])
.map(|()| "Assignment pricing ready to review.".to_owned());
        app.report(result);
    }
    if open_pricing {
        app.open_assignment_pricing(activity, resource);
    }
}

/// The Codes tab: the assignment's values of the assignment code types, with Assign.
fn codes(app: &mut App, ui: &mut egui::Ui, activity: &str, resource: &str, enabled: bool, editable: bool) {
    use sam_domain::structure_codes::{Codes, Subject as CodeSubject};
    let key = sam_domain::assignment_codes::key(activity, resource);
    let rows: Vec<(String, String)> = app.session.as_ref().and_then(|s| {
        let doc = s.document();
        let codes = Codes::read(doc).ok()?;
        let held = sam_domain::assignment_codes::view(doc, &codes)
.into_iter()
.find(|r| r.activity_id == activity && r.resource_id == resource)?;
        Some(held.values.iter().map(|(code_id, value_id)| {
            let kind = codes.types.iter().find(|t| t.subject == CodeSubject::Assignment && t.id == *code_id);
            let code = kind.map_or_else(|| code_id.clone(), |t| if t.name.is_empty() { t.id.clone() } else { t.name.clone() });
            let value = kind.and_then(|t| t.values.iter().find(|v| v.id == *value_id)).map_or_else(|| value_id.clone(), |v| format!("{} | {}", v.id, v.name));
            (code, value)
        }).collect())
    }).unwrap_or_default();
    crate::layout::table_grid(("assignment-codes", key.as_str())).num_columns(2).striped(true).min_col_width(160.).show(ui, |ui| {
        crate::theme::strong(ui, tr("Assignment Code"));
        crate::theme::strong(ui, tr("Code Value"));
        ui.end_row();
        for (code, value) in &rows {
            ui.label(code);
            ui.label(value);
            ui.end_row();
        }
    }).as_grid(ui, "Codes");
    if ui.add_enabled(enabled && editable && !app.lan.active(), crate::kit::cmd("Assign")).clicked() {
        app.open_dialog(crate::dialogs::Dialog::AssignmentCodes { manager: Box::new(crate::assignment_codes_ui::Manager::assign(key)) });
    }
}
