//! N19: descriptions on an activity's primary and secondary constraints, with who changed each and when (the 26.10 release,
//! "descriptions on primary and secondary constraints, with who changed them and when"). Built from the standard
//! release notes; unconfirmed until SAM is compared with the 26.10 release.
//!
//! A description is an activity detail record (`sam_constraint_description_v1`, ActivityDetails family) keyed by
//! Activity ID and slot, so renames, renumbers and cut-and-paste carry it like other activity-keyed records. It is
//! written only by `set_activity_constraints` (SetActivityConstraints and every single-constraint command reach it),
//! inside a reviewed stage that holds the ActivityDetails authority. Rules (SAM's reading of the release note;
//! each is unverified):
//! - A description exists only while its slot holds a constraint. Clearing a slot, or a primary change that drops a
//!   secondary that no longer pairs, removes that slot's description.
//! - A request's description `None` keeps the slot's description; an empty text clears it; other text sets it.
//! - Who and when are recorded when the description text is set or changed, not when only the constraint's type or
//!   date changes. A cleared description leaves no record.
//! - The actor is the server's signed-in account on a shared project (`with_actor`) and SAM_ACTOR or the operating
//!   system user on a standalone one; the time is the staging time in UTC. Preview identities leave both out
//!   (`sam_domain::activity_details::neutral_audit`), so a Commit that restages later still matches its Preview.
//! - Descriptions never change schedule math.
use crate::Result;
use sam_domain::activity_details::{self, ConstraintSlot, Record, CONSTRAINT_DESCRIPTION_KIND};
use sam_domain::workspace::ProjectDocument;
use std::cell::RefCell;

/// Who changes something, and when where that is said too: an app that makes a change the server has saved already (live_steps.rs)
/// writes the server's time, not its own.
#[derive(Clone)]
pub struct Actor { pub name: String, pub at: Option<String> }

thread_local! {
    static ACTOR: RefCell<Option<Actor>> = const { RefCell::new(None) };
}

/// Run `f` with `actor` recorded as the one who changes constraint descriptions (the server's signed-in account).
pub fn with_actor<T>(actor: &str, f: impl FnOnce() -> T) -> T {
    as_actor(Actor { name: actor.to_owned(), at: None }, f)
}

/// `with_actor`, with the time of the change (`now`).
pub fn as_actor<T>(actor: Actor, f: impl FnOnce() -> T) -> T {
    let previous = ACTOR.with(|a| a.replace(Some(actor)));
    let result = f();
    ACTOR.with(|a| *a.borrow_mut() = previous);
    result
}

/// The account `with_actor` set on this thread, if any. The command stack carries it onto its worker thread, where
/// commands run, so a shared project records the signed-in account and not the server's operating system user.
pub(crate) fn actor_override() -> Option<Actor> {
    ACTOR.with(|a| a.borrow().clone())
}

/// Who a description change is recorded against.
pub fn actor() -> String {
    ACTOR.with(|a| a.borrow().as_ref().map(|a| a.name.clone())).unwrap_or_else(crate::local_actor)
}

/// The time a change made now is recorded with.
pub fn now() -> String {
    if let Some(at) = ACTOR.with(|a| a.borrow().as_ref().and_then(|a| a.at.clone())) { return at; }
    // The workspace builds chrono without its `clock` feature, so the time comes from the standard library.
    chrono::DateTime::<chrono::Utc>::from(sam_domain::clock::system_time_now()).format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn is_description_of(row: &serde_json::Value, activity: &str, slot: Option<ConstraintSlot>) -> bool {
    row.get("kind").and_then(serde_json::Value::as_str) == Some(CONSTRAINT_DESCRIPTION_KIND)
        && row.get("activity_id").and_then(serde_json::Value::as_str) == Some(activity)
        && slot.is_none_or(|slot| row.get("slot").and_then(serde_json::Value::as_str) == Some(slot.name()))
}

/// After `activity`'s constraints were rewritten: `held[i]` says whether slot i holds a constraint now and
/// `requested[i]` is the description the request gave for it (`None` keeps the current one). Only description
/// records are touched; every other activity detail stays byte for byte.
pub(crate) fn reconcile(doc: &mut ProjectDocument, activity: &str, held: [bool; 2], requested: [Option<&str>; 2]) -> Result<()> {
    let wants_text = requested.iter().flatten().any(|text| !text.trim().is_empty());
    if !wants_text && !doc.activity_details.iter().any(|row| is_description_of(row, activity, None)) {
        return Ok(());
    }
    if wants_text && (doc.source_xer.is_some() || doc.original_source_xer.is_some()) {
        return Err(activity_details::CONSTRAINT_DESCRIPTION_SOURCE_REFUSAL.into());
    }
    for slot in [ConstraintSlot::Primary, ConstraintSlot::Secondary] {
        let i = slot.index();
        let current = doc.activity_details.iter().position(|row| is_description_of(row, activity, Some(slot)));
        let text = requested[i];
        if !held[i] {
            if text.is_some_and(|t| !t.trim().is_empty()) {
                return Err(format!("A {0} constraint description needs a {0} constraint", slot.name()));
            }
            if let Some(at) = current {
                doc.activity_details.remove(at);
            }
            continue;
        }
        match text {
            None => {}
            Some(t) if t.trim().is_empty() => {
                if let Some(at) = current {
                    doc.activity_details.remove(at);
                }
            }
            Some(t) => {
                let unchanged = current.is_some_and(|at| {
                    doc.activity_details[at].get("description").and_then(serde_json::Value::as_str) == Some(t)
                });
                if unchanged {
                    continue;
                }
                let record = Record::ConstraintDescription {
                    activity_id: activity.to_owned(),
                    slot,
                    description: t.to_owned(),
                    changed_by: actor(),
                    changed_at: now(),
                };
                let value = serde_json::to_value(&record).map_err(|e| e.to_string())?;
                match current {
                    Some(at) => doc.activity_details[at] = value,
                    None => doc.activity_details.push(value),
                }
            }
        }
    }
    activity_details::validate(doc)
}

/// Drop a deleted activity's constraint descriptions (they describe constraints deleted with it).
pub(crate) fn forget(doc: &mut ProjectDocument, activity: &str) {
    doc.activity_details.retain(|row| !is_description_of(row, activity, None));
}

/// One activity's descriptions and their audit, for the CLI and API (`[primary, secondary]`).
pub fn of_activity(doc: &ProjectDocument, activity: &str) -> Result<[Option<(String, String, String)>; 2]> {
    if !doc.activity_details.iter().any(|row| is_description_of(row, activity, None)) {
        return Ok([None, None]);
    }
    let records = activity_details::read(doc)?;
    Ok([ConstraintSlot::Primary, ConstraintSlot::Secondary].map(|slot| {
        activity_details::constraint_description(&records, activity, slot)
.map(|v| (v.description.to_owned(), v.changed_by.to_owned(), v.changed_at.to_owned()))
    }))
}
