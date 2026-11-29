// Setup-only helper for contract tests. Seeding that touches resource-owned data cannot use
// the generic Session route any more, so the refused command is replayed through the reviewed
// stage that owns it (resource Preview/Commit staging, or the activity-network staging for
// clipboard commands): the same staging both the CLI and LAN routes use. Reviewed WBS and
// calendar families are admitted the way the other contract tests already do, with
// allow_direct_family_editing (the desktop's accepted exception). Commands the generic route
// still accepts run exactly as before. Assertions never use this helper.
use sam_commands::{activity_network, lan::ProjectRevision, resource_network, Session};
use serde_json::{json, Value};

pub fn run(s: &mut Session, v: Value) {
    try_run(s, v.clone()).unwrap_or_else(|e| panic!("{v}: {e}"));
}
pub fn try_run(s: &mut Session, v: Value) -> Result<(), String> {
    s.allow_direct_family_editing();
    let before = ProjectRevision { revision: s.revision(), state: s.state().clone() };
    let command = serde_json::from_value(v.clone()).map_err(|e| e.to_string())?;
    match s.execute(command) {
        Err(e) if e.contains("Preview and Commit") || e.contains("reviewed") => {
            // detail edits have no resource-network staging, but the desktop reviews them this way).
            if let Ok(sam_commands::ReviewRoute::Review(preview)) = s.route_for_review(serde_json::from_value(v.clone()).map_err(|x| x.to_string())?) {
                s.apply_review_preview(preview)?;
                s.allow_direct_family_editing();
                return Ok(());
            }
            // Generic Link/UpsertActivity have precise reviewed-network equivalents.
            let v = match v["command"].as_str() {
                Some("link") => json!({"command":"add_relationship","predecessor":v["predecessor"],"successor":v["successor"],"relationship_type":"FS","lag_hours":0}),
                Some("upsert_activity") => json!({"command":"upsert_activity_precise","previous_id":v["previous_id"],"id":v["id"],"name":v["name"],"wbs":v["wbs"],"duration_hours":v["duration_hours"],"activity_type":null}),
                _ => v,
            };
            let request = json!({"expected_revision": s.revision(), "changes": [v], "schedule": false});
            let staged = match serde_json::from_value::<resource_network::Request>(request.clone()) {
                Ok(r) => resource_network::stage(before.clone(), &r),
                Err(_) => serde_json::from_value::<activity_network::Request>(request)
.map_err(|x| x.to_string())
.and_then(|r| activity_network::stage(before.clone(), &r)),
            }
.map_err(|x| format!("{e}; reviewed stage: {x}"))?;
            *s = staged;
            s.allow_direct_family_editing();
            Ok(())
        }
        other => other,
    }
}
