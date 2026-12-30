//! A class of Sam&Sain Cloud (`SAM_CLASS`): a product of its own beside a company's server. Its teacher and the assistants are the
//! administrators, and open every project. Everybody else is a student: they work on the exercises that are put up (exercises.rs), alone
//! or in the groups the teacher makes, share what they made only when the teacher lets them, and make projects of their own only when the
//! teacher allows it. The parts of a company are not here, and the server says so itself, whatever the website shows.
use crate::{error::Failure, settings};
use sam_commands::exercises::Class;
use tokio_postgres::Transaction;

/// The most letters of the school's name and of the course's.
const MOST: usize = 120;

fn invalid(message: impl Into<String>) -> Failure { Failure::Invalid(message.into()) }

/// "University of Toronto | CIV280 Construction Planning": the school, and the course when it is said.
fn parse(text: &str) -> Result<(String, String), String> {
    let (school, course) = text.split_once('|').unwrap_or((text, ""));
    let (school, course) = (school.trim(), course.trim());
    if school.is_empty() || [school, course].iter().any(|part| part.chars().count() > MOST || part.chars().any(char::is_control)) {
        return Err(format!("SAM_CLASS must be the school and the course with | between them, each of at most {MOST} letters."));
    }
    Ok((school.to_owned(), course.to_owned()))
}

// Tests turn it on for one test only, as the seat limit does (seats.rs).
#[cfg(test)]
tokio::task_local! { pub(crate) static TEST: Option<&'static str>; }

/// The school and the course of the class this server is for; None on a company's server.
pub(crate) fn name() -> Option<(String, String)> {
    #[cfg(test)]
    if let Ok(text) = TEST.try_with(|text| *text) { return text.and_then(|text| parse(text).ok()); }
    settings::var("SAM_CLASS").and_then(|text| parse(&text).ok())
}

pub(crate) fn on() -> bool { name().is_some() }

/// "Made in class at Riverside College: Project Planning", for what is made here.
pub(crate) fn mark() -> Option<String> {
    name().map(|(school, course)| Class { school, course, links: false, own_projects: false }.mark())
}

/// A plain-words problem with the setting; `None` when it is fine.
pub(crate) fn settings_problem() -> Option<String> { settings::var("SAM_CLASS").and_then(|text| parse(&text).err()) }

/// What a class does not have: a page for the client, approvals, crews over all jobs, tables for Excel, and the company's own lists of rules
/// and people. `pattern` is the route as the router knows it.
const COMPANY: &[&str] = &["home", "pool", "standards", "table-link", "updates", "organization", "admin/update-news", "projects/{id}/owner-link"];

/// Refuses in a class what belongs to a company, before the request is read.
pub(crate) fn admit(pattern: &str) -> Result<(), Failure> {
    let route = pattern.strip_prefix("/api/v1/").unwrap_or(pattern);
    if on() && COMPANY.iter().any(|part| route == *part || route.strip_prefix(part).is_some_and(|rest| rest.starts_with('/'))) {
        return Err(invalid("This is part of a company's plan, and this is a class."));
    }
    Ok(())
}

/// Whether a student may send links: share what they made with a link, by email, or by phone.
pub(crate) async fn sends_links(tx: &Transaction<'_>, account: &str) -> Result<bool, Failure> {
    Ok(tx.query_opt("SELECT 1 FROM sam_class_links WHERE account_id = $1", &[&account]).await?.is_some())
}

/// Whether the students make projects of their own.
pub(crate) async fn own_projects(tx: &Transaction<'_>) -> Result<bool, Failure> {
    Ok(tx.query_opt("SELECT own_projects FROM sam_class_rules", &[]).await?.is_some_and(|row| row.get(0)))
}

pub(crate) async fn allow_own_projects(tx: &Transaction<'_>, on: bool) -> Result<(), Failure> {
    tx.execute("INSERT INTO sam_class_rules (own_projects) VALUES ($1) ON CONFLICT (only_row) DO UPDATE SET own_projects = excluded.own_projects", &[&on]).await?;
    Ok(())
}

/// What the program shows of the class to `account`.
pub(crate) async fn read(tx: &Transaction<'_>, account: &str, teacher: bool) -> Result<Option<Class>, Failure> {
    let Some((school, course)) = name() else { return Ok(None) };
    let links = teacher || sends_links(tx, account).await?;
    Ok(Some(Class { school, course, links, own_projects: own_projects(tx).await? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_school_and_the_course_are_read_and_a_mistake_is_said() {
        assert_eq!(parse(" University of Toronto | CIV280 Construction Planning "), Ok(("University of Toronto".into(), "CIV280 Construction Planning".into())));
        assert_eq!(parse("Riverside College"), Ok(("Riverside College".into(), String::new())));
        for bad in ["", " | CIV280", "a\nb", &"x".repeat(121)] { assert!(parse(bad).is_err(), "{bad:?}"); }
    }

    #[tokio::test]
    async fn a_class_does_not_have_the_parts_of_a_company() {
        let every: Vec<String> = COMPANY.iter().map(|part| format!("/api/v1/{part}")).collect();
        TEST.scope(Some("Riverside College | CPM"), async {
            for route in &every { assert!(admit(route).unwrap_err().to_string().contains("this is a class"), "{route}"); }
            for route in ["/api/v1/projects", "/api/v1/exercises", "/api/v1/projects/{id}", "/api/v1/homework", "/api/v1/updates-of-mine"] { assert!(admit(route).is_ok(), "{route}"); }
        }).await;
        TEST.scope(None, async { for route in &every { assert!(admit(route).is_ok(), "{route}"); } }).await;
    }
}
