//! MSPDI (Microsoft Project XML) writer for a typed SAM project.
//!
//! Writes what Microsoft Project can carry of a project: base calendars, the WBS as summary tasks,
//! activities (task, start and finish milestones), the four link types with lags, constraints that
//! have a Microsoft Project equivalent, and actual dates. SAM writes no calculated dates: Microsoft
//! Project recalculates when it opens the file. Anything it cannot carry is refused and nothing
//! is written. The SAM activity ID travels in a Text1 extended attribute aliased "Activity ID",
//! which the reader uses to restore it.
use super::Result;
use sam_domain::workspace::ProjectDocument;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct MspExportReport {
    pub profile: &'static str,
    pub sha256: String,
    pub bytes: usize,
    pub activities: usize,
    pub summary_tasks: usize,
    pub relationships: usize,
    pub calendars: usize,
    /// Task and resource notes written (MPX records 71 and 51, X11), and notebook or resource notes the file
    /// does not carry (the XML writer writes no notes yet; MPX writes one note per task).
    pub notes_written: usize,
    pub notes_left_out: usize,
    /// Resource assignments written, and how many were left out with the plain-words reason (empty when none).
    pub assignments: usize,
    pub assignments_left_out: usize,
    pub assignments_left_out_reason: String,
    /// Codes and fields for which Microsoft Project has no custom field left (ten outline codes, twenty-six texts and so on), by name.
    pub fields_left_out: Vec<String>,
    /// What a person should know about the file, each a sentence of its own; nothing when all of the project is in it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remarks: Vec<String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub note: &'static str,
}
pub struct MspExport {
    pub bytes: Vec<u8>,
    pub report: MspExportReport,
}
impl std::fmt::Debug for MspExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.report.fmt(f)
    }
}

/// Project XML schema: 9 for Project 2002 and 2003, 12 for 2007, 14 for 2010, 15 for 2013, 16 for 2016 and 2019), and
/// 2002/3 writes calendar exceptions as that schema has them, as exception weekdays (DayType 0) with their time period:
/// the Exceptions element is Project 2007's. Nothing else SAM writes differs between these versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MspVersion {
    Xml2002_3,
    Xml2007,
    Xml2010,
    Xml2013,
    Xml2016,
    Xml2019,
}

impl MspVersion {
    pub const ALL: [MspVersion; 6] = [Self::Xml2002_3, Self::Xml2007, Self::Xml2010, Self::Xml2013, Self::Xml2016, Self::Xml2019];
    /// The standard words in the Export wizard's Type list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Xml2002_3 => "XML 2002/3",
            Self::Xml2007 => "XML 2007",
            Self::Xml2010 => "XML 2010",
            Self::Xml2013 => "XML 2013",
            Self::Xml2016 => "XML 2016",
            Self::Xml2019 => "XML 2019",
        }
    }
    /// The MSPDI SaveVersion element's value.
    pub fn save_version(self) -> u32 {
        match self {
            Self::Xml2002_3 => 9,
            Self::Xml2007 => 12,
            Self::Xml2010 => 14,
            Self::Xml2013 => 15,
            Self::Xml2016 | Self::Xml2019 => 16,
        }
    }
}

/// The project as Microsoft Project XML 2010 (SaveVersion 14), SAM's default.
pub fn export(doc: &ProjectDocument) -> Result<MspExport> {
    export_version(doc, MspVersion::Xml2010)
}

/// The project as the Microsoft Project XML `version` the standard Export wizard names: The 25.12 release's layout (`msp_compat`, the only
/// Microsoft Project XML writer), written from the project's XER view. A native project's XER carries no calculated
/// dates here; the session route (`Session::export_msp_version`) writes the calculated schedule.
pub fn export_version(doc: &ProjectDocument, version: MspVersion) -> Result<MspExport> {
    if doc.input.activities.is_empty() {
        return Err("A project with no activities cannot be written into Microsoft Project XML. Nothing was written.".into());
    }
    let now = chrono::Local::now().format("%Y-%m-%d %H:%M").to_string();
    let xer = crate::project_export::export(doc, &now[..10], "USD")?;
    let records = super::assignment_records(&doc.input);
    super::super::msp_compat::export_typed(&xer.bytes, &now, version, &records, None, crate::msp_xml::is_xml_origin(doc))
}
