//! Resource, role, rate and assignment tables (ROLES, RSRC, RSRCROLE, RSRCRATE,
//! ROLERATE, TASKRSRC). Their rows and refusals are built by `resource_export.rs`,
//! which keeps its own interface; this module only places them in the file.
//! Edited by: RES-PRIMARY (assignment side) and any later resource bundle.
use super::{Ctx, Record};

pub(super) fn shift(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.shifts.clone())
}
pub(super) fn shiftper(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.shift_periods.clone())
}
pub(super) fn roles(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.roles.clone())
}
/// export's; the dictionary export has no assignments to be used by).
pub(super) fn all_roles(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.roles.clone())
}
pub(super) fn all_role_rates(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.role_rates.clone())
}
pub(super) fn rsrc(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.resources.clone())
}
pub(super) fn rsrcrole(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.resource_roles.clone())
}
pub(super) fn rsrcrate(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.rates.clone())
}
pub(super) fn rolerate(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.role_rates.clone())
}
pub(super) fn taskrsrc(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.assignments.clone())
}
pub(super) fn rsrccurvdata(ctx: &Ctx) -> Result<Vec<Record>, String> {
    Ok(ctx.resources.curves.clone())
}
