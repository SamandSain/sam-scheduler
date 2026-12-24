//! A project as a reader gets it who does not see everything (sam_domain::privileges removes the values; the project documentation).
//!
//! Parts of a project repeat the rest of it in a form that removal does not reach. The file it came from holds the costs once
//! more (sam_exchange::reader_source). A baseline, and a leveling of several projects, hold whole projects written out as text.
//! And checksums and fingerprints speak of what was there before. All of that is brought in line here.
use crate::{Result, input_fingerprint, json};
use sam_domain::{baselines::ShownBaseline, privileges::{Visibility, redact_value}, sha256, summaries, workspace::{ProjectDocument, ScheduleTransition, XerSource}};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// Finishes `answer`, any answer of the server from which `redact_value` has already removed what `visibility` hides. An
/// error means the answer must not be sent.
pub fn finish(answer: &mut Value, visibility: &Visibility) -> Result<()> {
    if visibility.is_full() { return Ok(()); }
    written_out(answer, visibility)?;
    let mut renamed = BTreeMap::new();
    sources(answer, visibility, &mut renamed)?;
    if !renamed.is_empty() { follow(answer, &renamed); }
    fingerprints(answer)
}

fn text(value: &Value) -> Result<String> { serde_json::to_string(value).map_err(|error| error.to_string()) }

