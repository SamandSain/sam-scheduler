//! Versioned diagnostic payload inside the existing exact-string result map.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RelationshipConflict {
    pub phase: String,
    pub predecessor: String,
    pub successor: String,
    pub relationship_type: String,
    pub lag_hours: i32,
    pub required: String,
    pub actual: String,
}
impl RelationshipConflict {
    pub fn encode(rows: &[Self]) -> Result<String, String> {
        serde_json::to_string(rows).map_err(|e| e.to_string())
    }
    pub fn message(&self, date: impl Fn(&str) -> String) -> String {
        let endpoint = if self.relationship_type.ends_with('F') {
            "finishes"
        } else {
            "starts"
        };
        format!(
            "{} relationship conflict: {} → {} {} {:+}h; {} {endpoint} {}, needs {} or later.",
            self.phase,
            self.predecessor,
            self.successor,
            self.relationship_type,
            self.lag_hours,
            self.successor,
            date(&self.actual),
            date(&self.required)
)
    }
}
impl crate::ActivityResult {
    pub fn relationship_conflicts(&self) -> Result<Vec<RelationshipConflict>, String> {
        self.values
.get("relationship_conflicts_v1")
.map(|v| {
                serde_json::from_str(v)
.map_err(|e| format!("Invalid relationship diagnostics: {e}"))
            })
.transpose()
.map(Option::unwrap_or_default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicts_roundtrip_formats_endpoints_and_refuses_malformed_payloads() {
        let c = RelationshipConflict {
            phase: "Late".into(),
            predecessor: "A".into(),
            successor: "B".into(),
            relationship_type: "FF".into(),
            lag_hours: -2,
            required: "2026-11-10 17:00".into(),
            actual: "2026-11-09 13:00".into(),
        };
        let raw = RelationshipConflict::encode(std::slice::from_ref(&c)).unwrap();
        let mut row = crate::ActivityResult {
            key: crate::ActivityKey {
                project: "P".into(),
                activity: "A".into(),
            },
            values: std::collections::BTreeMap::from([("relationship_conflicts_v1".into(), raw)]),
        };
        assert_eq!(row.relationship_conflicts().unwrap(), vec![c.clone()]);
        assert!(
            c.message(str::to_owned)
.contains("B finishes 2026-11-09 13:00, needs 2026-11-10 17:00 or later")
);
        row.values.insert(
            "relationship_conflicts_v1".into(),
            "[{\"unknown\":true}]".into(),
);
        assert!(row.relationship_conflicts().is_err());
    }
}
