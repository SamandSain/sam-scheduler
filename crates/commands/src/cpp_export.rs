use crate::{Session, current, summaries, xer_export};
use sam_domain::{cpp::Template, workspace::CalculatedSchedule};
use sam_exchange::cpp::{self, Input, Package, Report};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub expected_revision: i64,
    pub template: Template,
    /// An explicit saved baseline ID, or no baseline.
    pub baseline_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preview {
    pub project_revision: i64,
    pub baseline_revision: Option<i64>,
    pub summary_sha256: String,
    pub report: Report,
    pub preview_sha256: String,
}

pub struct Planned {
    pub preview: Preview,
    bytes: Vec<u8>,
}

impl Planned {
    pub fn approved_bytes(&self, approval: &str) -> Result<&[u8], String> {
        if approval != self.preview.preview_sha256 {
            return Err(
                "CPP output differs from the approved Preview. No file was written.".into(),
);
        }
        Ok(&self.bytes)
    }
}

pub fn publish(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path
.extension()
.and_then(|p| p.to_str())
.is_none_or(|extension| !extension.eq_ignore_ascii_case("zip"))
    {
        return Err("Choose a new .zip file for the CPP package.".into());
    }
    xer_export::publish(path, bytes)
}

impl Session {
    pub fn plan_cpp(&self, request: &Request) -> Result<Planned, String> {
        if self.revision() != request.expected_revision || self.dirty() {
            return Err(
                "The CPP export requires the specified saved project revision. Review again."
.into(),
);
        }
        let doc = self.document();
        let calculation = self
.state()
.calculation
.as_ref()
.ok_or("Schedule and save the project before exporting CPP")?;
        if !current(doc, calculation)? {
            return Err("The saved schedule used for CPP is stale".into());
        }
        require_standalone_calculation(calculation)?;
        let summary = summaries::report(self)?;
        if summary["current"] != true {
            return Err("Summarize and save the current project before exporting CPP".into());
        }
        let summary_sha256 = summary["basis"]["values_sha256"]
.as_str()
.ok_or("Missing saved CPP summary identity")?
.to_owned();
        let baseline = request
.baseline_id
.as_ref()
.map(|id| self.baseline(id))
.transpose()?;
        let baseline_input = baseline
.as_ref()
.map(|b| {
                let calculation = b
.calculation
.as_ref()
.ok_or("The chosen CPP baseline has no saved schedule")?;
                // Baseline::read verifies the original snapshot and its calculation pins.
                require_standalone_calculation(calculation)?;
                Ok::<_, String>(Input {
                    document: &b.document,
                    calculation,
                })
            })
.transpose()?;
        let Package { bytes, report } = cpp::export(
            Input {
                document: doc,
                calculation,
            },
            baseline_input,
            &request.template,
)?;
        if bytes.len() as u64 > crate::MAX_FILE_BYTES {
            return Err("The CPP package exceeds the 16 MiB export limit".into());
        }
        let baseline_revision = baseline.as_ref().map(|b| b.source_revision);
        let identity = serde_json::to_vec(&(
            "cpp-file-v1",
            &doc.input.project.id,
            request,
            baseline_revision,
            &summary_sha256,
            &report,
))
.map_err(|e| e.to_string())?;
        let preview = Preview {
            project_revision: self.revision(),
            baseline_revision,
            summary_sha256,
            report,
            preview_sha256: sam_domain::sha256(&identity),
        };
        Ok(Planned { preview, bytes })
    }
}

fn require_standalone_calculation(calculation: &CalculatedSchedule) -> Result<(), String> {
    if calculation.linked_schedule_v1.is_some()
        || calculation
.closed_links_v1
.as_ref()
.is_some_and(|v| !v.is_empty())
    {
        return Err("A CPP package with linked projects requires the complete export scope".into());
    }
    Ok(())
}
