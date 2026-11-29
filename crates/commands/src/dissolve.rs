//! Dissolve an activity (ACTIVITIES-018): remove it and reconnect each of its predecessors to each
//! of its successors, so the logic through it is kept. Shared by SQLite and Axum through the
//! activity-network route. Behaviour follows the 22.12 release help for Edit > Dissolve (documented,
//! not captured: reference cases confirms it); SAM's own rules are written.
use sam_domain::{
    schedule::{Relationship, SignedHours},
    workspace::ProjectDocument,
};
use std::collections::BTreeSet;

/// The largest lag a relationship may carry, in minutes (the same bound AddRelationship enforces).
const MAX_LAG_MINUTES: i64 = 87840 * 60;

/// The relationships that replace the dissolved activity's links, in predecessor-then-successor order.
/// Refuses with nothing changed when the activity is unknown or has no link on either side.
pub(crate) fn reconnections(doc: &ProjectDocument, id: &str, retain_lag: bool) -> Result<Vec<Relationship>, String> {
    if !doc.input.activities.iter().any(|a| a.id == id) {
        return Err("Unknown activity. Nothing was changed.".into());
    }
    let incoming: Vec<&Relationship> = doc.input.relationships.iter().filter(|r| r.successor == id).collect();
    let outgoing: Vec<&Relationship> = doc.input.relationships.iter().filter(|r| r.predecessor == id).collect();
    if incoming.is_empty() || outgoing.is_empty() {
        let side = match (incoming.is_empty(), outgoing.is_empty()) {
            (true, true) => "a predecessor or a successor",
            (true, false) => "a predecessor",
            _ => "a successor",
        };
        return Err(format!(
            "Activity {id} cannot be dissolved: it has no relationship to {side} to reconnect. Use Delete to remove it. Nothing was changed."));
    }
    let mut made: Vec<Relationship> = Vec::new();
    let mut reconnected = BTreeSet::new();
    for pred in &incoming {
        for succ in &outgoing {
            // A link that already joins the two stays as it is; a cycle through the activity is refused by validation.
            if pred.predecessor == succ.successor
                || doc.input.relationships.iter().any(|r| r.predecessor == pred.predecessor && r.successor == succ.successor)
            {
                continue;
            }
            if !reconnected.insert((&pred.predecessor, &succ.successor)) {
                return Err(format!(
                    "Dissolving {id} would create multiple relationships between {} and {}. Nothing was changed.",
                    pred.predecessor, succ.successor,
));
            }
            // The new link starts from the predecessor end the incoming link used and ends at the
            // successor end the outgoing link used, so both driving ends are kept.
            let start = pred.relationship_type.chars().next().unwrap_or('F');
            let end = succ.relationship_type.chars().nth(1).unwrap_or('S');
            let relationship_type = format!("{start}{end}");
            let minutes = if retain_lag {
                i64::from(pred.lag_hours.minutes()) + i64::from(succ.lag_hours.minutes())
            } else {
                0
            };
            if minutes.abs() > MAX_LAG_MINUTES {
                return Err(format!(
                    "Retaining the lags through {id} gives a lag beyond +/-87840 hours between {} and {}. Dissolve without retaining lag, or change a lag first. Nothing was changed.",
                    pred.predecessor, succ.successor));
            }
            made.push(Relationship {
                predecessor: pred.predecessor.clone(),
                successor: succ.successor.clone(),
                relationship_type,
                lag_hours: SignedHours::from_minutes(minutes as i32),
            });
        }
    }
    Ok(made)
}
