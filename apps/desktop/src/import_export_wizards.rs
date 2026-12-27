//! File > Import and File > Export wizard pages (EXCHANGE-017): which formats and information types SAM
//! offers in each direction, with the version, privilege and file-extension limits, and a stated refusal for
//! an entry SAM does not support. The same table drives the list the two dialogs show and the extension
//! refusal when a file name is chosen. The 22.12 release's wizards (the standard "Importing information using a wizard"
//! help) offer more entries than SAM builds; SAM's own specification is this table, and the entries
//! offers that SAM refuses are listed with the reason, so the difference is visible instead of silent.

use crate::lang::told;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Import,
    Export,
}

/// Where an entry can be used. Every format SAM builds is a page of the File dialog (X-a reference case moved the last
/// command-line-only entries, Microsoft Project XML and MPX, to dialog pages).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Availability {
    /// A page of the File dialog.
    Dialog,
    /// Not supported; the text is the reason shown to the user.
    Refused(&'static str),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub(crate) name: &'static str,
    /// Lower-case file extensions with the dot, longest first (".sam.json" before ".json").
    pub(crate) extensions: &'static [&'static str],
    pub(crate) availability: Availability,
    /// The information types the entry carries.
    pub(crate) subjects: &'static str,
    /// The format versions accepted or written.
    pub(crate) versions: &'static str,
    /// The privilege the standard behaviour requires and what SAM requires instead; empty when neither names one.
    pub(crate) privilege: &'static str,
}

const NO_PROFILES: &str = "SAM has no security profiles: use is not restricted.";

