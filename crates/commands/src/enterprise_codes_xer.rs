//! XER export of a project together with the enterprise code dictionary (CODES-ENT-2, STRUCTURE-005/006/007 part 2).
use crate::{validate, write_new, Result, Session};
use sam_domain::enterprise_codes::Saved;
use std::path::Path;

impl Session {
    /// The new-project XER export with SAM's enterprise project, resource and role code dictionary in the code
    /// tables beside the project's own codes. Same guards as `export_xer`; a project that carries a retained
    /// source exports through the source-preserving modes only.
    pub fn export_xer_with_enterprise_codes(
        &self, path: &Path, exported_on: &str, currency: &str, enterprise: &Saved,
) -> Result<sam_exchange::project_export::ExportReport> {
        validate(self.document())?;
        if self.document().source_xer.is_some() {
            return Err("Enterprise codes go into the new-project XER export. A project with a retained source schedule exports through the source-preserving modes, which carry its own code tables.".into());
        }
        let mut export = sam_exchange::project_export::export_with_enterprise_codes(self.document(), exported_on, currency, enterprise)?;
        write_new(path, &export.bytes)?;
        Ok(export.report)
    }
}
