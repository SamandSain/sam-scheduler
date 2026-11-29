//! Activity Discussion and activity owner designation (ACTIVITIES-020 and part 1 of ACTIVITIES-021).
//!
//! SAM-only, shared server only: a post has an author, so it needs the server's accounts. The standalone
//! workspace has no users and keeps no discussion (the tab and the two columns show that, and nothing is
//! written). This module is the pure part: bounds, the Received/Sent filter, the Newest/Oldest sort and the
//! per-user unread count. The server (apps/server/src/discussions.rs) stores posts, each user's read position
//! Filter and sort labels come from the standard 22.12 Activity Details help (63841.htm) and are not yet captured
//! from the desktop.
use serde::{Deserialize, Serialize};

pub const SCOPE: &str = "Activity Discussion and the activity owner on SAM's shared server only. Posting needs the access item post_comments; reading needs view. Posts are append-only and carry the author's account ID and the server's time. Each account has its own read position per activity (Unread Comments column). The owner of an activity is one account that holds a grant on the project; assigning it needs edit_activities. Standalone workspaces have no accounts, so they keep no discussion and no owner. No compatibility is claimed: the filter and sort wording follows the 22.12 help, not a captured session.";

/// SAM bounds (the standard limits were not captured).
pub const MAX_BODY_CHARS: usize = 4000;
pub const MAX_POSTS_PER_ACTIVITY: usize = 5000;
pub const MAX_ID_CHARS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    /// Increases with every post on the server; the read position of an account is the largest `seq` it has seen.
    pub seq: i64,
    pub activity_id: String,
    pub author: String,
    pub body: String,
    /// The server's clock when the post was stored, as RFC 3339 text. Never an input to scheduling.
    pub posted_at: String,
}

/// The body of a request to post.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPost {
    pub activity_id: String,
    pub body: String,
}

/// The body of a request to move the read position of the caller on one activity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkRead {
    pub activity_id: String,
    /// Read up to and including this `seq`. The server never moves a position backwards.
    pub through_seq: i64,
}

/// so a concurrent change is refused, not overwritten.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerRequest {
    pub activity_id: String,
    pub owner: Option<String>,
    pub expected_owner: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    /// Posts written by other accounts.
    Received,
    /// Posts the viewer wrote.
    Sent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Newest,
    Oldest,
}

impl Filter {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "all" => Ok(Self::All),
            "received" => Ok(Self::Received),
            "sent" => Ok(Self::Sent),
            _ => Err(format!("The comment filter must be all, received or sent, not {text:?}.")),
        }
    }
}

impl Sort {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "newest" => Ok(Self::Newest),
            "oldest" => Ok(Self::Oldest),
            _ => Err(format!("The comment sort must be newest or oldest, not {text:?}.")),
        }
    }
}

/// An activity or account ID in a request: non-empty, bounded, no control characters.
pub fn clean_id(label: &str, text: &str) -> Result<String, String> {
    if text.is_empty() || text.chars().count() > MAX_ID_CHARS || text.chars().any(char::is_control) {
        return Err(format!("The {label} must be 1 to {MAX_ID_CHARS} characters without control characters."));
    }
    Ok(text.to_owned())
}

/// The stored text of a comment: outer blank space removed, line breaks kept, 1 to `MAX_BODY_CHARS` characters,
/// no other control characters.
pub fn clean_body(text: &str) -> Result<String, String> {
    let body = text.trim();
    if body.is_empty() {
        return Err("A comment cannot be empty.".into());
    }
    if body.chars().count() > MAX_BODY_CHARS {
        return Err(format!("A comment can have at most {MAX_BODY_CHARS} characters."));
    }
    if body.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') {
        return Err("A comment cannot contain control characters other than line breaks and tabs.".into());
    }
    Ok(body.replace("\r\n", "\n"))
}

impl NewPost {
    pub fn clean(&self) -> Result<Self, String> {
        Ok(Self { activity_id: clean_id("activity ID", &self.activity_id)?, body: clean_body(&self.body)? })
    }
}

impl OwnerRequest {
    pub fn clean(&self) -> Result<Self, String> {
        let owner = |label: &str, value: &Option<String>| value.as_deref().map(|v| clean_id(label, v)).transpose();
        let request = Self {
            activity_id: clean_id("activity ID", &self.activity_id)?,
            owner: owner("owner", &self.owner)?,
            expected_owner: owner("expected owner", &self.expected_owner)?,
        };
        if request.owner == request.expected_owner {
            return Err("The owner is already that value; nothing to change.".into());
        }
        Ok(request)
    }
}

