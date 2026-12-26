//! Who is in which schedule right now, and who saved what today, over every project somebody may open: part of the company's home in
//! Sam&Sain Cloud. It shows what each of these projects shows its own people already, its live names and its History, and nothing
//! else: no typing, no screens and no hours.
use crate::{error::Failure, store::{Account, Store}};
use serde::Serialize;

/// The stretches of work of one day that are told, the latest ones.
const MOST: usize = 200;

#[derive(Debug, Serialize)]
pub(crate) struct Now { pub(crate) people: Vec<Here>, pub(crate) today: Vec<Stretch> }

#[derive(Debug, Serialize)]
pub(crate) struct Here {
    pub(crate) project: String,
    pub(crate) name: String,
    pub(crate) edit: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) page: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) activity: Option<String>,
}

/// Versions one person saved one after the other. What they changed is `/revisions/{to}?since={from}`, as History asks it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Stretch {
    pub(crate) project: String,
    pub(crate) name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) app: Option<String>,
    pub(crate) from: i64,
    pub(crate) to: i64,
    /// When the last of them was saved (UTC).
    pub(crate) at: String,
}

impl Store {
    /// `zone` says when today began.
    pub(crate) async fn right_now(&self, account: &Account, zone: &str) -> Result<Now, Failure> {
        let ids: Vec<String> = self.project_catalog(account).await?.projects.into_iter().map(|p| p.id).collect();
        let client = self.pool().get().await?;
        if client.query_opt("SELECT 1 FROM pg_timezone_names WHERE name = $1", &[&zone]).await?.is_none() { return Err(Failure::Invalid("This time zone is not known.".into())); }
        let rows = client.query(
            "SELECT r.project_id, r.revision, coalesce(nullif(btrim(i.display_name), ''), r.editor_account_id), r.via_app, to_char(r.saved_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI')
             FROM sam_project_revisions r LEFT JOIN sam_account_info i ON i.account_id = r.editor_account_id
             WHERE r.project_id = ANY($1) AND r.editor_account_id IS NOT NULL AND r.saved_at >= (((statement_timestamp() AT TIME ZONE $2)::date)::timestamp AT TIME ZONE $2)
             ORDER BY r.project_id, r.revision", &[&ids, &zone]).await?;
        let mut today: Vec<Stretch> = Vec::new();
        for row in &rows {
            let next = Stretch { project: row.get(0), name: row.get(2), app: row.get(3), from: row.get::<_, i64>(1) - 1, to: row.get(1), at: row.get(4) };
            match today.last_mut() {
                Some(last) if (&last.project, &last.name, &last.app, last.to) == (&next.project, &next.name, &next.app, next.from) => (last.to, last.at) = (next.to, next.at),
                _ => today.push(next),
            }
        }
        today.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| (&a.project, b.to).cmp(&(&b.project, a.to))));
        today.truncate(MOST);
        Ok(Now { people: self.live.here(&ids), today })
    }
}
