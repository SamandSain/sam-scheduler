//! Pair activity identities independently of capsule identity and project codes.
use crate::Session;
use sam_domain::{
    baselines::{BaselineSlot, MatchMode},
    workspace::ProjectDocument,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match<'a> {
    Matched(&'a str),
    NoMatch,
    MissingGuid,
    AmbiguousGuid,
    Unassigned,
    Unavailable,
}

impl Match<'_> {
    pub fn label(self) -> Option<&'static str> {
        match self {
            Self::Matched(_) => Some("Yes"),
            Self::NoMatch => Some("No"),
            Self::MissingGuid => Some("Missing GUID"),
            Self::AmbiguousGuid => Some("Ambiguous GUID"),
            Self::Unassigned => None,
            Self::Unavailable => Some("Unavailable"),
        }
    }
}

fn guid_key(raw: &str) -> Option<String> {
    let value = raw.trim();
    let value = value
.strip_prefix('{')
.and_then(|v| v.strip_suffix('}'))
.unwrap_or(value);
    let hex = value.replace('-', "");
    if hex.len() == 32
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
        && (value.len() == 32
            || (value.len() == 36
                && [8, 13, 18, 23]
.into_iter()
.all(|i| value.as_bytes()[i] == b'-')))
    {
        return Some(hex.to_ascii_lowercase());
    }
    // The native TASK column also stores 22-character case-sensitive tokens.
    (value.len() == 22
        && value
.bytes()
.all(|b| b.is_ascii_alphanumeric() || b"+/-_".contains(&b)))
.then(|| value.to_owned())
}

pub struct Matcher<'a> {
    rows: BTreeMap<&'a str, Match<'a>>,
}

impl<'a> Matcher<'a> {
    pub fn new(from: &'a ProjectDocument, to: &'a ProjectDocument, mode: MatchMode) -> Self {
        let mut rows = BTreeMap::new();
        if mode == MatchMode::ActivityId {
            let targets: BTreeMap<_, _> = to
.input
.activities
.iter()
.map(|a| (a.id.as_str(), a.id.as_str()))
.collect();
            for activity in &from.input.activities {
                let id = activity.id.as_str();
                rows.insert(
                    id,
                    targets
.get(id)
.map_or(Match::NoMatch, |id| Match::Matched(id)),
);
            }
        } else {
            let index = |doc: &'a ProjectDocument| -> BTreeMap<String, Vec<&'a str>> {
                let mut index: BTreeMap<String, Vec<&str>> = BTreeMap::new();
                for a in &doc.input.activities {
                    if let Some(key) = doc.activity_guids.get(&a.id).and_then(|raw| guid_key(raw)) {
                        index.entry(key).or_default().push(a.id.as_str());
                    }
                }
                index
            };
            let from_keys = index(from);
            let to_keys = index(to);
            for a in &from.input.activities {
                let id = a.id.as_str();
                let status = match from.activity_guids.get(id).and_then(|raw| guid_key(raw)) {
                    None => Match::MissingGuid,
                    Some(key) if from_keys[&key].len() != 1 => Match::AmbiguousGuid,
                    Some(key) => match to_keys.get(&key).map(Vec::as_slice) {
                        Some([id]) => Match::Matched(id),
                        Some(_) => Match::AmbiguousGuid,
                        None => Match::NoMatch,
                    },
                };
                rows.insert(id, status);
            }
        }
        Self { rows }
    }

    pub fn get(&self, activity: &str) -> Match<'a> {
        self.rows.get(activity).copied().unwrap_or(Match::NoMatch)
    }
}

impl Session {
    pub(crate) fn baseline_match_column(
        &self,
        slot: BaselineSlot,
) -> BTreeMap<String, Option<&'static str>> {
        let live = self.document();
        let labels = match self
.state()
.baseline_assignments
.get(&slot)
.map(|id| self.baseline(id))
        {
            None => return BTreeMap::new(),
            Some(Ok(frozen)) => {
                let matcher = Matcher::new(live, &frozen.document, self.baseline_match_mode());
                live.input
.activities
.iter()
.map(|a| (a.id.clone(), matcher.get(&a.id).label()))
.collect()
            }
            Some(Err(_)) => live
.input
.activities
.iter()
.map(|a| (a.id.clone(), Match::Unavailable.label()))
.collect(),
        };
        labels
    }
}