/// Projects written out as text inside the answer: each is read, has the same taken out of it, and is written out again. Text
/// with nothing to hide in it stays as it was, letter for letter.
fn written_out(value: &mut Value, visibility: &Visibility) -> Result<()> {
    match value {
        Value::Object(map) => {
            if let Some(Value::String(snapshot)) = map.get("snapshot_json") {
                if let Some(cut) = baseline(snapshot, visibility)? {
                    let shown = ShownBaseline { id: sha256(snapshot.as_bytes()), sha256: sha256(cut.as_bytes()) };
                    map.insert("snapshot_json".into(), Value::String(cut));
                    map.insert("shown".into(), serde_json::to_value(shown).map_err(|error| error.to_string())?);
                }
                return Ok(());
            }
            map.values_mut().try_for_each(|inner| written_out(inner, visibility))
        }
        Value::Array(rows) => rows.iter_mut().try_for_each(|inner| written_out(inner, visibility)),
        Value::String(held) if held.starts_with(['{', '[']) => {
            let Ok(mut inner) = serde_json::from_str::<Value>(held) else { return Ok(()) };
            let before = inner.clone();
            redact_value(&mut inner, visibility);
            finish(&mut inner, visibility)?;
            if inner != before { *held = text(&inner)?; }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// A baseline's snapshot without what is hidden, or None when nothing in it is. A snapshot that cannot be read is not sent.
fn baseline(snapshot: &str, visibility: &Visibility) -> Result<Option<String>> {
    let mut inner: Value = serde_json::from_str(snapshot).map_err(|_| "A baseline could not be read to take out what this reader may not see.")?;
    let before = inner.clone();
    redact_value(&mut inner, visibility);
    written_out(&mut inner, visibility)?;
    let mut renamed = BTreeMap::new();
    sources(&mut inner, visibility, &mut renamed)?;
    if inner == before { return Ok(None); }
    follow(&mut inner, &renamed);
    let Some(content) = inner.as_object_mut() else { return Err("A baseline does not hold a project.".into()) };
    // Leveled dates are checked by leveling the whole project again. The server has them right, so they become the dates.
    if let Some(Value::Object(mut leveled)) = content.remove("leveled") && let Some(Value::Object(dates)) = content.get_mut("calculation") {
        dates.insert("activities".into(), leveled.remove("activities").unwrap_or_default());
        match leveled.remove("scheduled_finish") { Some(finish) => { dates.insert("project_finish_v1".into(), finish); } None => { dates.remove("project_finish_v1"); } }
    }
    // A baseline is held to the letter of what it was calculated from, not to what today's SAM reads in it.
    if content.get("calculation").is_some_and(Value::is_object) {
        let part = |key: &str| content.get("document").and_then(|document| document.get(key)).filter(|part| !part.is_null()).map_or(Ok(None), |part| text(part).map(Some));
        let input = format!("[{},{}]", part("input")?.unwrap_or_default(), part("resource_directory")?.unwrap_or_else(|| "[]".into()));
        let settings = part("settings")?.unwrap_or_default();
        if let Some(Value::Object(dates)) = content.get_mut("calculation") {
            dates.insert("input_sha256".into(), Value::String(sha256(input.as_bytes())));
            dates.insert("settings_sha256".into(), Value::String(sha256(settings.as_bytes())));
        }
    }
    text(&inner).map(Some)
}

fn is_source(map: &Map<String, Value>) -> bool { map.len() == 3 && map.contains_key("encoding") && map.contains_key("sha256") && map.get("bytes").is_some_and(Value::is_string) }

fn sources(value: &mut Value, visibility: &Visibility, renamed: &mut BTreeMap<String, String>) -> Result<()> {
    match value {
        Value::Object(map) if is_source(map) => {
            let source: XerSource = serde_json::from_value(value.clone()).map_err(|error| error.to_string())?;
            let shown = sam_exchange::reader_source::for_reader(&source, visibility)?;
            if shown.sha256 == source.sha256 { return Ok(()); }
            renamed.insert(source.sha256, shown.sha256.clone());
            *value = serde_json::to_value(shown).map_err(|error| error.to_string())?;
            Ok(())
        }
        Value::Object(map) => map.values_mut().try_for_each(|inner| sources(inner, visibility, renamed)),
        Value::Array(rows) => rows.iter_mut().try_for_each(|inner| sources(inner, visibility, renamed)),
        _ => Ok(()),
    }
}

/// Records that name the file by its checksum name it by the new one.
fn follow(value: &mut Value, renamed: &BTreeMap<String, String>) {
    match value {
        Value::String(text) if text.len() == 64 => if let Some(now) = renamed.get(text.as_str()) { text.clone_from(now); },
        Value::Object(map) => map.values_mut().for_each(|inner| follow(inner, renamed)),
        Value::Array(rows) => rows.iter_mut().for_each(|inner| follow(inner, renamed)),
        _ => {}
    }
}

/// The saved dates, a leveling and a stored summary are each kept with the fingerprint of what they belong to. With the new
/// ones the project passes every check that SAM makes when it opens one, because costs do not move a date. Without its
/// resources it may not, so the reader's app does not repeat those checks (`Session::from_server_view`).
fn fingerprints(value: &mut Value) -> Result<()> {
    match value {
        Value::Object(map) => {
            let kept = |map: &Map<String, Value>| ["calculation", "prior_options_schedule_v1", "accepted_leveling"].iter().any(|key| map.get(*key).is_some_and(Value::is_object));
            // A project that this SAM cannot read as one is not opened by the reader's SAM either; nothing in it is secret by now.
            if kept(map) && let Some(document) = map.get("document").and_then(|document| serde_json::from_value::<ProjectDocument>(document.clone()).ok()) {
                let input = input_fingerprint(&document)?;
                for path in ["/calculation", "/prior_options_schedule_v1/calculation"] {
                    if let Some(Value::Object(dates)) = inside(map, path) { calculated_from(dates, &document, &input)?; }
                }
                if let Some(proposal) = inside(map, "/accepted_leveling/proposal") { leveled_from(proposal, &sha256(&json(&document)?))?; }
            }
            if map.get("kind").and_then(Value::as_str) == Some(summaries::KIND) && map.contains_key("values_sha256") && let Some(values) = map.get("values") {
                let now = summaries::values_sha256(values)?;
                map.insert("values_sha256".into(), Value::String(now));
            }
            map.values_mut().try_for_each(fingerprints)
        }
        Value::Array(rows) => rows.iter_mut().try_for_each(fingerprints),
        _ => Ok(()),
    }
}

fn inside<'a>(map: &'a mut Map<String, Value>, path: &str) -> Option<&'a mut Value> {
    let (key, rest) = path[1..].split_once('/').unwrap_or((&path[1..], ""));
    let part = map.get_mut(key)?;
    if rest.is_empty() { Some(part) } else { part.pointer_mut(&format!("/{rest}")) }
}

fn calculated_from(dates: &mut Map<String, Value>, document: &ProjectDocument, input: &str) -> Result<()> {
    dates.insert("input_sha256".into(), Value::String(input.to_owned()));
    // Scheduling itself changed some activities: what it began with has a fingerprint too.
    let Some(transition) = dates.get_mut("transition_v1").filter(|transition| transition.is_object()) else { return Ok(()) };
    let began: ScheduleTransition = serde_json::from_value(transition.clone()).map_err(|error| error.to_string())?;
    let mut before = document.clone();
    for activity in &mut before.input.activities {
        if let Some(prior) = began.before_activities.get(&activity.id) { *activity = prior.clone(); }
    }
    transition["before_input_sha256"] = Value::String(input_fingerprint(&before)?);
    Ok(())
}

/// The request a leveling was made with names the project by its checksum, and the result names both.
fn leveled_from(proposal: &mut Value, whole: &str) -> Result<()> {
    let Some(mut request) = proposal.get("request_json").and_then(Value::as_str).and_then(|request| serde_json::from_str::<Value>(request).ok()).filter(Value::is_object) else { return Ok(()) };
    if request.get("document_sha256").is_some() { request["document_sha256"] = Value::String(whole.to_owned()); }
    let request = text(&request)?;
    if let Some(Value::Object(report)) = proposal.get_mut("report") {
        report.insert("document_sha256".into(), Value::String(whole.to_owned()));
        report.insert("request_sha256".into(), Value::String(sha256(request.as_bytes())));
    }
    proposal["request_json"] = Value::String(request);
    Ok(())
}
