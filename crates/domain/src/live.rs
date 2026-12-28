//! Live projects: what the server and the app tell each other while several people have one project open
//!. A person's place is where their cursor is in the schedule, not on the screen, because everyone
//! keeps their own columns, filter and zoom.
use serde::{Deserialize, Serialize};

/// The most people in one project at a time.
pub const MAX_PEOPLE: usize = 100;
/// Each person gets the first colour nobody else in the project has and keeps it when they come back; after that colours repeat.
pub const COLOURS: u8 = 8;
const MAX_TEXT: usize = 200;
/// The longest answer a person's app may send about its place, in bytes.
pub const MAX_PLACE_BYTES: usize = 4096;

/// Where somebody is. Everything is optional: a person on the Resources page has only a page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// The page: "activities", "wbs", "resources".
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// The column of the cell that is selected or being edited, by its layout ID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    /// The day the pointer is on in the Gantt, as YYYY-MM-DD.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub day: Option<String>,
    /// What is typed in the cell so far and not saved yet. The server passes it on only to people who may see everything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub typing: Option<String>,
}

impl Place {
    /// Refuses a place no app of ours sends: too long, or with control characters.
    pub fn check(&self) -> Result<(), String> {
        let parts = [Some(&self.page), self.activity.as_ref(), self.column.as_ref(), self.day.as_ref(), self.typing.as_ref()];
        for part in parts.into_iter().flatten() {
            if part.chars().count() > MAX_TEXT || part.chars().any(char::is_control) {
                return Err("A place in a live project is short plain text.".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    /// This open copy of the project: one account on two computers is there twice.
    pub id: u64,
    pub account: String,
    pub name: String,
    pub colour: u8,
    pub can_edit: bool,
    #[serde(default)]
    pub place: Place,
}

/// A saved change of the project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub revision: i64,
    /// Who saved it; None for the server's own jobs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The AI agent's program, when one saved it for that person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// A new comment on an activity, or a new owner of it: the app reads what it shows of them again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Talk {
    pub activity: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The reader did this, here or in another open copy.
    #[serde(default)]
    pub you: bool,
}

/// One line from the server. An app skips a kind it does not know, so a newer server can add one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// Everybody here now, after somebody came or left; the first line names the reader's own `id` too.
    /// `access` is what the reader may do and see here, as the `sam-project-access` header writes it: their app reads the project
    /// again when that changed.
    Here { you: u64, revision: i64, people: Vec<Person>, #[serde(default)] access: String },
    Moved { id: u64, place: Place },
    Changed(Change),
    /// Only for those who may read the comments.
    Talked(Talk),
    /// The project is gone or this account may no longer open it.
    Ended { reason: String },
}

/// What the app sends when its person's place changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub id: u64,
    pub place: Place,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_short_plain_text() {
        assert!(Place::default().check().is_ok());
        assert!(Place { activity: Some("A2020".into()), typing: Some("15".into()), ..Default::default() }.check().is_ok());
        assert!(Place { typing: Some("x".repeat(201)), ..Default::default() }.check().is_err());
        assert!(Place { column: Some("a\nb".into()), ..Default::default() }.check().is_err());
    }

    #[test]
    fn an_older_app_reads_a_place_with_something_new_in_it() {
        let place: Place = serde_json::from_str(r#"{"page":"activities","activity":"A1","shape":"circle"}"#).unwrap();
        assert_eq!(place.activity.as_deref(), Some("A1"));
    }
}
