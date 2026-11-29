//! The LDIF provisioning plan (ADMINISTRATION-018, SAM's own specification): which entries add an account, which
//! update one, which change nothing, which cannot be used, and which previously imported accounts are missing
//! from the incoming list. Pure: the database layer supplies the existing accounts and applies the selection.
use super::ldif::{Entry, Unreadable};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Mapping {
    /// The attribute whose value is the SAM account name.
    #[serde(default = "default_account_attr")]
    pub(crate) account: String,
    /// The attribute for the display name.
    #[serde(default = "default_name_attr")]
    pub(crate) display_name: String,
    /// The attribute for the e-mail address.
    #[serde(default = "default_mail_attr")]
    pub(crate) email: String,
}
fn default_account_attr() -> String { "uid".into() }
fn default_name_attr() -> String { "cn".into() }
fn default_mail_attr() -> String { "mail".into() }
impl Default for Mapping {
    fn default() -> Self { Self { account: default_account_attr(), display_name: default_name_attr(), email: default_mail_attr() } }
}

/// What to do with accounts an earlier import made that this list no longer holds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Missing {
    /// List them in the Preview; change nothing.
    #[default]
    Report,
    /// Disable them (never the last usable administrator).
    Disable,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct DefaultGrant {
    pub(crate) project_id: String,
    pub(crate) profile: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LdifRequest {
    pub(crate) ldif: String,
    #[serde(default)]
    pub(crate) mapping: Mapping,
    /// The project role a new account starts with (the "default profile"); absent means no project role.
    #[serde(default)]
    pub(crate) default_grant: Option<DefaultGrant>,
    #[serde(default)]
    pub(crate) missing: Missing,
    /// The account names to apply (adds, updates and, with `missing: disable`, disables). Absent means every
    /// add and update, and every missing account when `missing` is `disable`.
    #[serde(default)]
    pub(crate) selected: Option<Vec<String>>,
}

/// One account as the database holds it, for matching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Existing {
    pub(crate) account_id: String,
    pub(crate) display_name: Option<String>,
    pub(crate) email: Option<String>,
    pub(crate) from_ldif: bool,
    pub(crate) disabled: bool,
    pub(crate) deleted: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Fields {
    pub(crate) display_name: Option<String>,
    pub(crate) email: Option<String>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Add { pub(crate) account_id: String, pub(crate) dn: String, pub(crate) fields: Fields, pub(crate) selected: bool }
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Update { pub(crate) account_id: String, pub(crate) dn: String, pub(crate) before: Fields, pub(crate) after: Fields, pub(crate) selected: bool }
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Same { pub(crate) account_id: String, pub(crate) dn: String }
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Rejected { pub(crate) dn: String, pub(crate) line: usize, pub(crate) reason: String }
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub(crate) struct Gone { pub(crate) account_id: String, pub(crate) disabled: bool, pub(crate) will_disable: bool }

#[derive(Clone, Debug, Serialize, PartialEq, Eq, Default)]
pub(crate) struct Plan {
    pub(crate) adds: Vec<Add>,
    pub(crate) updates: Vec<Update>,
    pub(crate) unchanged: Vec<Same>,
    pub(crate) rejected: Vec<Rejected>,
    pub(crate) missing: Vec<Gone>,
}

const MAX_FIELD: usize = 200;

fn clean(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|v| !v.is_empty()).map(|v| v.chars().filter(|c| !c.is_control()).take(MAX_FIELD).collect())
}

/// The plan for `entries` against `existing`. Deterministic: groups are in account-name order. `selected`, when
/// given, marks which adds, updates and disables the commit applies; the Preview shows the marks.
pub(crate) fn plan(entries: &[Entry], unreadable: &[Unreadable], mapping: &Mapping, existing: &[Existing], missing: Missing, selected: Option<&BTreeSet<String>>) -> Plan {
    let by_lower: BTreeMap<String, &Existing> = existing.iter().map(|e| (e.account_id.to_lowercase(), e)).collect();
    let chosen = |name: &str| selected.is_none_or(|set| set.iter().any(|s| s.eq_ignore_ascii_case(name)));
    let mut out = Plan::default();
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for bad in unreadable {
        out.rejected.push(Rejected { dn: String::new(), line: bad.line, reason: bad.reason.clone() });
    }
    for entry in entries {
        let mut reject = |reason: String| out.rejected.push(Rejected { dn: entry.dn.clone(), line: entry.line, reason });
        let Some(name) = clean(entry.first(&mapping.account)) else {
            reject(format!("the entry has no {} value, so it has no account name", mapping.account));
            continue;
        };
        if !crate::accounts::valid_name(&name) {
            reject(format!("\"{name}\" is not a valid SAM account name (1 to 64 letters, digits, dot, dash, underscore or at sign, starting with a letter or digit)"));
            continue;
        }
        if let Some(first) = seen.get(&name.to_lowercase()) {
            reject(format!("the account name {name} repeats the entry {first}, ignoring letter case"));
            continue;
        }
        seen.insert(name.to_lowercase(), entry.dn.clone());
        let fields = Fields { display_name: clean(entry.first(&mapping.display_name)), email: clean(entry.first(&mapping.email)) };
        match by_lower.get(&name.to_lowercase()) {
            None => out.adds.push(Add { selected: chosen(&name), account_id: name, dn: entry.dn.clone(), fields }),
            Some(held) if held.deleted => reject(format!("the deleted SAM account name {} is reserved for history", held.account_id)),
            Some(held) => {
                let before = Fields { display_name: held.display_name.clone(), email: held.email.clone() };
                if before == fields && held.from_ldif {
                    out.unchanged.push(Same { account_id: held.account_id.clone(), dn: entry.dn.clone() });
                } else {
                    // Equal values on an account no import made are still an update: it records the source, so a later
                    // list can see the account missing.
                    out.updates.push(Update { selected: chosen(&held.account_id), account_id: held.account_id.clone(), dn: entry.dn.clone(), before, after: fields });
                }
            }
        }
    }
    for held in existing.iter().filter(|e| !e.deleted && e.from_ldif && !seen.contains_key(&e.account_id.to_lowercase())) {
        let will_disable = missing == Missing::Disable && !held.disabled && chosen(&held.account_id);
        out.missing.push(Gone { account_id: held.account_id.clone(), disabled: held.disabled, will_disable });
    }
    out.adds.sort_by(|a, b| a.account_id.cmp(&b.account_id));
    out.updates.sort_by(|a, b| a.account_id.cmp(&b.account_id));
    out.unchanged.sort_by(|a, b| a.account_id.cmp(&b.account_id));
    out.missing.sort_by(|a, b| a.account_id.cmp(&b.account_id));
    out.rejected.sort_by_key(|r| r.line);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::ldif::parse;

    fn existing(name: &str, cn: Option<&str>, mail: Option<&str>, ldif: bool) -> Existing {
        Existing { account_id: name.into(), display_name: cn.map(Into::into), email: mail.map(Into::into), from_ldif: ldif, disabled: false, deleted: false }
    }

    const TEXT: &str = "dn: uid=ann\nuid: ann\ncn: Ann Lee\nmail: ann@x.org\n\ndn: uid=bob\nuid: BOB\ncn: Bob\n\ndn: uid=cy\nuid: cy\ncn: Cy\n\ndn: uid=bad name\nuid: bad name\n\ndn: cn=nouid\ncn: X\n\ndn: uid=ann2\nuid: Ann\n";

    #[test]
    fn groups_adds_updates_unchanged_rejected_and_missing() {
        let (entries, bad) = parse(TEXT).unwrap();
        let held = [existing("bob", Some("Robert"), None, true), existing("cy", Some("Cy"), None, true), existing("old", None, None, true), existing("hand", None, None, false)];
        let plan = plan(&entries, &bad, &Mapping::default(), &held, Missing::Report, None);
        assert_eq!(plan.adds.iter().map(|a| a.account_id.as_str()).collect::<Vec<_>>(), ["ann"]);
        assert_eq!(plan.updates.len(), 1);
        assert_eq!(plan.updates[0].account_id, "bob");
        assert_eq!(plan.updates[0].after.display_name.as_deref(), Some("Bob"));
        assert_eq!(plan.unchanged.len(), 1);
        assert_eq!(plan.rejected.len(), 3, "{:?}", plan.rejected);
        assert_eq!(plan.missing.iter().map(|m| m.account_id.as_str()).collect::<Vec<_>>(), ["old"]);
        assert!(!plan.missing[0].will_disable);
    }

    #[test]
    fn missing_accounts_are_disabled_only_when_asked_and_selected() {
        let (entries, bad) = parse("dn: uid=a\nuid: a\n").unwrap();
        let held = [existing("old", None, None, true), existing("older", None, None, true)];
        let all = plan(&entries, &bad, &Mapping::default(), &held, Missing::Disable, None);
        assert!(all.missing.iter().all(|m| m.will_disable));
        let some: BTreeSet<String> = ["old".to_string()].into();
        let one = plan(&entries, &bad, &Mapping::default(), &held, Missing::Disable, Some(&some));
        assert_eq!(one.missing.iter().filter(|m| m.will_disable).count(), 1);
        assert!(!one.adds[0].selected);
    }

    #[test]
    fn a_hand_made_account_matched_by_name_gets_an_update_that_records_the_source() {
        let (entries, bad) = parse("dn: uid=hand\nuid: hand\n").unwrap();
        let held = [existing("hand", None, None, false)];
        let plan = plan(&entries, &bad, &Mapping::default(), &held, Missing::Report, None);
        assert_eq!(plan.updates.len(), 1);
        assert!(plan.unchanged.is_empty());
    }
}
