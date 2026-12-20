//! Names that earlier SAM Scheduler versions (0.2.3 to 0.2.6) wrote into workspaces, saved projects, command files and
//! scripts. The current names are neutral; this module is the one place that still knows the earlier spellings, so a
//! workspace or script made by an earlier version opens and runs unchanged.
//!
//! Everything here is read-only compatibility: nothing in SAM writes an earlier name.
use serde_json::Value;
use std::borrow::Cow;

/// JSON object keys: (earlier key, current key).
const KEYS: &[(&str, &str)] = &[
    ("p6_release", "rules_release"),
    ("native_p6", "native_rules"),
    ("p6_conversion_v1", "rules_conversion_v1"),
    ("p6_conversion_v2", "rules_conversion_v2"),
    ("p6_core_writes", "enterprise_core_writes"),
    ("p6_schedule", "source_schedule"),
    ("p6_parity_verified", "source_parity_verified"),
    ("p6", "source_risk"),
    // spellings of the interim public builds
    ("compat_release", "rules_release"),
    ("native_compat", "native_rules"),
    ("compat_conversion_v1", "rules_conversion_v1"),
    ("compat_conversion_v2", "rules_conversion_v2"),
    ("compat_core_writes", "enterprise_core_writes"),
    ("compat_schedule", "source_schedule"),
    ("compat_parity_verified", "source_parity_verified"),
    ("compat", "source_risk"),
];

/// JSON string values that name a profile, a rule set or a command: (earlier value, current value).
const VALUES: &[(&str, &str)] = &[
    ("p6_22_12", "source_22_12"),
    ("p6-22.12-cpm-longest-v3", "source-22.12-cpm-longest-v3"),
    ("p6-xer-single-project-v3", "xer-single-project-v3"),
    ("p6-xml-single-project-v1", "xml-single-project-v1"),
    ("p6-xml-25.12-from-xer-v1", "xml-25.12-from-xer-v1"),
    ("p6-retained-round-trip-v2", "retained-round-trip-v2"),
    ("p6-xer-resource-inspection-v1", "xer-resource-inspection-v1"),
    ("p6-xer-preserved-activity-ids-v1", "xer-preserved-activity-ids-v1"),
    ("p6-xer-preserved-name-edits-v1", "xer-preserved-name-edits-v1"),
    ("p6-notes-to-resources", "source-notes-to-resources"),
    ("p6-resource-feedback", "source-resource-feedback"),
    ("p6-msp-xml-2002-3-v1", "msp-xml-2002-3-v1"),
    ("p6-xlsx-default-template-v1", "xlsx-default-template-v1"),
    ("p6-database-read-preview-v1", "database-read-preview-v1"),
    ("p6-file-dates-v1", "file-dates-v1"),
    ("p6-default", "source-default"),
    // spellings of the interim public builds
    ("compat_22_12", "source_22_12"),
    ("compat-22.12-cpm-longest-v3", "source-22.12-cpm-longest-v3"),
    ("compat-xer-single-project-v3", "xer-single-project-v3"),
    ("compat-xml-single-project-v1", "xml-single-project-v1"),
    ("compat-xml-25.12-from-xer-v1", "xml-25.12-from-xer-v1"),
    ("compat-retained-round-trip-v2", "retained-round-trip-v2"),
    ("compat-xer-resource-inspection-v1", "xer-resource-inspection-v1"),
    ("compat-xer-preserved-activity-ids-v1", "xer-preserved-activity-ids-v1"),
    ("compat-xer-preserved-name-edits-v1", "xer-preserved-name-edits-v1"),
    ("compat-notes-to-resources", "source-notes-to-resources"),
    ("compat-resource-feedback", "source-resource-feedback"),
    ("compat-msp-xml-2002-3-v1", "msp-xml-2002-3-v1"),
    ("compat-xlsx-default-template-v1", "xlsx-default-template-v1"),
    ("compat-database-read-preview-v1", "database-read-preview-v1"),
    ("compat-file-dates-v1", "file-dates-v1"),
    ("compat-default", "source-default"),
];