const IMPORTS: &[Entry] = &[
    Entry { name: "SAM project", extensions: &[".sam.json"], availability: Availability::Dialog, subjects: "one project with every SAM record", versions: "SAM project version", privilege: "" },
    Entry { name: "XER File", extensions: &[".xer"], availability: Availability::Dialog, subjects: "projects, WBS, activities, relationships, calendars, resources, assignments, codes and the other reviewed tables; unreviewed tables are kept as imported", versions: "XER 1.0, 5.0 through 23.12, and 24.1 through 26.11", privilege: "" },
    Entry { name: "XML File", extensions: &[".xml", ".zip"], availability: Availability::Dialog, subjects: "one project: WBS, activities, relationships, calendars, resources, rates, assignments", versions: "the source XML profile; a .zip must hold exactly one project XML", privilege: "" },
    Entry { name: "Microsoft Project XML", extensions: &[".xml"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars with their exceptions, resources and assignments", versions: "Microsoft Project XML", privilege: "" },
    Entry { name: "Microsoft Project MPX", extensions: &[".mpx"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars with exceptions, the project header, resources and assignments", versions: "MPX", privilege: "" },
    Entry { name: "Spreadsheet (XLSX)", extensions: &[".xlsx"], availability: Availability::Dialog, subjects: "the XER tables, or one worksheet per subject; SAM's own layout", versions: "SAM workbook layouts (tables, subjects)", privilege: "Shared Excel import requires the global Import XLSX privilege and access to the destination. " },
    Entry { name: "SDEF (Standard Data Exchange Format)", extensions: &[".sdef"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars and progress, no resources", versions: "SDEF", privilege: "" },
    Entry { name: "Microsoft Project binary (MPP)", extensions: &[".mpp"], availability: Availability::Refused("SAM does not read the Microsoft Project binary (.mpp) format. Save the plan from Microsoft Project as XML or MPX and import that."), subjects: "", versions: "", privilege: "" },
    Entry { name: "Spreadsheet (XLS)", extensions: &[".xls"], availability: Availability::Refused("SAM does not read the older Excel .xls format. Save the workbook as .xlsx, in SAM's layout, and import that."), subjects: "", versions: "", privilege: "XLS import requires the Project Superuser security profile. " },
    Entry { name: "IPMDAR dataset", extensions: &[], availability: Availability::Refused("IPMDAR is an export-only format here; there is nothing to import. `ipmdar-check FILE` validates a dataset."), subjects: "", versions: "", privilege: "" },
];

const EXPORTS: &[Entry] = &[
    Entry { name: "SAM project", extensions: &[".sam.json"], availability: Availability::Dialog, subjects: "one project with every SAM record", versions: "SAM project version", privilege: "" },
    Entry { name: "Schedule table (CSV)", extensions: &[".csv"], availability: Availability::Dialog, subjects: "activities with the current calculated dates", versions: "", privilege: "" },
    Entry { name: "XER File", extensions: &[".xer"], availability: Availability::Dialog, subjects: "inputs (and the original source schedule with name and Activity ID edits for an imported project); a linked schedule when projects are linked", versions: "XER 22.12 header; calculated dates are not written", privilege: "" },
    Entry { name: "XML File", extensions: &[".xml", ".zip"], availability: Availability::Dialog, subjects: "the imported XML with only the edited names, durations and lags rewritten; offered for a project that came from XML", versions: "the source XML profile; a .zip writes the XML in a one-file archive", privilege: "" },
    Entry { name: "Microsoft Project XML", extensions: &[".xml"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars with their exceptions, resources and assignments; the WBS as summary tasks, dates not written (Microsoft Project calculates them)", versions: "Microsoft Project XML", privilege: "" },
    Entry { name: "Microsoft Project MPX", extensions: &[".mpx"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars with exceptions, resources and assignments (the command line also writes resources only)", versions: "MPX", privilege: "" },
    Entry { name: "Spreadsheet (XLSX)", extensions: &[".xlsx"], availability: Availability::Dialog, subjects: "the XER tables, or one worksheet per subject; SAM's own layout", versions: "SAM workbook layouts (tables, subjects)", privilege: "" },
    Entry { name: "IPMDAR Schedule Performance Dataset", extensions: &[".zip"], availability: Availability::Dialog, subjects: "the saved schedule and the project baseline, as a ZIP", versions: "IPMDAR Schedule Performance Dataset 1.0", privilege: "" },
    Entry { name: "IPMDAR Contract Performance Dataset", extensions: &[".zip"], availability: Availability::Dialog, subjects: "the saved earned-value inputs, the baseline's planned value and the budget-rate estimate at completion, as a ZIP", versions: "IPMDAR Contract Performance Dataset 1.0", privilege: "" },
    Entry { name: "CPP", extensions: &[".zip"], availability: Availability::Dialog, subjects: "saved schedule, logic, assignments, uncertainty and calendar datasets", versions: "SAM CPP export profile 1", privilege: "Shared export requires full project view. Shared template edits require the CPP template privilege." },
    Entry { name: "SDEF (Standard Data Exchange Format)", extensions: &[".sdef"], availability: Availability::Dialog, subjects: "one project's activities, relationships, calendars, progress, costs, dates, float and activity codes, flat", versions: "SDEF", privilege: "" },
    Entry { name: "Microsoft Project binary (MPP)", extensions: &[".mpp"], availability: Availability::Refused("SAM does not write the Microsoft Project binary (.mpp) format. Export Microsoft Project XML instead."), subjects: "", versions: "", privilege: "" },
    Entry { name: "Spreadsheet (XLS)", extensions: &[".xls"], availability: Availability::Refused("SAM does not write the older Excel .xls format. Export .xlsx instead."), subjects: "", versions: "", privilege: "" },
    Entry { name: "XER for older versions", extensions: &[".xer"], availability: Availability::Dialog, subjects: "the project, as the contractor-manager export: the Project Manager XER of the same project with the chosen version in the header (Project only; Resource Only is Project Manager)", versions: "6.1 or later (default) and 5.0, in the version-list layout", privilege: "" },
    Entry { name: "UN/CEFACT XML", extensions: &[".xml"], availability: Availability::Dialog, subjects: "the saved schedule and the project baseline as a CostScheduleReportDocument; export only", versions: "SAM's UN/CEFACT profile", privilege: "" },
];

pub(crate) fn entries(direction: Direction) -> &'static [Entry] {
    match direction {
        Direction::Import => IMPORTS,
        Direction::Export => EXPORTS,
    }
}

fn extension_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_ascii_lowercase();
    if name.ends_with(".sam.json") {
        return ".sam.json".into();
    }
    name.rfind('.').map(|at| name[at..].to_owned()).unwrap_or_default()
}

/// The entry a file name belongs to, if its extension names one that is not a File dialog page. Extensions
/// the dialog pages share (.xml,.zip) name no entry here: the page the user is on decides them.
fn unavailable_for(direction: Direction, path: &str) -> Option<&'static Entry> {
    let extension = extension_of(path);
    if extension.is_empty() {
        return None;
    }
    entries(direction).iter().find(|e| e.availability != Availability::Dialog && e.extensions.contains(&extension.as_str()))
}

/// The refusal for a chosen file name whose extension SAM's wizard does not take in this direction, or Ok.
pub(crate) fn check_path(direction: Direction, path: &str) -> Result<(), String> {
    match unavailable_for(direction, path) {
        None => Ok(()),
        Some(entry) => Err(match entry.availability {
            Availability::Refused(why) => why.to_owned(),
            Availability::Dialog => unreachable!("dialog entries are never unavailable"),
        }),
    }
}

/// One line per entry for the dialog list: name, where it is available, extensions, subjects, versions and
/// privilege, or the stated refusal.
pub(crate) fn lines(direction: Direction) -> Vec<String> {
    entries(direction)
.iter()
.map(|e| match e.availability {
            Availability::Refused(why) => {
                let privilege = if e.privilege.is_empty() { String::new() } else { format!(" ({})", e.privilege.trim()) };
                format!("{}: not supported. {why}{privilege}", e.name)
            }
            other => {
                let place = match other {
                    Availability::Dialog => "in this dialog",
                    Availability::Refused(_) => unreachable!(),
                };
                let extensions = if e.extensions.is_empty() { String::new() } else { format!(" [{}]", e.extensions.join(" ")) };
                let versions = if e.versions.is_empty() { String::new() } else { format!(" Versions: {}.", e.versions) };
                let privilege = if e.privilege.is_empty() { String::new() } else { format!(" {}{NO_PROFILES}", e.privilege) };
                format!("{}{extensions}: {place}. Carries {}.{versions}{privilege}", e.name, e.subjects)
            }
        })
.collect()
}

/// The collapsible list the File dialog shows under its heading.
pub(crate) fn show(ui: &mut eframe::egui::Ui, direction: Direction) {
    let title = match direction {
        Direction::Import => "Import formats and restrictions",
        Direction::Export => "Export formats and restrictions",
    };
    ui.collapsing(told(title), |ui| {
        // The list scrolls inside the dialog, so the buttons under it stay in view.
        eframe::egui::ScrollArea::vertical().id_salt("export-formats-list").max_height(150.).auto_shrink([false, true]).show(ui, |ui| {
            for line in lines(direction) {
                ui.small(told(line));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_matching_takes_the_compound_sam_extension_and_ignores_case() {
        assert_eq!(extension_of("C:\\a\\Plan.SAM.JSON"), ".sam.json");
        assert_eq!(extension_of("/x/plan.v2.XLSX"), ".xlsx");
        assert_eq!(extension_of("noextension"), "");
    }

    #[test]
    fn unsupported_extensions_are_refused_with_the_reason_in_each_direction() {
        let e = check_path(Direction::Import, "plan.mpp").unwrap_err();
        assert!(e.contains("Microsoft Project binary") && e.contains("XML or MPX"), "{e}");
        let e = check_path(Direction::Import, "plan.XLS").unwrap_err();
        assert!(e.contains(".xlsx"), "{e}");
        let e = check_path(Direction::Export, "out.mpp").unwrap_err();
        assert!(e.contains("does not write"), "{e}");
        // MPX is written too since C10 MPX: both directions take it.
        assert!(check_path(Direction::Export, "out.MPX").is_ok());
        assert!(check_path(Direction::Import, "plan.mpx").is_ok());
    }

    #[test]
    fn dialog_pages_and_shared_extensions_are_not_refused() {
        for (direction, path) in [
            (Direction::Import, "a.sam.json"),
            (Direction::Import, "a.xer"),
            (Direction::Import, "a.xml"),
            (Direction::Import, "a.zip"),
            (Direction::Import, "a.xlsx"),
            (Direction::Import, "a.sdef"),
            (Direction::Import, "a.mpx"),
            (Direction::Export, "a.xlsx"),
            (Direction::Export, "a.sdef"),
            (Direction::Export, "a.csv"),
            (Direction::Export, "a.xer"),
            (Direction::Export, "a.xml"),
            (Direction::Export, "a.sam.json"),
            (Direction::Export, "a"),
        ] {
            assert!(check_path(direction, path).is_ok(), "{path}");
        }
    }

    #[test]
    fn the_matrix_states_the_compat_only_entries_and_every_refusal_has_a_reason() {
        let imports = lines(Direction::Import);
        let exports = lines(Direction::Export);
        assert!(imports.iter().any(|l| l.starts_with("IPMDAR dataset: not supported") && l.contains("export-only")));
        assert!(imports.iter().any(|l| l.contains("Spreadsheet (XLS)") && l.contains("Project Superuser")));
        assert!(imports.iter().any(|l| l.contains("Spreadsheet (XLSX)") && l.contains("Import XLSX") && l.contains("no security profiles")));
        assert!(exports.iter().any(|l| l.starts_with("XER for older versions [.xer]: in this dialog")));
        assert!(!imports.iter().any(|l| l.starts_with("XER for older")), "export-only in the standard behaviour");
        // UN/CEFACT, both IPMDAR datasets, SDEF and the workbook are pages of the dialog now (X-a reference case).
        for name in ["UN/CEFACT XML", "IPMDAR Schedule Performance Dataset", "IPMDAR Contract Performance Dataset", "SDEF", "Spreadsheet (XLSX)"] {
            assert!(exports.iter().any(|l| l.starts_with(name) && l.contains("in this dialog")), "{name}");
        }
        assert!(!imports.iter().any(|l| l.starts_with("UN/CEFACT")), "UN/CEFACT is export-only");
        // Microsoft Project XML is a page in both directions (X-a reference case); MPX is import only and its export is refused in words.
        assert!(exports.iter().any(|l| l.starts_with("Microsoft Project XML") && l.contains("in this dialog")));
        // MPX is written since C10 MPX.
        assert!(!exports.iter().any(|l| l.starts_with("Microsoft Project MPX: not supported")));
        assert!(!imports.iter().chain(&exports).any(|l| l.contains("command line only")), "no entry is command-line only now");
        for name in ["SDEF", "Spreadsheet (XLSX)", "Microsoft Project XML", "Microsoft Project MPX"] {
            assert!(imports.iter().any(|l| l.starts_with(name) && l.contains("in this dialog")), "{name}");
        }
        for entry in IMPORTS.iter().chain(EXPORTS) {
            if let Availability::Refused(why) = entry.availability {
                assert!(why.len() > 20, "{}", entry.name);
            }
        }
    }

    #[test]
    fn xer_import_states_its_version_range() {
        assert!(lines(Direction::Import).iter().any(|l| l.contains("XER 1.0, 5.0 through 23.12, and 24.1 through 26.11")));
    }
}
