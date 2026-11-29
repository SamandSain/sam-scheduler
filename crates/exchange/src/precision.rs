//! Admission of hour counts into SAM's whole-minute fields.
use sam_domain::work_time::{format_minutes, parse_minutes, parse_xer_minutes};
use sam_domain::schedule::{Hours, SignedHours};
use std::collections::BTreeMap;

/// Sign, whole digits and fraction digits without leading or trailing zeros.
fn canonical(text: &str) -> (bool, String, String) {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let whole = whole.trim_start_matches('0');
    let fraction = fraction.trim_end_matches('0');
    let zero = whole.is_empty() && fraction.is_empty();
    (negative && !zero, if whole.is_empty() { "0".into() } else { whole.into() }, fraction.into())
}

/// Whole minutes for the hour count in `text`, or a plain refusal when the text is
/// not exactly what the standard behaviour writes for a whole number of minutes.
pub fn exact_minutes(text: &str, what: &str) -> Result<i64, String> {
    let minutes = parse_minutes(text)?;
    if canonical(text) != canonical(&format_minutes(minutes)) {
        return Err(format!(
            "{what} {text:?} is not a whole number of minutes ({} would be {}). SAM refuses it instead of rounding; nothing was imported.",
            minutes,
            format_minutes(minutes)
));
    }
    Ok(minutes)
}

#[derive(Default)]
pub(crate) struct XerHours {
    rounded: BTreeMap<&'static str, (usize, String)>,
    /// Values finer than SAM's tolerance, read to the nearest minute (`nearest_minute`).
    coarse: BTreeMap<&'static str, (usize, String)>,
    blank_durations: BTreeMap<&'static str, usize>,
    blank_lags: Vec<String>,
}

/// Plain decimal hours (a sign, digits, a point and digits: what the standard behaviour writes) to the nearest whole minute, half a minute
/// up; `None` for any other text. Used where the exact reading refuses a value finer than a minute, so a file the standard behaviour imports
/// is not refused for it; the value is named in a note.
fn nearest_minute(text: &str) -> Option<i64> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() || whole.len() > 12 || !whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit()) {
        return None;
    }
    let fraction = &fraction[..fraction.len().min(18)];
    let scale = 10i128.pow(fraction.len() as u32);
    let whole: i128 = whole.parse().ok()?;
    let part: i128 = if fraction.is_empty() { 0 } else { fraction.parse().ok()? };
    let minutes = i64::try_from(((whole * scale + part) * 60 + scale / 2) / scale).ok()?;
    Some(if negative { -minutes } else { minutes })
}

impl XerHours {
    fn minutes(&mut self, text: &str, field: &'static str) -> Result<i64, String> {
        let (minutes, rounded) = match parse_xer_minutes(text) {
            Ok(read) => read,
            Err(error) => {
                let minutes = nearest_minute(text).ok_or_else(|| format!("{field}: {error}"))?;
                let (count, _) = self.coarse.entry(field).or_insert_with(|| (0, format!("{text} h to {minutes} min")));
                *count += 1;
                return Ok(minutes);
            }
        };
        if rounded {
            let (count, _) = self.rounded.entry(field).or_insert_with(|| (0, format!("{text} h to {minutes} min")));
            *count += 1;
        }
        Ok(minutes)
    }

    pub(crate) fn hours(&mut self, text: &str, field: &'static str) -> Result<Hours, String> {
        let minutes = self.minutes(text, field)?;
        u32::try_from(minutes).map(Hours::from_minutes).map_err(|_| format!("{field} {text:?} is out of range"))
    }

    pub(crate) fn duration(&mut self, text: &str, field: &'static str) -> Result<Hours, String> {
        if text.is_empty() {
            *self.blank_durations.entry(field).or_default() += 1;
            return Ok(Hours::ZERO);
        }
        self.hours(text, field)
    }

    pub(crate) fn lag(&mut self, text: &str, source_id: &str) -> Result<SignedHours, String> {
        const FIELD: &str = "TASKPRED.lag_hr_cnt";
        if text.is_empty() {
            self.blank_lags.push(source_id.to_owned());
            return Ok(SignedHours::ZERO);
        }
        let minutes = self.minutes(text, FIELD)?;
        i32::try_from(minutes).map(SignedHours::from_minutes).map_err(|_| format!("{FIELD} {text:?} is out of range"))
    }

    pub(crate) fn append_notes(self, notes: &mut Vec<String>) {
        for (field, (count, example)) in self.rounded {
            notes.push(format!("{field}: rounded {count} value(s) to whole minutes (for example {example}). SAM's tolerance is 0.0001 minute. The cutoff is unverified."));
        }
        for (field, (count, example)) in self.coarse {
            notes.push(format!("{field}: read {count} value(s) finer than a whole minute to the nearest minute (for example {example}). SAM schedules in whole minutes, so dates that depend on these values can differ from the by up to a minute each; the own rounding of such values is unverified. The original file keeps the exact values."));
        }
        for (field, count) in self.blank_durations {
            notes.push(format!("{field}: read {count} blank duration(s) as zero."));
        }
        if !self.blank_lags.is_empty() {
            let examples = self.blank_lags.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
            notes.push(format!("TASKPRED.lag_hr_cnt: read {} blank lag(s) as zero (relationship IDs include {examples}). The blank-lag behavior is unverified.", self.blank_lags.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_only_the_text_compat_writes_for_whole_minutes() {
        for (text, minutes) in [("8", 480), ("8.000000", 480), ("41.5", 2490), ("0.25", 15), ("0.016667", 1), ("-1.5", -90), ("08", 480), ("8.", 480), ("0.000000", 0), ("-0", 0)] {
            assert_eq!(exact_minutes(text, "x"), Ok(minutes), "{text}");
        }
        for text in ["0.016666", "0.0166667", "0.01666667", "8.33333", "0.01", "1e1", "", ".5", "-"] {
            assert!(exact_minutes(text, "x").is_err(), "{text}");
        }
    }

    #[test]
    fn import_reads_hours_finer_than_a_minute_to_the_nearest_minute_with_a_note() {
        let mut hours = XerHours::default();
        // 0.01 h is 36 seconds: the nearest minute is 1; 8.33333 h is 499.9998 min (within 0.0001 min? no: 0.0002).
        assert_eq!(hours.hours("0.01", "TASK.target_drtn_hr_cnt").unwrap(), Hours::from_minutes(1));
        assert_eq!(hours.hours("8.33333", "TASK.target_drtn_hr_cnt").unwrap(), Hours::from_minutes(500));
        assert_eq!(hours.lag("-0.005", "7").unwrap(), SignedHours::from_minutes(0));
        // Text the standard behaviour never writes is still refused.
        for text in ["1e1", ".5", "-", "8h"] {
            assert!(hours.hours(text, "TASK.target_drtn_hr_cnt").is_err(), "{text}");
        }
        let mut notes = vec![];
        hours.append_notes(&mut notes);
        assert!(notes.iter().any(|n| n.contains("TASK.target_drtn_hr_cnt: read 2 value(s) finer than a whole minute")), "{notes:?}");
    }
}