/// Tagged values: (JSON key that holds the tag, earlier value, current value).
const TAGS: &[(&str, &str, &str)] = &[
    ("command", "convert_to_p6_rules", "convert_to_source_rules"),
    ("family", "primavera", "xer"),
    ("format", "primavera", "xer"),
    ("area", "p6_database", "enterprise_database"),
    ("command", "convert_to_compat_rules", "convert_to_source_rules"),
    ("family", "compat", "xer"),
    ("format", "compat", "xer"),
    ("area", "compat_database", "enterprise_database"),
];

fn candidate(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && matches!((b[0], b[1]), (b'p', b'6') | (b'p', b'r') | (b'c', b'o') | (b'n', b'a') | (b'P', b'6') | (b'T', b'h'))
}

/// The ID an imported calendar had before it was named `Calendar <n>: <name>`.
fn calendar_id(s: &str) -> Option<String> {
    s.strip_prefix("P6 calendar ")
        .or_else(|| s.strip_prefix("The reference scheduler calendar "))
        .map(|rest| format!("Calendar {rest}"))
}

/// Rewrites earlier keys and values in a decoded JSON document to the current ones. Called by the one JSON reader
/// every stored project, command file and saved preview goes through.
pub fn translate(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if map.keys().any(|k| candidate(k)) {
                let renamed: Vec<(String, String)> = map.keys().filter_map(|k| calendar_id(k).map(|n| (k.clone(), n))).collect();
                for (old, new) in renamed {
                    if let Some(v) = map.remove(&old) {
                        map.entry(new).or_insert(v);
                    }
                }
                for (old, new) in KEYS {
                    if map.contains_key(*old) && !map.contains_key(*new) {
                        if let Some(v) = map.remove(*old) {
                            map.insert((*new).to_owned(), v);
                        }
                    }
                }
            }
            for (key, old, new) in TAGS {
                if let Some(Value::String(s)) = map.get_mut(*key) {
                    if s == old {
                        *s = (*new).to_owned();
                    }
                }
            }
            for v in map.values_mut() {
                translate(v);
            }
        }
        Value::Array(items) => {
            for v in items {
                translate(v);
            }
        }
        Value::String(s) => {
            if candidate(s) {
                if let Some(new) = calendar_id(s) {
                    *s = new;
                } else if let Some((_, new)) = VALUES.iter().find(|(old, _)| *old == s.as_str()) {
                    *s = (*new).to_owned();
                }
            }
        }
        _ => {}
    }
}

/// The record number in an imported record's ID, whichever prefix the version that made it used.
pub fn imported_number<'a>(id: &'a str, prefix: &str) -> Option<&'a str> {
    id.strip_prefix(prefix).or_else(|| id.strip_prefix("P6-")).or_else(|| id.strip_prefix("The reference scheduler-"))
}

/// Whether a built-in curve ID, of the current or the earlier spelling, is `id` (`STD-LINEAR`, earlier `P6-LINEAR`).
pub fn standard_curve_id(id: &str) -> Cow<'_, str> {
    match id.strip_prefix("P6-").or_else(|| id.strip_prefix("COMPAT-")) {
        Some(rest) => Cow::Owned(format!("STD-{rest}")),
        None => Cow::Borrowed(id),
    }
}

/// An encoding label of a retained XML source, of the current or the earlier spelling.
pub fn is_xml_source_label(label: &str) -> bool {
    label.starts_with("xml-") || label.starts_with("p6-xml") || label.starts_with("compat-xml")
}

/// The value of an environment variable under its current name, else under the name earlier versions used.
pub fn env_var(current: &str) -> Option<String> {
    // The browser has no process environment: every name is unset there, as on a machine that sets none of them.
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    std::env::var(current).ok().or_else(|| {
        let earlier = match current {
            "SAM_RULES_RELEASE" => ["SAM_P6_RELEASE", "SAM_COMPAT_RELEASE"],
            "SAM_ENABLE_DATABASE_WRITES" => ["SAM_ENABLE_P6_DATABASE_WRITES", "SAM_ENABLE_COMPAT_DATABASE_WRITES"],
            _ => return None,
        };
        earlier.iter().find_map(|name| std::env::var(name).ok())
    })
}

