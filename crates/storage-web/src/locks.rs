//! Project locks of a local workspace: the plain data type and the actor's name only.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LockKind {
    Exclusive,
    CheckedOut,
}

impl LockKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Exclusive => "exclusive",
            Self::CheckedOut => "checked_out",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "exclusive" => Some(Self::Exclusive),
            "checked_out" => Some(Self::CheckedOut),
            _ => None,
        }
    }
}

/// Who this process is when it touches a local workspace; the browser has none, so a fixed name.
pub fn local_actor() -> String {
    "browser".to_owned()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    pub project_id: String,
    pub kind: LockKind,
    pub holder: String,
    /// The project's head revision when the lock was taken. For a check-out this is the revision the copy was made from.
    pub base_revision: i64,
}
