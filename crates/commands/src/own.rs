//! A piece that a company adds to its own version of SAM: a report printed like SAM's own, or a file for another program. The list is
//! the crate `sam-own`, empty in SAM itself; this file only says what a piece is, so that one written for this SAM fits the next one.
//! A piece reads the project and answers with pages or bytes: it cannot change the project, and SAM asks where the result is saved.
use crate::report_page::{Page, Paper};
use crate::schedule_reports::Output;
use crate::shared_records::RecordStore;
use sam_domain::workspace::ProjectState;
use std::path::Path;

pub struct Own {
    /// The company this version is made for; empty in SAM itself.
    pub company: &'static str,
    pub pieces: &'static [Piece],
}

pub struct Piece {
    /// The word the command line and the AI apps use: small letters, digits and hyphens.
    pub id: &'static str,
    /// The name in the list, on the pages and in the name of the file.
    pub name: &'static str,
    /// One line under the name.
    pub about: &'static str,
    pub makes: Makes,
}

pub enum Makes {
    /// Pages: SAM previews them and writes them as PDF, web page or Excel workbook.
    Report(fn(&Given) -> Result<Vec<Page>, String>),
    /// One file, ready for the other program.
    File { extension: &'static str, make: fn(&Given) -> Result<Vec<u8>, String> },
}

/// What a piece may read.
pub struct Given<'a> {
    pub state: &'a ProjectState,
    /// The local workspace file, where there is one.
    pub workspace: Option<&'a Path>,
    /// The marks and submissions kept beside the project.
    pub records: Option<&'a RecordStore>,
    /// Today, as pages print it: "04-May-27".
    pub printed: String,
}

/// One activity or milestone, as SAM's own reports read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub id: String,
    pub name: String,
    /// The WBS code, and its name.
    pub wbs: String,
    pub wbs_name: String,
    /// "YYYY-MM-DD": what happened, else what the last Schedule says. Empty when there is none.
    pub start: String,
    pub finish: String,
    pub milestone: bool,
    pub started: bool,
    pub done: bool,
    /// 0 to 100.
    pub percent: f64,
    /// In working days of the project's calendar; none once it is done.
    pub total_float: Option<f64>,
    pub critical: bool,
}

impl<'a> Given<'a> {
    pub fn new(state: &'a ProjectState, workspace: Option<&'a Path>, records: Option<&'a RecordStore>) -> Self {
        Self { state, workspace, records, printed: crate::schedule_reports::printed_today() }
    }

    /// The activities and milestones in the project's order, without WBS summaries and level of effort. Says so when the project is not
    /// scheduled as it stands.
    pub fn activities(&self) -> Result<Vec<Activity>, String> {
        let ctx = crate::schedule_reports::read::Ctx::new(self.state, self.workspace, self.records, false)?;
        let day = |text: &str| text.get(..10).unwrap_or(text).to_owned();
        Ok(ctx.now.acts.iter().filter(|a| a.ordinary()).map(|a| Activity {
            id: a.id.clone(), name: a.name.clone(), wbs: a.wbs.clone(), wbs_name: ctx.wbs_label(&a.wbs).1, start: day(&a.start), finish: day(&a.finish),
            milestone: a.milestone(), started: a.completed() || a.status == "in_progress", done: a.completed(), percent: a.percent,
            total_float: a.total_float.map(|minutes| ctx.days_of(minutes)), critical: a.on_path,
        }).collect())
    }
}

impl std::fmt::Debug for Own {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Own").field("company", &self.company).field("pieces", &self.pieces.iter().map(|piece| piece.id).collect::<Vec<_>>()).finish()
    }
}

impl Own {
    pub fn find(&self, id: &str) -> Option<&Piece> { self.pieces.iter().find(|piece| piece.id == id) }

    /// "maple-monthly, maple-costs", for a sentence that names the choices.
    pub fn ids(&self) -> String { self.pieces.iter().map(|piece| piece.id).collect::<Vec<_>>().join(", ") }

    /// What is wrong with the list, before a version with it goes out. Its own test asks this.
    pub fn problem(&self) -> Option<String> {
        if self.pieces.is_empty() { return None; }
        if self.company.trim().is_empty() { return Some("The list has pieces, and names no company.".into()); }
        for (at, piece) in self.pieces.iter().enumerate() {
            let word = !piece.id.is_empty() && piece.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !word { return Some(format!("\"{}\" is not a word of small letters, digits and hyphens.", piece.id)); }
            if crate::schedule_reports::ReportKind::parse(piece.id).is_ok() { return Some(format!("\"{}\" is one of SAM's own reports.", piece.id)); }
            if self.pieces[..at].iter().any(|before| before.id == piece.id) { return Some(format!("\"{}\" is there twice.", piece.id)); }
            if piece.name.trim().is_empty() { return Some(format!("\"{}\" has no name.", piece.id)); }
        }
        None
    }
}

impl Piece {
    /// The finished file: a report in the form asked for, or the piece's own file.
    pub fn bytes(&self, given: &Given, output: Output, paper: Paper) -> Result<Vec<u8>, String> {
        match &self.makes {
            Makes::File { make, .. } => make(given),
            Makes::Report(pages) => {
                let pages = pages(given)?;
                if output == Output::Json { return serde_json::to_vec_pretty(&pages).map_err(|e| e.to_string()); }
                crate::report_page::written(&pages, output, paper)
            }
        }
    }
}
