use sam_compare::read_bounded;
use sam_domain::{
    ActivityKey,
    schedule::{ProjectSnapshot, ScheduleSettings},
};
use sam_exchange::xml::CompatXmlDocument;
use std::collections::BTreeSet;
use std::path::Path;

pub const HELP: &str = "  sam-scheduler inspect-xml FILE\n  sam-scheduler copy-xml FILE NEW_FILE\n  sam-scheduler snapshot-xml FILE INPUT SETTINGS SOURCE_BUILD NEW_JSON\nXML: reads and checks UTF-8 plain XML project files; for each activity it reads five remaining-work fields. Outputs create-only.";
pub fn run(args: &[&str]) -> Result<u8, String> {
    match args {
        ["inspect-xml", file] => {
            super::print_json(&CompatXmlDocument::parse(read_bounded(Path::new(file))?)?.inspect())?;
        }
        ["copy-xml", file, out] => {
            let doc = CompatXmlDocument::parse(read_bounded(Path::new(file))?)?;
            super::write_new(Path::new(out), doc.original_bytes())?;
            println!("Original XML bytes copied without edits: {out}");
        }
        ["snapshot-xml", file, input, settings, build, out] => {
            let doc = CompatXmlDocument::parse(read_bounded(Path::new(file))?)?;
            let input_bytes = read_bounded(Path::new(input))?;
            let settings_bytes = read_bounded(Path::new(settings))?;
            let snapshot: ProjectSnapshot = serde_json::from_slice(&input_bytes)
.map_err(|e| format!("Invalid input snapshot: {e}"))?;
            let schedule_settings: ScheduleSettings = serde_json::from_slice(&settings_bytes)
.map_err(|e| format!("Invalid schedule settings: {e}"))?;
            if schedule_settings.default_project != snapshot.project.id {
                return Err("Settings default_project differs from input project".into());
            }
            let mut expected = BTreeSet::new();
            for activity in &snapshot.activities {
                if !expected.insert(ActivityKey {
                    project: snapshot.project.id.clone(),
                    activity: activity.id.clone(),
                }) {
                    return Err(format!("Duplicate input activity ID: {}", activity.id));
                }
            }
            if doc.inspect().projects != 1 {
                return Err("XML must contain exactly one direct Project".into());
            }
            let result = doc.activity_results(&input_bytes, &settings_bytes, build)?;
            let actual: BTreeSet<_> = result.activities.iter().map(|a| a.key.clone()).collect();
            if actual != expected {
                return Err("XML project/activity keys differ from input snapshot".into());
            }
            super::write_new(
                Path::new(out),
                &serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
)?;
            println!(
                "XML remaining-work projection saved: {out}. External export only; imported dates are not independent scheduling proof."
);
        }
        _ => return Err(format!("Incorrect XML command arguments.\n{HELP}")),
    }
    Ok(0)
}
