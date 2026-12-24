//! Sharing one project: what the Share window shows and asks for, and the links that open a
//! shared project.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Commenter,
    Editor,
}

impl Role {
    pub const ALL: [Role; 3] = [Self::Viewer, Self::Commenter, Self::Editor];

    pub fn id(self) -> &'static str {
        match self { Self::Viewer => "viewer", Self::Commenter => "commenter", Self::Editor => "editor" }
    }

    pub fn label(self) -> &'static str {
        match self { Self::Viewer => "Viewer", Self::Commenter => "Commenter", Self::Editor => "Editor" }
    }

    pub fn parse(id: &str) -> Option<Self> { Self::ALL.into_iter().find(|role| role.id() == id) }
}

/// Somebody who can open the project because it is theirs or was shared with them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub account: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub role: Role,
    #[serde(default)]
    pub owner: bool,
    #[serde(default)]
    pub you: bool,
    /// Not on the team.
    #[serde(default)]
    pub guest: bool,
    /// Came in through the link.
    #[serde(default)]
    pub by_link: bool,
    /// The role comes from the company's own structure (OBS) and is changed there.
    #[serde(default)]
    pub fixed: bool,
    /// Was given Editor and cannot edit yet: a guest whose own plan does not allow it.
    #[serde(default)]
    pub waits_to_edit: bool,
}

/// Who opens the project without being listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Team {
    #[default]
    Nobody,
    Administrators,
    Everybody,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sharing {
    pub people: Vec<Person>,
    pub team: Team,
    /// What anyone with the link may do; None while only the people above can open the project.
    pub link: Option<Role>,
    /// The link's own secret, for those who may share, while the link is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Whether people outside the team see costs and rates.
    pub show_costs: bool,
    pub editors_share: bool,
    /// Whether this server lets in people who are not on the team.
    pub outside: bool,
    /// This person may add and remove people and open the link.
    pub can_share: bool,
    pub can_decide: bool,
}

/// One change of the Share window. Each is saved at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    /// `who` is an email address, or the name of an account on this server.
    Add { who: String, role: Role },
    Role { account: String, role: Role },
    Remove { account: String },
    /// None closes the link. Opening it again makes a new one.
    Link { role: Option<Role> },
    Costs { shown: bool },
    EditorsShare { on: bool },
}

/// The answer to a change: what is true now, and what happened in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub sharing: Sharing,
    pub message: String,
}

/// A project somebody may open now, after opening its link.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opened {
    pub project: String,
    pub role: Role,
}

/// An address somebody could be written to. It is checked for shape only.
pub fn is_email(text: &str) -> bool {
    let Some((name, host)) = text.split_once('@') else { return false };
    let plain = |part: &str| !part.is_empty() && !part.chars().any(|c| c.is_whitespace() || c.is_control() || "@,;<>\"()[]\\".contains(c));
    text.len() <= 254 && plain(name) && plain(host) && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !host.contains("..")
}

/// What an address in SAM points at, after the "#" that browsers keep to themselves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A shared link: whoever has it can open the project.
    Link(String),
    /// A project, for people who can open it already.
    Project(String),
}

const LINK: &str = "share=";
const PROJECT: &str = "project=";

fn origin(server: &str) -> &str { server.trim().trim_end_matches('/') }

pub fn link_address(server: &str, token: &str) -> String { format!("{}/#{LINK}{token}", origin(server)) }

pub fn project_address(server: &str, project: &str) -> String {
    let id: String = project.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
        _ => format!("%{b:02X}"),
    }).collect();
    format!("{}/#{PROJECT}{id}", origin(server))
}

/// What follows the "#", with or without it.
pub fn read_fragment(fragment: &str) -> Option<Target> {
    let fragment = fragment.trim_start_matches('#');
    if let Some(token) = fragment.strip_prefix(LINK) {
        return (token.len() == 64 && token.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then(|| Target::Link(token.to_owned()));
    }
    let id = fragment.strip_prefix(PROJECT)?.as_bytes();
    let (mut bytes, mut at) = (Vec::with_capacity(id.len()), 0);
    while at < id.len() {
        if id[at] == b'%' {
            bytes.push(u8::from_str_radix(std::str::from_utf8(id.get(at + 1..at + 3)?).ok()?, 16).ok()?);
            at += 3;
        } else {
            bytes.push(id[at]);
            at += 1;
        }
    }
    let id = String::from_utf8(bytes).ok()?;
    (!id.is_empty() && !id.chars().any(char::is_control)).then_some(Target::Project(id))
}

/// A whole address somebody pasted: its server, and what it points at.
pub fn read_address(text: &str) -> Option<(String, Target)> {
    let (server, fragment) = text.trim().split_once('#')?;
    let server = origin(server);
    let host = server.strip_prefix("https://").or_else(|| server.strip_prefix("http://"))?;
    if host.is_empty() || host.contains(['/', '?', '@', ' ']) { return None; }
    Some((server.to_owned(), read_fragment(fragment)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_come_back_as_they_were_made() {
        let token = "0a".repeat(32);
        assert_eq!(read_address(&link_address("https://acme.example/", &token)), Some(("https://acme.example".into(), Target::Link(token.clone()))));
        for id in ["MGCC", "A 1/2 #é%"] {
            assert_eq!(read_address(&format!("  {} ", project_address("http://127.0.0.1:8088", id))), Some(("http://127.0.0.1:8088".into(), Target::Project(id.into()))));
        }
        for wrong in ["", "https://acme.example/", "https://acme.example/#share=short", "ftp://x/#project=A", "https://a@b/#project=A", "https://x/y#project=A",
            "https://acme.example/#project=", "https://acme.example/#project=%4", "https://acme.example/#code=1"] {
            assert_eq!(read_address(wrong), None, "{wrong}");
        }
        assert_eq!(read_fragment(&format!("#share={}", token.to_uppercase())), None);
    }

    #[test]
    fn an_email_address_by_its_shape() {
        for fine in ["dana@example.com", "d.reid+sam@mail.example.co.uk"] { assert!(is_email(fine), "{fine}"); }
        for wrong in ["dana", "dana@", "@example.com", "dana@example", "da na@example.com", "a@b@example.com", "dana@example..com", "dana@.example.com", "<dana@example.com>", "a@b.c,d@e.f"] {
            assert!(!is_email(wrong), "{wrong}");
        }
    }

    #[test]
    fn a_change_is_read_as_it_is_written_and_nothing_else() {
        let change = Change::Add { who: "dana@example.com".into(), role: Role::Commenter };
        let text = serde_json::to_string(&change).unwrap();
        assert_eq!(text, r#"{"add":{"who":"dana@example.com","role":"commenter"}}"#);
        assert_eq!(serde_json::from_str::<Change>(&text).unwrap(), change);
        assert!(serde_json::from_str::<Change>(r#"{"add":{"who":"x","role":"owner"}}"#).is_err());
    }
}
