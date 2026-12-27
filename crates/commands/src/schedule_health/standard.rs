//! The published 14-point standard, read from its own text (DCMA-EA PAM 200.1, July 2012, section 4; the page is live, so what it
//! calls "the 14 standard checks" has to be that). Check Schedule keeps its own defaults, some stricter and some looser. Health uses
//! The standard's limit for every target the planner left at Check Schedule's default, and the planner's own where they changed it.
//! It also counts three checks as the standard does: a date that work may not go past is a hard constraint too (5), a schedule that
//! carries no resources at all is not failed for it (10), and only work due by the data date can be missed (11).
use super::{Baseline, Ctx, constraint_text, norm, settings_index, target_text};
use sam_domain::check_schedule::Settings;
use sam_domain::schedule::Activity;
use sam_engine::PrimaryKind;

pub(crate) struct Target {
    /// "5% or less", "90% or more", "none allowed"; the planner's own as Check Schedule says it ("under 1%").
    pub text: String,
    /// The number alone.
    pub number: String,
    /// The planner changed it in Check Schedule Parameters.
    pub own: bool,
}

fn same(a: &str, b: &str) -> bool {
    match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.trim() == b.trim(),
    }
}

/// The target of check `number` (1 to 11 and 14).
pub(crate) fn target(number: u32, settings: &Settings, defaults: &Settings) -> Target {
    let index = settings_index(number);
    let saved = settings.targets[index].trim();
    if !same(saved, &defaults.targets[index]) {
        return Target { text: target_text(index, saved), number: saved.to_owned(), own: true };
    }
    let (number, text) = match number {
        2 | 7 | 9 | 10 => ("0", "none allowed".to_owned()),
        4 => ("90", format!("{}% or more", 90)),
        14 => ("0.95", format!("{} or more", 0.95)),
        _ => ("5", format!("{}% or less", 5)),
    };
    Target { text, number: number.into(), own: false }
}

pub(crate) fn passes(number: u32, count: usize, total: usize, target: &Target) -> Option<bool> {
    if total == 0 {
        return None;
    }
    if target.own {
        // "None" of something passes when there is none; Check Schedule's "less than 0%" never can.
        if !matches!(number, 4 | 14) && same(&target.number, "0") {
            return Some(count == 0);
        }
        return crate::check_schedule::check_target(settings_index(number), count, total, &target.number);
    }
    let (count, total) = (count as f64, total as f64);
    Some(match number {
        2 | 7 | 9 | 10 => count == 0.0,
        4 => count * 100.0 >= 90.0 * total,
        14 => count >= 0.95 * total,
        _ => count * 100.0 <= 5.0 * total,
    })
}

/// A constraint that holds work to a date or forbids it to go past one.
pub(crate) fn hard(kind: PrimaryKind) -> bool {
    use PrimaryKind::*;
    matches!(kind, MandatoryStart | MandatoryFinish | StartOn | FinishOn | StartOnOrBefore | FinishOnOrBefore)
}

/// The hard constraint of an unfinished activity, in words. A start that has happened is held by nothing any more.
pub(crate) fn hard_text(a: &Activity) -> Option<String> {
    use PrimaryKind::*;
    let started = a.status != "not_started";
    constraint_text(a, |kind| hard(kind) && !(started && matches!(kind, MandatoryStart | StartOn | StartOnOrBefore))).map(|(_, text)| text)
}

fn work(a: &Activity) -> bool {
    !matches!(a.activity_type.as_str(), "wbs_summary" | "level_of_effort")
}
fn task(a: &Activity) -> bool {
    work(a) && !matches!(a.activity_type.as_str(), "start_milestone" | "finish_milestone")
}

/// Check Schedule's row counted as the standard counts it.
pub(crate) fn row(ctx: &Ctx, number: u32, row: &crate::CheckRow, baseline: &Baseline) -> crate::CheckRow {
    let mut row = row.clone();
    if row.unavailable.is_some() {
        return row;
    }
    let activities = &ctx.doc.input.activities;
    match number {
        5 => {
            row.failing_activities = activities.iter().filter(|a| a.status != "completed" && work(a) && hard_text(a).is_some()).map(|a| a.id.clone()).collect();
            row.count = row.failing_activities.len();
        }
        10 => {
            if row.total > 0 && row.count == row.total {
                row.unavailable = Some(super::texts::NOT_LOADED.into());
                return row;
            }
            let open = |id: &str| ctx.activity(id).is_some_and(|a| a.status != "completed");
            row.failing_activities.retain(|id| open(id));
            row.count = row.failing_activities.len();
            row.total = activities.iter().filter(|a| a.status != "completed" && task(a)).count();
        }
        11 if baseline.assigned => {
            let data_date = norm(&ctx.doc.input.project.data_date);
            let due = |a: &&Activity| task(a) && baseline.finishes.get(&a.id).is_some_and(|planned| *planned <= data_date);
            row.total = activities.iter().filter(due).count();
            row.failing_activities =
                activities.iter().filter(due).filter(|a| ctx.finish_of(a).is_some_and(|finish| finish > baseline.finishes[&a.id])).map(|a| a.id.clone()).collect();
            row.count = row.failing_activities.len();
        }
        _ => {}
    }
    row
}
