//! Check 13, the critical path length index: (path length + float to the finish target) / path length, in working days of
//! the project's default calendar. The path length runs from the data date to the project finish; the float is the time
//! from the project finish to the finish target, positive when the finish is earlier. The target date is the project's
//! Must Finish By, otherwise its project baseline's finish. The index is 0.95 or more to pass, to two decimals. Without
//! a target, or when the path has no length, the check is not counted and says why.
use super::report::*;
use super::texts::{self, days};
use super::{Baseline, Ctx, norm, round2};

pub(super) const NO_TARGET: &str = "no finish target";
pub(super) const NO_LENGTH: &str = "the path has no length";

pub(super) fn run(ctx: &Ctx, baseline: &Baseline) -> (Check, IndexDetail) {
    let detail = detail(ctx, baseline);
    let words = &texts::WORDS[12];
    let (state, counted, counted_text, result_text) = match (&detail.not_counted_reason, detail.path_length_days, detail.float_days, detail.passed) {
        (None, Some(length), Some(float), Some(passed)) => (
            if passed { State::Pass } else { State::Fail },
            Some(length.round().max(0.0) as u64),
            // r28 walk A8: the sum as it is worked out, "(51 - 10) / 51 days" (it read "51 - 10 days").
            format!("({} {} {}) / {} days", days(length), if float < 0.0 { '-' } else { '+' }, days(float.abs()), days(length)),
            detail.index_text.clone(),
),
        _ => (State::NotCounted, None, String::new(), String::new()),
    };
    let reason = detail.not_counted_reason.clone();
    let check = Check {
        number: 13,
        id: words.id.into(),
        name: words.name.into(),
        what_counted: "(path + float to the target) / path".into(),
        counted,
        total: None,
        counted_text,
        result_text,
        target_text: format!("{INDEX_TARGET:.2} or more"),
        state,
        state_text: super::state_text(state, reason.as_deref()),
        not_counted_reason: reason.clone(),
        item_unit: "activities".into(),
        items_note: String::new(),
        activities: vec![],
        relationships: vec![],
        means: words.means.into(),
        how_to_fix: detail.how_to_fix.clone(),
        headline: format!("13 · {}: {}", words.name, detail.headline),
        deliberate_count: 0,
        fix_first_rank: None,
    };
    (check, detail)
}

pub(super) fn detail(ctx: &Ctx, baseline: &Baseline) -> IndexDetail {
    let words = &texts::WORDS[12];
    let data_date = norm(&ctx.doc.input.project.data_date);
    let from_text = date_text(&data_date);
    let footnote = "Working days on the project's default calendar. The target is the Must Finish By, otherwise the baseline's finish; with neither, the index is not counted and says so.".to_owned();
    let not_counted = |reason: &str, finish: Option<&String>, target: Option<(&str, &String)>| IndexDetail {
        path_length_days: None,
        from_date: data_date[..10].to_owned(),
        to_date: finish.map(|f| f[..10].to_owned()),
        from_to_text: finish.map(|f| format!("{from_text} to {}", date_text(f))).unwrap_or_default(),
        float_days: None,
        target_date: target.map(|(_, d)| d[..10].to_owned()),
        target_date_text: target.map(|(_, d)| date_text(d)),
        target_source: target.map(|(s, _)| s.to_owned()),
        float_note: String::new(),
        index: None,
        index_text: String::new(),
        sum_text: String::new(),
        target: INDEX_TARGET,
        passed: None,
        headline: format!("not counted: {reason}"),
        explanation: words.means.into(),
        how_to_fix: if reason == texts::NOT_SCHEDULED {
            texts::NOT_SCHEDULED_FIX.into()
        } else if reason == NO_TARGET {
            "Set the project's Must Finish By (Project > Dates), or assign the approved schedule as the project baseline (Project > Assign Baselines...), then choose Run Again.".into()
        } else {
            words.how_to_fix.into()
        },
        footnote: footnote.clone(),
        not_counted_reason: Some(reason.to_owned()),
    };
    if ctx.calc.is_none() {
        return not_counted(texts::NOT_SCHEDULED, None, None);
    }
    let Some(finish) = ctx.project_finish() else { return not_counted("the project has no finish date", None, None) };
    let target = match ctx.doc.input.project.must_finish_by.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => Some(("Must Finish By", norm(d))),
        None => baseline.finish.clone().map(|d| ("the project baseline's finish", d)),
    };
    let Some((source, target_date)) = target else { return not_counted(NO_TARGET, Some(&finish), None) };
    let target_ref = Some((source, &target_date));
    let length = match ctx.working_days(&data_date, &finish) {
        Ok(v) => v,
        Err(e) => return not_counted(&format!("the path could not be measured ({e})"), Some(&finish), target_ref),
    };
    if length <= 0.0 {
        return not_counted(NO_LENGTH, Some(&finish), target_ref);
    }
    let float = match ctx.working_days(&finish, &target_date) {
        Ok(v) => v,
        Err(e) => return not_counted(&format!("the float could not be measured ({e})"), Some(&finish), target_ref),
    };
    let index = round2((length + float) / length);
    let passed = index >= INDEX_TARGET;
    let sign = if float < 0.0 { '-' } else { '+' };
    let source_word = if source == "Must Finish By" { "Must Finish By" } else { "Project baseline finish" };
    IndexDetail {
        path_length_days: Some(length),
        from_date: data_date[..10].to_owned(),
        to_date: Some(finish[..10].to_owned()),
        from_to_text: format!("{from_text} to {}", date_text(&finish)),
        float_days: Some(float),
        target_date: Some(target_date[..10].to_owned()),
        target_date_text: Some(date_text(&target_date)),
        target_source: Some(source.to_owned()),
        float_note: format!("{source_word} {}", date_text(&target_date)),
        index: Some(index),
        index_text: format!("{index:.2}"),
        sum_text: format!("({} {} {}) / {}", days(length), if sign == '-' { '-' } else { '+' }, days(float.abs()), days(length)),
        target: INDEX_TARGET,
        passed: Some(passed),
        headline: format!("{index:.2}, target {INDEX_TARGET:.2} or more"),
        explanation: words.means.into(),
        how_to_fix: if passed { "Nothing to fix: the longest path has the float it needs against the finish target.".into() } else { words.how_to_fix.into() },
        footnote,
        not_counted_reason: None,
    }
}