/// The posts one viewer sees on one activity: filtered, then sorted by `seq` (the order the server stored them).
pub fn view(posts: &[Post], viewer: &str, filter: Filter, sort: Sort) -> Vec<Post> {
    let mut shown: Vec<Post> = posts
.iter()
.filter(|post| match filter {
            Filter::All => true,
            Filter::Received => post.author != viewer,
            Filter::Sent => post.author == viewer,
        })
.cloned()
.collect();
    shown.sort_by_key(|post| post.seq);
    if sort == Sort::Newest {
        shown.reverse();
    }
    shown
}

/// Posts by other accounts after the viewer's read position. A viewer's own posts are never unread.
pub fn unread(posts: &[Post], viewer: &str, last_read: i64) -> usize {
    posts.iter().filter(|post| post.author != viewer && post.seq > last_read).count()
}

/// The largest `seq`, the position a viewer reaches by opening the tab.
pub fn latest_seq(posts: &[Post]) -> i64 {
    posts.iter().map(|post| post.seq).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(seq: i64, author: &str) -> Post {
        Post { seq, activity_id: "A100".into(), author: author.into(), body: format!("b{seq}"), posted_at: "2027-01-04T08:00:00Z".into() }
    }

    #[test]
    fn filter_and_sort_follow_the_viewer() {
        let posts = [post(1, "ann"), post(2, "bob"), post(3, "ann"), post(4, "bob")];
        let seqs = |v: Vec<Post>| v.into_iter().map(|p| p.seq).collect::<Vec<_>>();
        assert_eq!(seqs(view(&posts, "ann", Filter::All, Sort::Oldest)), [1, 2, 3, 4]);
        assert_eq!(seqs(view(&posts, "ann", Filter::All, Sort::Newest)), [4, 3, 2, 1]);
        assert_eq!(seqs(view(&posts, "ann", Filter::Received, Sort::Oldest)), [2, 4]);
        assert_eq!(seqs(view(&posts, "ann", Filter::Sent, Sort::Newest)), [3, 1]);
        assert_eq!(seqs(view(&posts, "bob", Filter::Received, Sort::Newest)), [3, 1]);
    }

    #[test]
    fn unread_counts_only_other_authors_after_the_read_position() {
        let posts = [post(1, "ann"), post(2, "bob"), post(3, "ann"), post(4, "bob")];
        assert_eq!(unread(&posts, "ann", 0), 2);
        assert_eq!(unread(&posts, "ann", 2), 1);
        assert_eq!(unread(&posts, "ann", latest_seq(&posts)), 0);
        assert_eq!(unread(&posts, "bob", 0), 2);
        assert_eq!(unread(&[], "ann", 0), 0);
    }

    #[test]
    fn bodies_and_ids_are_bounded() {
        assert_eq!(clean_body("  hello\r\nworld \n").unwrap(), "hello\nworld");
        assert!(clean_body("   ").is_err());
        assert!(clean_body(&"x".repeat(MAX_BODY_CHARS)).is_ok());
        assert!(clean_body(&"x".repeat(MAX_BODY_CHARS + 1)).is_err());
        assert!(clean_body("a\u{7}b").is_err());
        assert!(clean_id("activity ID", "").is_err());
        assert!(clean_id("activity ID", &"y".repeat(MAX_ID_CHARS + 1)).is_err());
        assert!(clean_id("activity ID", "A1000").is_ok());
    }

    #[test]
    fn owner_requests_refuse_a_no_op_and_unknown_fields() {
        let change = OwnerRequest { activity_id: "A1".into(), owner: Some("bob".into()), expected_owner: None };
        assert!(change.clean().is_ok());
        let same = OwnerRequest { activity_id: "A1".into(), owner: None, expected_owner: None };
        assert!(same.clean().is_err());
        assert!(crate::strict_json::parse::<OwnerRequest>(br#"{"activity_id":"A1","owner":null,"expected_owner":null,"x":1}"#).is_err());
        assert!(Filter::parse("mine").is_err() && Sort::parse("newest").is_ok());
    }
}
