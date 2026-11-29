//! Qualification harness (C5): compares SAM's traced Longest Path membership with the
//! driving-path flag in a retained 22.12 release export, activity by activity.
//! It runs only when LP_LIST (a JSON list of retained receipts) and LP_OUT are set.
//! SAM's membership is read before the admission guard through the engine's probe, so the
//! saved result is never changed. The input pins (sha256) are checked before comparing.
use sam_exchange::{TextEncoding, project_import};
use serde_json::{Value, json};
use std::collections::BTreeMap;

const DATE_AND_FLOAT_FIELDS: &[&str] = &[
    "early_start_date", "early_end_date", "late_start_date", "late_end_date",
    "remain_drtn_hr_cnt", "total_float_hr_cnt", "free_float_hr_cnt",
];

/// task_code -> driving_path_flag of the TASK table of an XER export.
fn compat_flags(bytes: &[u8]) -> BTreeMap<String, String> {
    let text: String = bytes.iter().map(|&b| b as char).collect();
    let (mut table, mut fields) = (String::new(), vec![]);
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        match cells[0] {
            "%T" => table = cells.get(1).unwrap_or(&"").to_string(),
            "%F" => fields = cells[1..].iter().map(|s| s.to_string()).collect(),
            "%R" if table == "TASK" => {
                let at = |name: &str| fields.iter().position(|f| f == name).and_then(|i| cells.get(i + 1)).copied();
                if let (Some(code), Some(flag)) = (at("task_code"), at("driving_path_flag")) {
                    out.insert(code.to_string(), flag.to_string());
                }
            }
            _ => {}
        }
    }
    out
}

fn sha(bytes: &[u8]) -> String {
    // Minimal SHA-256 so the harness needs no new dependency.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
        0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
        0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
        0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
        0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
        0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
        0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];
    let mut m = bytes.to_vec();
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&((bytes.len() as u64) * 8).to_be_bytes());
    for chunk in m.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7].wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let mj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(mj);
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    h.iter().map(|x| format!("{x:08X}")).collect()
}

fn one(row: &Value) -> Value {
    let read = |key: &str, pin: &str| -> Result<Vec<u8>, String> {
        let bytes = std::fs::read(row[key].as_str().unwrap()).map_err(|e| format!("{key}: {e}"))?;
        if sha(&bytes) != row[pin].as_str().unwrap().to_uppercase() {
            return Err(format!("{key} does not match its pinned sha256"));
        }
        Ok(bytes)
    };
    let mut result = json!({"case": row["case"], "input_sha256": row["input_sha256"], "activities": row["activities"]});
    let run = || -> Result<Value, String> {
        let input = read("input", "input_sha256")?;
        let export = read("output", "output_sha256")?;
        let flags = compat_flags(&export);
        let ctx = project_import::ImportContext {
            automatic_scheduling: false,
            level_during_scheduling: false,
            recalculate_assignment_costs: false,
            admin_use_assigned_calendar_conversions: true,
        };
        let preview = project_import::preview_source(input, TextEncoding::Windows1252, ctx)?;
        let (project, settings) = (&preview.document.input, &preview.document.settings);
        if settings.critical_method != "longest_path" {
            return Err(format!("imported critical method is {}", settings.critical_method));
        }
        let calculated = sam_engine::compat::with_longest_probe(|| sam_engine::calculate(project, settings))?;
        let mut total = settings.clone();
        total.critical_method = "total_float".into();
        let by_total = sam_engine::calculate(project, &total)?;
        let total_rows: BTreeMap<_, _> = by_total.iter().map(|a| (&a.key, &a.values)).collect();
        let (mut matched, mut mismatches, mut guard_admitted, mut missing) = (0, vec![], true, 0);
        let mut why = String::new();
        let mut changed_date_or_float = Vec::new();
        let mut sam_driving = BTreeMap::new();
        for a in &calculated {
            guard_admitted &= !a.values.contains_key("sam_longest_path_probe_v1");
            for &field in DATE_AND_FLOAT_FIELDS {
                let total_value = total_rows.get(&a.key).and_then(|values| values.get(field));
                if a.values.get(field) != total_value {
                    changed_date_or_float.push(json!({"activity": a.key.activity, "field": field}));
                }
            }
            if let Some(ids) = a.values.get(sam_engine::compat::driving_flag::DRIVING_PREDS_KEY) {
                sam_driving.insert(a.key.activity.as_str(), sam_engine::compat::driving_flag::driving_predecessors(ids));
            }
            if let Some(r) = a.values.get("sam_longest_path_reason_v1") {
                why = r.clone();
            }
            let sam = a.values.get("sam_longest_path_probe_v1").or(a.values.get("sam_longest_path_v1")).map(String::as_str) == Some("Y");
            let Some(compat) = flags.get(&a.key.activity) else {
                missing += 1;
                continue;
            };
            if (compat == "Y") == sam {
                matched += 1;
            } else {
                mismatches.push(json!({"activity": a.key.activity, "sam": sam, "compat": compat == "Y"}));
            }
        }
        // The 22.12 release TASKPRED in these exports has no per-link driving flag.
        // Preserve SAM's predecessor identities for native relationship controls.
        Ok(json!({
            "reason": why, "guard_admits_today": guard_admitted,
            "compared": matched + mismatches.len(), "matches": matched,
            "mismatch_count": mismatches.len(), "mismatches": mismatches,
            "activities_missing_in_export": missing,
            "date_or_float_changes_from_total": changed_date_or_float,
            "sam_driving_predecessors": sam_driving,
            "compat_relationship_driving_flags_observed": 0
        }))
    };
    match run() {
        Ok(details) => {
            result.as_object_mut().unwrap().extend(details.as_object().unwrap().clone());
        }
        Err(e) => result["error"] = json!(e),
    }
    result
}

#[test]
fn longest_path_cases() {
    let (Ok(list), Ok(out)) = (std::env::var("LP_LIST"), std::env::var("LP_OUT")) else { return };
    let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
    let results: Vec<Value> = rows.iter().map(one).collect();
    std::fs::write(out, serde_json::to_vec_pretty(&results).unwrap()).unwrap();
}
