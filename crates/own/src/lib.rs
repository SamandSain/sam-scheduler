//! The reports and files a company has added to its own version of SAM. SAM itself adds nothing here.
//!
//! This folder is the only one such a version replaces: its `OWN` names the company and lists its pieces, and Tools > Schedule Reports,
//! `sam-scheduler schedule-report` and the AI apps offer them without another change. How to write one: the project documentation.
use sam_commands::own::Own;

pub const OWN: Own = Own { company: "", pieces: &[] };

#[cfg(test)]
mod tests {
    /// A company's version is not made with a list that would not work.
    #[test]
    fn the_list_can_be_offered() { assert_eq!(super::OWN.problem(), None); }
}
