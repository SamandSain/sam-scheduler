//! Read-only resource/activity usage profile; same local-document guards as the usage spreadsheet it is built on.
use sam_domain::{usage_profile::{Profile, ProfileRequest}, workspace::ProjectDocument};

pub fn role_limits(
    doc: &ProjectDocument,
    request: &sam_domain::usage_grid::Request,
    source: sam_domain::user_preferences::RoleLimitSource,
) -> Result<crate::usage_grid::role_limits::RoleLimits, String> {
    crate::resource_copy::calculate(doc, |doc| crate::usage_grid::role_limits::report(doc, request, source))
}
pub fn report(doc: &ProjectDocument, request: &ProfileRequest) -> Result<Profile, String> {
    report_with(doc, request, sam_domain::user_preferences::RoleLimitSource::default())
}

/// The same profile; a role profile also carries the role's limit from `source` and the buckets over it
///. Read-only: nothing is written.
pub fn report_with(
    doc: &ProjectDocument,
    request: &ProfileRequest,
    source: sam_domain::user_preferences::RoleLimitSource,
) -> Result<Profile, String> {
    crate::resource_copy::calculate(doc, |doc| report_on(doc, request, source))
}
fn report_on(doc: &ProjectDocument, request: &ProfileRequest, source: sam_domain::user_preferences::RoleLimitSource) -> Result<Profile, String> {
    crate::validate(doc)?;
    crate::require_capacity_edit(doc)?;
    if !sam_domain::resource_distribution::present(&doc.input) {
        crate::require_local_assignment_calculation(doc)?;
    }
    let mut profile = sam_engine::usage_profile(doc, request)?;
    if let sam_domain::usage_profile::Subject::Role { role_id } = &request.subject {
        let buckets: Vec<_> = profile.points.iter()
.map(|p| sam_domain::usage_grid::Bucket { start: p.start.clone(), finish: p.finish.clone(), label: p.label.clone() })
.collect();
        let grid = sam_domain::usage_grid::Request { timescale: request.timescale, from: request.from.clone(), to: request.to.clone(), cumulative: false };
        let limits = crate::usage_grid::role_limits::from_buckets(doc, &buckets, &grid, source)?;
        let line = limits.lines.into_iter().find(|l| &l.role_id == role_id).ok_or("Unknown usage profile role")?;
        let over = profile.points.iter().zip(&line.limit_hours)
.map(|(p, limit)| limit.as_deref().is_some_and(|l| above(&p.units_hours, l)))
.collect();
        profile.limit_hours = Some(line.limit_hours);
        profile.over_limit = over;
    }
    Ok(profile)
}

/// Whether the exact value `a` (integer or n/d) is above `b`; false when either cannot be read (integer, n/d or decimal text).
fn above(a: &str, b: &str) -> bool {
    fn parse(v: &str) -> Option<(u128, u128)> {
        match v.split_once('/') {
            Some((n, d)) => Some((n.parse().ok()?, d.parse().ok().filter(|d| *d != 0)?)),
            None => match v.split_once('.') {
                Some((i, f)) if f.len() < 30 => Some((format!("{i}{f}").parse().ok()?, 10u128.checked_pow(f.len() as u32)?)),
                _ => Some((v.parse().ok()?, 1)),
            },
        }
    }
    match (parse(a), parse(b)) {
        (Some((an, ad)), Some((bn, bd))) => an.checked_mul(bd).zip(bn.checked_mul(ad)).is_some_and(|(x, y)| x > y),
        _ => false,
    }
}