/// Command-line words earlier versions accepted, rewritten to the current ones before the command is read.
pub fn normalise_args(args: &mut [String]) {
    let export_xlsx = args.iter().any(|a| a == "export-xlsx");
    for (i, a) in args.iter_mut().enumerate() {
        let new = match a.as_str() {
            "p6-db" | "compat-db" => "enterprise-db",
            "import-p6" | "import-compat" => "import-source",
            "p6-reports" | "compat-reports" => "source-reports",
            "run-p6-report" | "run-compat-report" => "run-source-report",
            "p6" | "compat" if export_xlsx && i > 0 => "source",
            _ => continue,
        };
        *a = new.to_owned();
    }
}

/// A workbook layout name, of the current or the earlier spelling (`source`, earlier `p6`).
pub fn is_source_layout(name: &str) -> bool {
    name == "source" || name == "p6" || name == "compat"
}

/// The global-data choice `SAM_IMPORT_GLOBAL_DATA` names, of the current or the earlier spelling.
pub fn is_new_database_choice(name: &str) -> bool {
    name == "new-database" || name == "p6-new-database" || name == "compat-new-database"
}

/// An agent operation name under its current spelling (`enterprise_db.*`, earlier `p6_db.*`).
pub fn agent_operation(op: &str) -> Cow<'_, str> {
    match op.strip_prefix("p6_db.").or_else(|| op.strip_prefix("compat_db.")) {
        Some(rest) => Cow::Owned(format!("enterprise_db.{rest}")),
        None => Cow::Borrowed(op),
    }
}

/// Server routes earlier clients still call: (earlier path, current path).
pub const ROUTES: &[(&str, &str)] = &[
    ("/api/v1/admin/p6-import-preview", "/api/v1/admin/source-import-preview"),
    ("/api/v1/admin/p6-import", "/api/v1/admin/source-import"),
    ("/api/v1/admin/compat-import-preview", "/api/v1/admin/source-import-preview"),
    ("/api/v1/admin/compat-import", "/api/v1/admin/source-import"),
];

/// A server route under its current path.
pub fn route(path: &str) -> &str {
    ROUTES.iter().find(|(old, _)| *old == path).map_or(path, |(_, new)| *new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earlier_keys_and_values_read_as_current() {
        let mut v: Value = serde_json::json!({
            "settings": {"p6_release": "22.12", "calculation_rules": "p6_22_12"},
            "native_p6": "created",
            "items": [{"profile": "p6-xer-single-project-v3"}, {"command": "convert_to_p6_rules"}, {"family": "primavera"}],
            "text": "P6-12 stays"
        });
        translate(&mut v);
        assert_eq!(v["settings"]["rules_release"], "22.12");
        assert_eq!(v["settings"]["calculation_rules"], "source_22_12");
        assert_eq!(v["native_rules"], "created");
        assert_eq!(v["items"][0]["profile"], "xer-single-project-v3");
        assert_eq!(v["items"][1]["command"], "convert_to_source_rules");
        assert_eq!(v["items"][2]["family"], "xer");
        assert_eq!(v["text"], "P6-12 stays");
        let mut c: Value = serde_json::json!({"P6 calendar 7: Five Day": {"id": "P6 calendar 7: Five Day"}});
        translate(&mut c);
        assert_eq!(c["Calendar 7: Five Day"]["id"], "Calendar 7: Five Day");
    }

    #[test]
    fn ids_and_words_accept_both_spellings() {
        assert_eq!(imported_number("XER-12", "XER-"), Some("12"));
        assert_eq!(imported_number("P6-12", "XER-"), Some("12"));
        assert_eq!(standard_curve_id("P6-LINEAR"), "STD-LINEAR");
        let mut args = vec!["p6-db".to_owned(), "x".to_owned()];
        normalise_args(&mut args);
        assert_eq!(args[0], "enterprise-db");
    }
}
