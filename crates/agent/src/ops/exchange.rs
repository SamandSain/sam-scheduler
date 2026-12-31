//! other export format the command line has: XML, Microsoft Project XML, MPX, SDEF, XLSX, IPMDAR (Schedule and
//! Contract Performance Datasets), UN/CEFACT, CPP, and the XER variants (original source, names, activity IDs), plus
//! read-only Previews of every import format (XER, XML, Microsoft Project, SDEF, XLSX).
//!
//! Exports are reviewed files (`export.NAME.preview` then `export.NAME.commit`, effect file). Where the command line has
//! no Preview of its own (everything but XER and CPP), the Preview builds the file twice in a scratch folder: when both
//! builds are byte-identical the Preview lists the exact size and SHA-256; otherwise (a file that embeds a time) it lists
//! what is decided (format, project, revision, options). The Commit builds the file again into the new file.
//!
//! Imports are reviewed project-less changes on `ReviewedTarget` (`import.NAME.preview` then `import.NAME.commit`), as
//! `projects.create` is: XER, XML, XLSX, Microsoft Project and SDEF. The file is read through `context.input_path`, the
//! export Preview's scratch builds go in `context.scratch`.
//!
//! The export is the command line's own (`workspace export-xer` / `lan export-xer`): its Preview builds the exact
//! file and its approval identity; its Commit builds it again and writes it only if the identity still matches. The
//! file is always new (create-only) and, for a restricted agent, inside a registered export folder.
use super::util::{self, parse};
use crate::error::{AgentError, Code};
use crate::registry::{Area, Builder, Effect};
use crate::review::{Ask, Line, Reviewed, ReviewedTarget, Staged, TargetAsk, TargetRunFn};
use crate::schema::{array, boolean, object, one_of, open_object, string};
use crate::target::{Opened, Targets};
use sam_commands::xer_export::Mode;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(crate) static EXPORT_XER: Reviewed = Reviewed {
    name: "export.xer",
    area: Area::Exchange,
    targets: Targets::Both,
    effect: Effect::File,
    summary: "Export the project as a new XER file (calculated dates or inputs only), reviewed: the Preview reports the exact file, the Commit writes it.",
    schema: || object(json!({
        "file": string("The new XER file. A restricted agent writes only inside its export folders (a bare name goes into the first)."),
        "export_date": string("The export date written into the file, YYYY-MM-DD."),
        "currency": string("The three-letter currency code (for example USD); needed for a project made in SAM."),
        "mode": one_of(&["calculated", "inputs"], "calculated: the current Schedule's dates; inputs: the inputs only."),
        "version": string("One of the XER file versions (for example 15.2). Left out: the version the project came from, or 22.12 and later (the file carries a 22.12 header, or the newer one the project came from; the old name 25.12 or later is still accepted)."),
    }), &["file", "export_date", "currency", "mode"]),
    example: || json!({"file": "D:\\Plans\\exports\\P1000.xer", "export_date": "2026-11-23", "currency": "USD", "mode": "calculated"}),
    stage,
};

pub(crate) fn register(builder: &mut Builder) {
    builder.reviewed(&EXPORT_XER);
    for spec in [
        &EXPORT_XML, &EXPORT_MSP, &EXPORT_MPX, &EXPORT_SDEF, &EXPORT_XLSX, &EXPORT_IPMDAR_SPD, &EXPORT_IPMDAR_CPD,
        &EXPORT_UNCEFACT, &EXPORT_XER_ORIGINAL, &EXPORT_XER_NAMES, &EXPORT_XER_ACTIVITY_IDS, &EXPORT_CPP,
    ] {
        builder.reviewed(spec);
    }
    register_imports(builder);
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    file: String,
    export_date: String,
    currency: String,
    mode: String,
    #[serde(default)]
    version: Option<String>,
}

struct Export {
    path: PathBuf,
    request: Request,
    mode: Mode,
    obs: Option<sam_domain::obs::Directory>,
    version: String,
}

fn export(ask: &Ask<'_>) -> Result<Export, AgentError> {
    let request: Request = parse(ask.request)?;
    let mode = match request.mode.as_str() {
        "calculated" => Mode::Calculated,
        "inputs" => Mode::Inputs,
        _ => return Err(AgentError::invalid("mode is calculated or inputs.")),
    };
    let path = ask.context.output_path_ext(&request.file, &["xer"])?;
    let session = &ask.project.session;
    let obs = match &ask.project.opened {
        Opened::Local { store, .. } => Some(store.obs().map_err(AgentError::from_storage)?),
        Opened::Shared { .. } => None,
    };
    let version = request.version.clone().unwrap_or_else(|| session.default_xer_version().to_owned());
    Ok(Export { path, request, mode, obs, version })
}

fn stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let export = export(ask)?;
    let preview = ask.project.session.preview_xer_export_version(
        &export.path, &export.request.export_date, &export.request.currency, export.obs.as_ref(), export.mode, &export.version,
).map_err(AgentError::from_command)?;
    let report = &preview.report;
    let line = |field: &str, after: String| Line { subject: "XER file".into(), field: field.into(), before: "(none)".into(), after };
    let lines = vec![
        line("File", export.path.display().to_string()),
        line("Version", report.target_version.clone()),
        line("Activities", report.activities.to_string()),
        line("Relationships", report.relationships.to_string()),
        line("Calculated dates", if report.calculated_dates_included { "Included" } else { "Not included" }.into()),
        line("Bytes", report.bytes.to_string()),
        line("SHA-256", report.sha256.clone()),
    ];
    let details = json!({"file": export.path.display().to_string(), "revision": preview.revision, "report": util::to_json(report)?});
    Ok(Staged::file(preview.approval_sha256.clone(), lines, report.warnings.clone(), details, write))
}

fn write(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let export = export(ask)?;
    let report = ask.project.session.commit_xer_export_version(
        &export.path, &export.request.export_date, &export.request.currency, export.obs.as_ref(), export.mode, &export.version, identity,
).map_err(AgentError::from_command)?;
    Ok(json!({"file": export.path.display().to_string(), "report": util::to_json(&report)?}))
}

// ---------------------------------------------------------------------------------------------------------------
// The other export formats.
// ---------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Xml,
    Msp,
    Mpx,
    Sdef,
    Xlsx,
    IpmdarSpd,
    IpmdarCpd,
    Uncefact,
    XerOriginal,
    XerNames,
    XerActivityIds,
}

impl Format {
    /// The file types this export makes: the only extensions an agent may name.
    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Xml | Self::Uncefact => &["xml"],
            Self::Msp => &["mpp", "xml"],
            Self::Mpx => &["mpx"],
            Self::Sdef => &["sdef"],
            Self::Xlsx => &["xlsx"],
            Self::IpmdarSpd | Self::IpmdarCpd => &["zip"],
            Self::XerOriginal | Self::XerNames | Self::XerActivityIds => &["xer"],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Xml => "XML file",
            Self::Msp => "Microsoft Project file",
            Self::Mpx => "MPX file",
            Self::Sdef => "SDEF file",
            Self::Xlsx => "XLSX workbook",
            Self::IpmdarSpd => "IPMDAR Schedule Performance Dataset",
            Self::IpmdarCpd => "IPMDAR Contract Performance Dataset",
            Self::Uncefact => "UN/CEFACT file",
            Self::XerOriginal => "XER file (original source)",
            Self::XerNames => "XER file (names)",
            Self::XerActivityIds => "XER file (activity IDs)",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileRequest {
    file: String,
    #[serde(default)]
    more_projects: Option<Vec<String>>,
    #[serde(default)]
    resources_only: Option<bool>,
    #[serde(default)]
    export_date: Option<String>,
    #[serde(default)]
    currency: Option<String>,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    workbook_template: Option<String>,
    #[serde(default)]
    units: Option<String>,
    #[serde(default)]
    metadata: Option<Value>,
    #[serde(default)]
    template: Option<Value>,
}

fn file_property() -> Value {
    string("The new file. A restricted agent writes only inside its export folders (a bare name goes into the first). Outputs are create-only.")
}

fn file_schema(format: Format) -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert("file".into(), file_property());
    let mut required = vec!["file"];
    let mut add = |name: &str, value: Value| {
        properties.insert(name.into(), value);
    };
    match format {
        Format::Xml => add("more_projects", array(string("A Project ID."), "More projects of the same workspace or server written into the same file (one file holds several projects). Name the file .zip to zip it.")),
        Format::Mpx => add("resources_only", boolean("Write only the resources.")),
        Format::Xlsx => {
            add("export_date", string("The export date, YYYY-MM-DD."));
            add("currency", string("The three-letter currency code, for example USD."));
            add("layout", one_of(&["tables", "subjects"], "tables (default): one worksheet per XER table; subjects: one worksheet per subject with display titles."));
            add("workbook_template", string("A built-in workbook template name (NAME or builtin:NAME); only the template's worksheets and columns are written. Left out: no template."));
            required.extend(["export_date", "currency"]);
        }
        Format::IpmdarSpd => {
            add("units", one_of(&["days", "hours"], "The duration units of the dataset."));
            add("metadata", open_object(json!({}), &[], "Optional dataset metadata (the IPMDAR metadata JSON)."));
            required.push("units");
        }
        Format::IpmdarCpd => add("metadata", open_object(json!({}), &[], "Optional dataset metadata (the IPMDAR metadata JSON).")),
        Format::Uncefact => add("template", open_object(json!({}), &[], "Optional template JSON supplying the fields the UN/CEFACT data map leaves to be entered in a template.")),
        Format::Msp | Format::Sdef | Format::XerOriginal | Format::XerNames | Format::XerActivityIds => {}
    }
    object(Value::Object(properties), &required)
}

fn file_example(format: Format) -> Value {
    match format {
        Format::Xml => json!({"file": "D:\\Plans\\exports\\P1000.xml"}),
        Format::Msp => json!({"file": "D:\\Plans\\exports\\P1000.mpp"}),
        Format::Mpx => json!({"file": "D:\\Plans\\exports\\P1000.mpx"}),
        Format::Sdef => json!({"file": "D:\\Plans\\exports\\P1000.sdef"}),
        Format::Xlsx => json!({"file": "D:\\Plans\\exports\\P1000.xlsx", "export_date": "2026-11-23", "currency": "USD", "layout": "subjects"}),
        Format::IpmdarSpd => json!({"file": "D:\\Plans\\exports\\P1000-spd.zip", "units": "days"}),
        Format::IpmdarCpd => json!({"file": "D:\\Plans\\exports\\P1000-cpd.zip"}),
        Format::Uncefact => json!({"file": "D:\\Plans\\exports\\P1000-uncefact.xml"}),
        Format::XerOriginal => json!({"file": "D:\\Plans\\exports\\P1000-original.xer"}),
        Format::XerNames => json!({"file": "D:\\Plans\\exports\\P1000-names.xer"}),
        Format::XerActivityIds => json!({"file": "D:\\Plans\\exports\\P1000-ids.xer"}),
    }
}

fn refuse_xer(session: &sam_commands::Session) -> Result<(), AgentError> {
    match &session.document().source_xer {
        Some(source) => sam_exchange::xml_import::refuse_xer_export(source).map_err(|e| AgentError::new(Code::NotSupported, e)),
        None => Ok(()),
    }
}

fn json_bytes(value: &Value) -> Result<Vec<u8>, AgentError> {
    serde_json::to_vec(value).map_err(|e| AgentError::invalid(e.to_string()))
}

fn metadata_of(value: &Option<Value>) -> Result<sam_exchange::ipmdar::Metadata, AgentError> {
    match value {
        Some(value) => sam_exchange::ipmdar::Metadata::from_json(&json_bytes(value)?).map_err(AgentError::invalid),
        None => Ok(Default::default()),
    }
}

fn other_session(ask: &Ask<'_>, id: &str) -> Result<sam_commands::Session, AgentError> {
    match &ask.project.opened {
        Opened::Local { store, .. } => sam_commands::Session::open(store, id).map_err(AgentError::from_storage),
        Opened::Shared { client, .. } => {
            let stored = client.open(id).map_err(|e| AgentError::from_server(&e).with_project(id))?.project;
            sam_commands::Session::from_persisted_state(stored.state, stored.revision).map_err(AgentError::from_storage)
        }
    }
}

/// Writes the export to `path` (a new file) and returns the format's own report.
fn write_to(ask: &Ask<'_>, format: Format, request: &FileRequest, path: &Path) -> Result<Value, AgentError> {
    let session = &ask.project.session;
    let need = |value: &Option<String>, name: &str| -> Result<String, AgentError> {
        value.clone().ok_or_else(|| AgentError::invalid(format!("{name} is required for this export.")))
    };
    let report = match format {
        Format::Xml => match request.more_projects.as_deref() {
            Some(more) if !more.is_empty() => {
                let mut sessions = vec![other_session(ask, &ask.project.id)?];
                for id in more {
                    sessions.push(other_session(ask, id)?);
                }
                util::to_json(&sam_commands::xml_exchange::export_xml_set(&sessions, path).map_err(AgentError::from_command)?)?
            }
            _ => util::to_json(&session.export_xml(path).map_err(AgentError::from_command)?)?,
        },
        Format::Msp => util::to_json(&session.export_msp(path).map_err(AgentError::from_command)?)?,
        Format::Mpx => util::to_json(&session.export_mpx(path, request.resources_only.unwrap_or(false)).map_err(AgentError::from_command)?)?,
        Format::Sdef => util::to_json(&session.export_sdef(path).map_err(AgentError::from_command)?)?,
        Format::Xlsx => {
            let (date, currency) = (need(&request.export_date, "export_date")?, need(&request.currency, "currency")?);
            let report = match (request.workbook_template.as_deref(), request.layout.as_deref()) {
                (Some(name), _) => {
                    let template = sam_exchange::xlsx_template::builtin(name.strip_prefix("builtin:").unwrap_or(name)).map_err(AgentError::invalid)?;
                    session.export_xlsx_template(path, &date, &currency, &template).map(|r| util::to_json(&r))
                }
                (None, Some(layout)) if sam_domain::legacy_names::is_source_layout(layout) => session.export_xlsx_compat(path, &date, &currency).map(|r| util::to_json(&r)),
                (None, Some("subjects")) => session.export_xlsx_subjects(path, &date, &currency).map(|r| util::to_json(&r)),
                (None, None | Some("tables")) => session.export_xlsx(path, &date, &currency).map(|r| util::to_json(&r)),
                (None, Some(other)) => return Err(AgentError::invalid(format!("layout is tables, subjects or source, not {other}."))),
            };
            report.map_err(AgentError::from_command)??
        }
        Format::IpmdarSpd => {
            let units = sam_exchange::ipmdar::Units::parse(&need(&request.units, "units")?).map_err(AgentError::invalid)?;
            let obs = match &ask.project.opened {
                Opened::Local { store, .. } => store.obs().ok(),
                Opened::Shared { client, .. } => client.obs().ok(),
            };
            util::to_json(&session.export_ipmdar_spd_with_obs(path, units, &metadata_of(&request.metadata)?, obs.as_ref()).map_err(AgentError::from_command)?)?
        }
        Format::IpmdarCpd => {
            // The OBS gives control accounts their responsible managers; without it, the placeholder (as the command line).
            let obs = match &ask.project.opened {
                Opened::Local { store, .. } => store.obs().ok(),
                Opened::Shared { client, .. } => client.obs().ok(),
            };
            util::to_json(&session.export_ipmdar_cpd_with_obs(path, &metadata_of(&request.metadata)?, obs.as_ref()).map_err(AgentError::from_command)?)?
        }
        Format::Uncefact => {
            let template = match &request.template {
                Some(value) => sam_exchange::uncefact::Template::from_json(&json_bytes(value)?).map_err(AgentError::invalid)?,
                None => Default::default(),
            };
            let stamp = sam_commands::uncefact_exchange::now_stamp().map_err(AgentError::from_command)?;
            util::to_json(&session.export_uncefact(path, &template, &stamp).map_err(AgentError::from_command)?)?
        }
        Format::XerOriginal => {
            refuse_xer(session)?;
            session.export_unchanged_source(path).map_err(AgentError::from_command)?;
            json!({"file": path.display().to_string()})
        }
        Format::XerNames => {
            refuse_xer(session)?;
            util::to_json(&session.export_xer_names(path).map_err(AgentError::from_command)?)?
        }
        Format::XerActivityIds => {
            refuse_xer(session)?;
            util::to_json(&session.export_xer_source_edits(path).map_err(AgentError::from_command)?)?
        }
    };
    Ok(report)
}

/// Builds the file in a scratch folder and returns its report with its size and SHA-256.
fn scratch_build(ask: &Ask<'_>, format: Format, request: &FileRequest, near: &Path, name: &std::ffi::OsStr) -> Result<(Value, u64, String), AgentError> {
    let scratch = ask.context.scratch(near)?;
    let path = scratch.path().join(name);
    let report = write_to(ask, format, request, &path)?;
    let bytes = std::fs::read(&path).map_err(|e| AgentError::new(Code::IoError, sam_domain::file_messages::cannot_open(&path, &e)))?;
    Ok((report, bytes.len() as u64, sam_domain::sha256(&bytes)))
}

fn stage_format(ask: &Ask<'_>, format: Format, run: crate::review::RunFn) -> Result<Staged, AgentError> {
    let request: FileRequest = parse(ask.request)?;
    let path = ask.context.output_path_ext(&request.file, format.extensions())?;
    let name = path.file_name().ok_or_else(|| AgentError::invalid("Name a file, not a folder."))?;
    let (report, size, sha) = scratch_build(ask, format, &request, &path, name)?;
    // A second build: identical bytes mean the Preview can name the exact file; a file that embeds a time cannot.
    let exact = scratch_build(ask, format, &request, &path, name).is_ok_and(|(_, size2, sha2)| size2 == size && sha2 == sha);
    let line = |field: &str, after: String| Line { subject: format.label().into(), field: field.into(), before: "(none)".into(), after };
    let mut lines = vec![
        line("File", path.display().to_string()),
        line("Project", ask.project.id.clone()),
        line("Project revision", ask.expected_revision.to_string()),
    ];
    for (field, value) in [
        ("Export date", &request.export_date), ("Currency", &request.currency), ("Layout", &request.layout),
        ("Workbook template", &request.workbook_template), ("Units", &request.units),
    ] {
        if let Some(value) = value {
            lines.push(line(field, value.clone()));
        }
    }
    if let Some(more) = &request.more_projects {
        lines.push(line("More projects", more.join(", ")));
    }
    if exact {
        lines.push(line("Bytes", size.to_string()));
        lines.push(line("SHA-256", sha.clone()));
    }
    let identity = sam_domain::sha256(&json_bytes(&json!([format.label(), ask.project.id, ask.expected_revision, ask.request]))?);
    let details = json!({"file": path.display().to_string(), "revision": ask.expected_revision, "exact_bytes_in_lines": exact, "bytes": size, "sha256": sha, "report": report});
    Ok(Staged::file(identity, lines, vec![], details, run))
}

fn write_format(ask: &Ask<'_>, format: Format) -> Result<Value, AgentError> {
    let request: FileRequest = parse(ask.request)?;
    let path = ask.context.output_path_ext(&request.file, format.extensions())?;
    let report = write_to(ask, format, &request, &path)?;
    Ok(json!({"file": path.display().to_string(), "report": report}))
}

macro_rules! export_op {
    ($static:ident, $name:literal, $format:expr, $summary:literal, $stage:ident, $write:ident) => {
        pub(crate) static $static: Reviewed = Reviewed {
            name: $name,
            area: Area::Exchange,
            targets: Targets::Both,
            effect: Effect::File,
            summary: $summary,
            schema: || file_schema($format),
            example: || file_example($format),
            stage: $stage,
        };
        fn $stage(ask: &Ask<'_>) -> Result<Staged, AgentError> {
            stage_format(ask, $format, $write)
        }
        fn $write(ask: &Ask<'_>, _identity: &str) -> Result<Value, AgentError> {
            write_format(ask, $format)
        }
    };
}

export_op!(EXPORT_XML, "export.xml", Format::Xml,
    "Export the project (or several projects of the same workspace) as a new source XML file, reviewed.", stage_xml, write_xml);
export_op!(EXPORT_MSP, "export.msp", Format::Msp,
    "Export the project as a new Microsoft Project file with its resources and assignments, reviewed: an .mpp or XML, as the file is named.", stage_msp, write_msp);
export_op!(EXPORT_MPX, "export.mpx", Format::Mpx,
    "Export the project as a new MPX file (or only its resources), reviewed.", stage_mpx, write_mpx);
export_op!(EXPORT_SDEF, "export.sdef", Format::Sdef,
    "Export the scheduled project as a new SDEF file (Standard Data Exchange Format, for U.S. federal construction contracts), with activity costs, early and late dates, float and its standard activity codes, reviewed.", stage_sdef, write_sdef);
export_op!(EXPORT_XLSX, "export.xlsx", Format::Xlsx,
    "Export the project as a new XLSX workbook (SAM's own layout: XER tables, subjects, or a built-in template), reviewed.", stage_xlsx, write_xlsx);
export_op!(EXPORT_IPMDAR_SPD, "export.ipmdar_spd", Format::IpmdarSpd,
    "Export the IPMDAR Schedule Performance Dataset 1.0 (a ZIP of JSON tables) from the saved schedule and project baseline, reviewed.", stage_spd, write_spd);
export_op!(EXPORT_IPMDAR_CPD, "export.ipmdar_cpd", Format::IpmdarCpd,
    "Export the IPMDAR Contract Performance Dataset 1.0 from the saved performance inputs, baseline planned value and budget-rate estimate, reviewed.", stage_cpd, write_cpd);
export_op!(EXPORT_UNCEFACT, "export.uncefact", Format::Uncefact,
    "Export the UN/CEFACT CostScheduleReportDocument XML of the saved schedule and project baseline, reviewed.", stage_uncefact, write_uncefact);
export_op!(EXPORT_XER_ORIGINAL, "export.xer_original", Format::XerOriginal,
    "Export the unchanged original XER the project was imported from, reviewed.", stage_xer_original, write_xer_original);
export_op!(EXPORT_XER_NAMES, "export.xer_names", Format::XerNames,
    "Export the original XER with only the edited names rewritten, reviewed.", stage_xer_names, write_xer_names);
export_op!(EXPORT_XER_ACTIVITY_IDS, "export.xer_activity_ids", Format::XerActivityIds,
    "Export the original XER with only the edited activity IDs rewritten, reviewed.", stage_xer_ids, write_xer_ids);

// CPP: the command line's own Preview (a package review) names the approval; the Commit publishes exactly that package.

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CppRequest {
    file: String,
    template: String,
    #[serde(default)]
    baseline_id: Option<String>,
}

pub(crate) static EXPORT_CPP: Reviewed = Reviewed {
    name: "export.cpp",
    area: Area::Exchange,
    targets: Targets::Both,
    effect: Effect::File,
    summary: "Export the project's saved revision as a new CPP package (a ZIP) from a saved CPP template and an optional baseline, reviewed: the Preview reports the package, the Commit publishes exactly it.",
    schema: || object(json!({
        "file": string("The new .zip file. Outputs are create-only."),
        "template": string("The saved CPP template's name (case does not matter)."),
        "baseline_id": string("A saved baseline's ID. Left out: no baseline."),
    }), &["file", "template"]),
    example: || json!({"file": "D:\\Plans\\exports\\P1000-cpp.zip", "template": "Monthly", "baseline_id": "BL1"}),
    stage: stage_cpp,
};

fn cpp_plan_request(ask: &Ask<'_>, request: &CppRequest) -> Result<sam_commands::cpp_export::Request, AgentError> {
    let library = match &ask.project.opened {
        Opened::Local { store, .. } => store.cpp_templates().map_err(AgentError::from_storage)?,
        Opened::Shared { client, .. } => client.cpp_templates().map_err(|e| AgentError::from_server(&e))?,
    };
    let template = library.templates.get(&request.template.to_lowercase())
.ok_or_else(|| AgentError::new(Code::NotFound, format!("No saved CPP template {}.", request.template)))?
.clone();
    Ok(sam_commands::cpp_export::Request { expected_revision: ask.expected_revision, template, baseline_id: request.baseline_id.clone() })
}

type CppPlanned = (sam_commands::cpp_export::Preview, Option<sam_commands::cpp_export::Planned>);

fn cpp_preview(ask: &Ask<'_>, plan: &sam_commands::cpp_export::Request) -> Result<CppPlanned, AgentError> {
    match &ask.project.opened {
        Opened::Local { .. } => {
            let planned = ask.project.session.plan_cpp(plan).map_err(AgentError::from_command)?;
            Ok((planned.preview.clone(), Some(planned)))
        }
        Opened::Shared { client, .. } => {
            let preview = client.preview_cpp(&ask.project.id, plan).map_err(|e| AgentError::from_server(&e))?;
            Ok((preview, None))
        }
    }
}

fn stage_cpp(ask: &Ask<'_>) -> Result<Staged, AgentError> {
    let request: CppRequest = parse(ask.request)?;
    let path = ask.context.output_path_ext(&request.file, &["zip"])?;
    let plan = cpp_plan_request(ask, &request)?;
    let (preview, _) = cpp_preview(ask, &plan)?;
    let line = |field: &str, after: String| Line { subject: "CPP package".into(), field: field.into(), before: "(none)".into(), after };
    let mut lines = vec![
        line("File", path.display().to_string()),
        line("Project revision", preview.project_revision.to_string()),
        line("Baseline", request.baseline_id.clone().unwrap_or_else(|| "(none)".into())),
        line("Template", request.template.clone()),
        line("Bytes", preview.report.bytes.to_string()),
        line("SHA-256", preview.report.sha256.clone()),
    ];
    for (name, rows) in &preview.report.datasets {
        lines.push(line(&format!("Rows: {name}"), rows.to_string()));
    }
    let warnings = preview.report.notices.clone();
    let details = json!({"file": path.display().to_string(), "preview": util::to_json(&preview)?});
    Ok(Staged::file(preview.preview_sha256.clone(), lines, warnings, details, write_cpp))
}

fn write_cpp(ask: &Ask<'_>, identity: &str) -> Result<Value, AgentError> {
    let request: CppRequest = parse(ask.request)?;
    let path = ask.context.output_path_ext(&request.file, &["zip"])?;
    let plan = cpp_plan_request(ask, &request)?;
    let (preview, planned) = cpp_preview(ask, &plan)?;
    if preview.preview_sha256 != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The CPP package differs from the Preview. Nothing was written; Preview again."));
    }
    match (planned, &ask.project.opened) {
        (Some(planned), _) => {
            let bytes = planned.approved_bytes(identity).map_err(AgentError::from_command)?;
            sam_commands::cpp_export::publish(&path, bytes).map_err(AgentError::from_command)?;
        }
        (None, Opened::Shared { client, .. }) => {
            let approval = sam_commands::lan::PreviewCommit { request: plan, preview_sha256: identity.to_owned() };
            let bytes = client.read_cpp(&ask.project.id, &approval).map_err(|e| AgentError::from_server(&e))?;
            if sam_domain::sha256(&bytes) != preview.report.sha256 {
                return Err(AgentError::new(Code::PreviewMismatch, "The received CPP package differs from the Preview. Nothing was written."));
            }
            sam_commands::cpp_export::publish(&path, &bytes).map_err(AgentError::from_command)?;
        }
        (None, Opened::Local { .. }) => return Err(AgentError::new(Code::Internal, "A local CPP plan was not built.")),
    }
    Ok(json!({"file": path.display().to_string(), "report": util::to_json(&preview.report)?}))
}

// ---------------------------------------------------------------------------------------------------------------
// Imports (reviewed, project-less): `import.NAME.preview` shows what the file would create or replace; the Commit
// saves exactly that, with the same approval check the command line's import uses. The file is read through
// `context.input_path` (a restricted agent reads only its --in-dir folders).
// ---------------------------------------------------------------------------------------------------------------

/// The most an import file may hold.
const MAX_IMPORT_BYTES: u64 = 512 * 1024 * 1024;

fn context_property() -> Value {
    open_object(json!({
        "automatic_scheduling": boolean("The database's Automatic scheduling choice."),
        "level_during_scheduling": boolean("The database's Level resources during scheduling choice."),
        "recalculate_assignment_costs": boolean("The database's Recalculate assignment costs choice."),
        "admin_use_assigned_calendar_conversions": boolean("The database's Use assigned calendar to convert durations choice."),
    }), &["automatic_scheduling", "level_during_scheduling", "recalculate_assignment_costs", "admin_use_assigned_calendar_conversions"],
    "The calculation choices an import file cannot carry; the caller states them explicitly.")
}

fn context_example() -> Value {
    json!({"automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": false})
}

fn import_schema(extra: Value) -> Value {
    let mut properties = serde_json::Map::new();
    properties.insert("file".into(), string("The file to import (it must exist; a restricted agent reads only its read folders)."));
    properties.insert("context".into(), context_property());
    if let Value::Object(extra) = extra {
        properties.extend(extra);
    }
    object(Value::Object(properties), &["file", "context"])
}

fn replace_property() -> Value {
    open_object(json!({}), &[], "Projects to replace: {PROJECT_ID: the stored revision it continues from}. A project not listed must be new.")
}

fn policy_property() -> Value {
    one_of(&["keep_existing", "do_not_import", "update_existing"], "What to do with the file's Responsible Managers (default: the workspace's Admin Preferences setting).")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportRequest {
    file: String,
    context: Value,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    policy: Option<String>,
    #[serde(default)]
    choices: Option<std::collections::BTreeMap<String, sam_commands::xer_import_actions::ImportAction>>,
    #[serde(default)]
    replace: Option<std::collections::BTreeMap<String, i64>>,
    #[serde(default)]
    workbook_template: Option<String>,
    /// XML only: project IDs of the file to add as a new project under the next free ID (ID-1, ID-2,...) when the
    /// workspace already stores them. Left out: as before.
    #[serde(default)]
    copy: Option<Vec<String>>,
}

struct Imported {
    request: ImportRequest,
    context: sam_exchange::project_import::ImportContext,
    bytes: Vec<u8>,
    file_sha256: String,
}

fn read_import(ask: &TargetAsk<'_>) -> Result<Imported, AgentError> {
    let request: ImportRequest = parse(ask.request)?;
    let context = serde_json::from_value(request.context.clone()).map_err(|e| AgentError::invalid(format!("context: {e}")))?;
    let path = ask.context.input_path(&request.file)?;
    let length = std::fs::metadata(&path).map_err(|e| AgentError::new(Code::NotFound, format!("{}: {e}", path.display())))?.len();
    if length > MAX_IMPORT_BYTES {
        return Err(AgentError::invalid(format!("{} is larger than {MAX_IMPORT_BYTES} bytes.", path.display())));
    }
    let bytes = std::fs::read(&path).map_err(|e| AgentError::new(Code::IoError, sam_domain::file_messages::cannot_open(&path, &e)))?;
    let file_sha256 = sam_domain::sha256(&bytes);
    Ok(Imported { request, context, bytes, file_sha256 })
}

fn policy_of(ask: &TargetAsk<'_>, name: Option<&str>) -> Result<sam_domain::obs::ImportPolicy, AgentError> {
    use sam_domain::obs::ImportPolicy::*;
    match name {
        Some("keep_existing") => Ok(KeepExisting),
        Some("do_not_import") => Ok(DoNotImport),
        Some("update_existing") => Ok(UpdateExisting),
        Some(other) => Err(AgentError::invalid(format!("policy is keep_existing, do_not_import or update_existing, not {other}."))),
        None => match ask.opened {
            Opened::Local { store, .. } => Ok(store.admin_preferences().map_err(AgentError::from_storage)?.settings.xer_responsible_manager),
            Opened::Shared { .. } => Ok(Default::default()),
        },
    }
}

fn local_store<'a>(ask: &'a TargetAsk<'_>, what: &str) -> Result<&'a sam_storage::Workspace, AgentError> {
    ask.opened.store().ok_or_else(|| AgentError::new(Code::NotSupported, format!("{what} imports into a local workspace.")))
}

fn import_line(subject: &str, field: &str, after: String) -> Line {
    Line { subject: subject.into(), field: field.into(), before: "(none)".into(), after }
}

/// The lines every import starts with: the file's own identity.
fn file_lines(label: &str, imported: &Imported) -> Vec<Line> {
    vec![
        import_line(label, "File", imported.request.file.clone()),
        import_line(label, "File SHA-256", imported.file_sha256.clone()),
        import_line(label, "File bytes", imported.bytes.len().to_string()),
    ]
}

fn report_lines(label: &str, report: &Value, lines: &mut Vec<Line>) {
    let id = report.get("project_id").and_then(Value::as_str).unwrap_or("(project)");
    lines.push(import_line(label, &format!("Project {id}"), "imported".into()));
    for field in ["activities", "relationships", "source_version"] {
        if let Some(value) = report.get(field) {
            let text = value.as_str().map(str::to_owned).unwrap_or_else(|| value.to_string());
            lines.push(import_line(label, &format!("Project {id}: {field}"), text));
        }
    }
}

fn existing_ids(store: &sam_storage::Workspace) -> Result<Vec<String>, AgentError> {
    Ok(store.list().map_err(AgentError::from_storage)?.into_iter().map(|row| row.id).collect())
}

/// A saved identity for the formats whose command line import has no approval hash of its own: it binds the format,
/// the file's bytes, the import context, the options and the projects the workspace holds now.
fn own_identity(format: &str, imported: &Imported, existing: &[String]) -> Result<String, AgentError> {
    let bound = json!([format, imported.file_sha256, imported.request.context, imported.request.format, existing, imported.request.copy, imported.request.replace]);
    Ok(sam_domain::sha256(&serde_json::to_vec(&bound).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?))
}

// XER: the command line's reviewed import (`workspace import-xer` / `import-xer-actions`).

pub(crate) static IMPORT_XER: ReviewedTarget = ReviewedTarget {
    name: "import.xer",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Import an XER file into the workspace, reviewed: the Preview lists what each project would do (create new, replace at its stored revision, or be excluded); the Commit saves exactly that.",
    schema: || import_schema(json!({
        "encoding": one_of(&["utf-8", "windows-1252"], "The file's text encoding (default utf-8)."),
        "choices": open_object(json!({}), &[], "Per project: {PROJECT_ID: create_new | replace | exclude}. Left out: the command line's default for each project. create_new on a project ID the workspace already holds adds a copy as ID-1, ID-2, ..."),
        "policy": policy_property(),
    })),
    example: || json!({"file": "D:\\Plans\\incoming\\P1000.xer", "context": context_example(), "encoding": "utf-8", "choices": {"P1000": "create_new"}}),
    stage: stage_xer,
};

fn xer_previews(ask: &TargetAsk<'_>, imported: &Imported) -> Result<Vec<sam_exchange::project_import::Preview>, AgentError> {
    let encoding = sam_exchange::TextEncoding::parse(imported.request.encoding.as_deref().unwrap_or("utf-8")).map_err(AgentError::invalid)?;
    let existing = sam_commands::workspace_global_data(local_store(ask, "import.xer")?).map_err(AgentError::from_storage)?;
    let globals = sam_commands::with_environment_global_data(existing).map_err(AgentError::from_command)?;
    let path = ask.context.input_path(&imported.request.file)?;
    sam_commands::preview_workspace_xer_into(&path, encoding, imported.context.clone(), &globals).map_err(AgentError::from_command)
}

/// The import refusal for a stored project ID names the command line's route; an agent has no command line, so its
/// own way (the `choices` parameter) replaces that sentence.
pub(crate) fn agent_import_words(message: String) -> String {
    match message.find(" On the command line use workspace import-xer-actions") {
        Some(at) => {
            let example = message.find("for example ").map(|i| message[i + "for example ".len()..].trim_end_matches(|c| c == '.' || c == ' ').to_owned());
            let tail = match example {
                Some(e) => format!(" Set the `choices` parameter of the import tool with one choice per project ID, for example {e}."),
                None => " Set the `choices` parameter of the import tool with one choice per project ID.".to_owned(),
            };
            format!("{}{}", &message[..at], tail)
        }
        None => message,
    }
}

fn stage_xer(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    let imported = read_import(ask)?;
    let store = local_store(ask, "import.xer")?;
    let previews = xer_previews(ask, &imported)?;
    let choices = imported.request.choices.clone().unwrap_or_default();
    let policy = policy_of(ask, imported.request.policy.as_deref())?;
    let plan = sam_commands::xer_import_actions::review_with_policy(store, &previews, &choices, policy).map_err(|m| AgentError::from_command(agent_import_words(m)))?;
    let mut lines = file_lines("XER import", &imported);
    for row in &plan.rows {
        lines.push(import_line(&format!("Project {}", row.project_id), "Action", row.action.label().into()));
        if row.imported_as != row.project_id {
            lines.push(import_line(&format!("Project {}", row.project_id), "Stored as", row.imported_as.clone()));
        }
        if let Some(revision) = row.stored_revision {
            lines.push(import_line(&format!("Project {}", row.project_id), "Stored revision", revision.to_string()));
        }
        if !row.note.is_empty() {
            lines.push(import_line(&format!("Project {}", row.project_id), "Note", row.note.clone()));
        }
    }
    let reports: Vec<Value> = previews.iter().map(|p| util::to_json(&p.report)).collect::<Result<_, _>>()?;
    let details = json!({"preview_sha256": plan.preview_sha256, "actions": util::to_json(&plan.rows)?, "projects": reports,
        "obs_import": util::to_json(&plan.obs)?, "responsible_manager_policy": util::to_json(&plan.policy)?});
    Ok(Staged::target(plan.preview_sha256, lines, vec![], details, commit_xer))
}

fn commit_xer(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    let imported = read_import(ask)?;
    let Opened::Local { path, .. } = ask.opened else { return Err(AgentError::new(Code::NotSupported, "import.xer imports into a local workspace.")) };
    let previews = xer_previews(ask, &imported)?;
    let choices = imported.request.choices.clone().unwrap_or_default();
    let policy = policy_of(ask, imported.request.policy.as_deref())?;
    let outcome = sam_commands::xer_import_actions::commit_reviewed_at_with_policy(path, previews, &choices, policy, identity)
.map_err(|m| AgentError::from_command(agent_import_words(m)))?;
    // As the command line: a project that was added takes the default financial period calendar (under the ID it was
    // stored as: a copy of a stored project is named ID-1, ID-2,...).
    for project in &outcome.imported {
        let _ = sam_commands::finance_dictionary::seed_default_calendar(path, &project.project_id);
    }
    util::to_json(&outcome)
}

// XML and XLSX: the reviewed import with Responsible Managers (`workspace import-xml`, `import-xlsx`).

fn obs_request(imported: &Imported, format: &str) -> Result<sam_commands::obs_import::FileRequest, AgentError> {
    let source = match format {
        "xml" => sam_commands::obs_import::FileSource::Xml { bytes: imported.bytes.clone() },
        _ => {
            let template = match imported.request.workbook_template.as_deref() {
                Some(name) => Some(sam_exchange::xlsx_template::builtin(name.strip_prefix("builtin:").unwrap_or(name)).map_err(AgentError::invalid)?),
                None => None,
            };
            sam_commands::obs_import::FileSource::Xlsx { bytes: imported.bytes.clone(), template }
        }
    };
    Ok(sam_commands::obs_import::FileRequest {
        source,
        context: imported.context.clone(),
        expected_revisions: imported.request.replace.clone().unwrap_or_default(),
        new_copies: imported.request.copy.clone().unwrap_or_default().into_iter().collect(),
    })
}

pub(crate) static IMPORT_XML: ReviewedTarget = ReviewedTarget {
    name: "import.xml",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Import an XML file (or a .zip holding one), every project in it, into the workspace, reviewed: the Preview lists the projects and Responsible Manager changes; the Commit saves exactly that.",
    schema: || import_schema(json!({"replace": replace_property(), "policy": policy_property(), "copy": array(string("A project ID in the file."), "Project IDs of the file to add as a new project named ID-1, ID-2, ... when the workspace already stores that ID.")})),
    example: || json!({"file": "D:\\Plans\\incoming\\P1000.xml", "context": context_example()}),
    stage: stage_xml_import,
};

pub(crate) static IMPORT_XLSX: ReviewedTarget = ReviewedTarget {
    name: "import.xlsx",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Import an XLSX workbook (SAM's table or subjects layout, or a built-in template) into the workspace, reviewed: the Preview lists the projects; the Commit saves exactly that.",
    schema: || import_schema(json!({"replace": replace_property(), "workbook_template": string("A built-in workbook template name (NAME or builtin:NAME) the workbook was written with.")})),
    example: || json!({"file": "D:\\Plans\\incoming\\P1000.xlsx", "context": context_example()}),
    stage: stage_xlsx_import,
};

fn stage_obs(ask: &TargetAsk<'_>, format: &'static str, label: &str, run: TargetRunFn) -> Result<Staged, AgentError> {
    let imported = read_import(ask)?;
    let store = local_store(ask, label)?;
    let request = obs_request(&imported, format)?;
    let stored: std::collections::BTreeSet<String> = existing_ids(store)?.into_iter().collect();
    let (members, policy, copy_notes) = request.members_with_copies(&stored).map_err(AgentError::from_command)?;
    let policy = match (format, imported.request.policy.as_deref()) {
        ("xml", Some(name)) => policy_of(ask, Some(name))?,
        _ => policy,
    };
    let mut lines = file_lines(label, &imported);
    for note in &copy_notes {
        lines.push(import_line(label, "Copy", note.clone()));
    }
    for (revision, document) in &members {
        let id = &document.input.project.id;
        lines.push(import_line(&format!("Project {id}"), "Action", if *revision > 0 { format!("Replace (stored revision {revision})") } else { "Create new".into() }));
    }
    let preview = if format == "xlsx" {
        request.preview_local_workbook(store).map(Some).map_err(AgentError::from_command)?
    } else {
        sam_commands::obs_import::preview_with_policy(store, &members, policy).map_err(AgentError::from_command)?
    };
    let (identity, details) = match preview {
        Some(preview) => {
            for (id, node) in &preview.additions {
                lines.push(import_line("Responsible Managers", &format!("Add {id}"), util::to_json(node)?.to_string()));
            }
            for note in &preview.notes {
                lines.push(import_line("Responsible Managers", "Note", note.clone()));
            }
            (preview.preview_sha256.clone(), json!({"preview": util::to_json(&preview)?}))
        }
        None => {
            // Nothing for the Responsible Manager review: a single new project, as the command line saves it directly.
            let existing = existing_ids(store)?;
            if members.len() != 1 || members[0].0 != 0 || existing.contains(&members[0].1.input.project.id) {
                return Err(AgentError::new(Code::NotSupported, "This file needs the reviewed import with Responsible Managers; use replace for existing projects."));
            }
            (own_identity(label, &imported, &existing)?, json!({"projects": [members[0].1.input.project.id.clone()]}))
        }
    };
    Ok(Staged::target(identity, lines, vec![], details, run))
}

fn commit_obs(ask: &TargetAsk<'_>, format: &'static str, label: &str, identity: &str) -> Result<Value, AgentError> {
    let imported = read_import(ask)?;
    let request = obs_request(&imported, format)?;
    let mut store = ask.opened.writable_store()?;
    let stored: std::collections::BTreeSet<String> = existing_ids(&store)?.into_iter().collect();
    let (members, policy, _) = request.members_with_copies(&stored).map_err(AgentError::from_command)?;
    let policy = match (format, imported.request.policy.as_deref()) {
        ("xml", Some(name)) => policy_of(ask, Some(name))?,
        _ => policy,
    };
    let has_preview = sam_commands::obs_import::preview_with_policy(&store, &members, policy).map_err(AgentError::from_command)?.is_some();
    if format == "xlsx" {
        return util::to_json(&request.commit_local_workbook(&mut store, identity).map_err(AgentError::from_command)?);
    }
    if has_preview {
        return util::to_json(&sam_commands::obs_import::commit_with_policy(&mut store, members, policy, identity).map_err(AgentError::from_command)?);
    }
    let existing = existing_ids(&store)?;
    if own_identity(label, &imported, &existing)? != identity {
        return Err(AgentError::new(Code::PreviewMismatch, "The file or the workspace changed since the Preview. Nothing was saved."));
    }
    let [(0, document)] = members.as_slice() else { return Err(AgentError::new(Code::NotSupported, "This file needs the reviewed import with Responsible Managers.")) };
    let mut session = sam_commands::Session::new(document.clone()).map_err(AgentError::from_command)?;
    let revision = session.save(&mut store).map_err(AgentError::from_storage)?;
    Ok(json!({"project": document.input.project.id, "saved_revision": revision}))
}

fn stage_xml_import(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    stage_obs(ask, "xml", "XML import", commit_xml_import)
}

fn commit_xml_import(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_obs(ask, "xml", "XML import", identity)
}

fn stage_xlsx_import(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    stage_obs(ask, "xlsx", "XLSX import", commit_xlsx_import)
}

fn commit_xlsx_import(ask: &TargetAsk<'_>, identity: &str) -> Result<Value, AgentError> {
    commit_obs(ask, "xlsx", "XLSX import", identity)
}

// Microsoft Project (.mpp, XML or MPX) and SDEF: one new project, saved after the review.

pub(crate) static IMPORT_MSP: ReviewedTarget = ReviewedTarget {
    name: "import.msp",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Import a Microsoft Project file, .mpp, XML or MPX (one project with its resources and assignments) as a new project, or in place of the one with its ID, reviewed.",
    schema: || import_schema(json!({"format": one_of(&["xml", "mpp", "mpx"], "The file's format (default xml; an .mpp file is seen by itself)."),
        "replace": replace_property()})),
    example: || json!({"file": "D:\\Plans\\incoming\\plan.xml", "context": context_example(), "format": "xml"}),
    stage: stage_msp_import,
};

pub(crate) static IMPORT_SDEF: ReviewedTarget = ReviewedTarget {
    name: "import.sdef",
    area: Area::Exchange,
    targets: Targets::Local,
    effect: Effect::Project,
    summary: "Import an SDEF file (one project, no resources; what SDEF cannot carry is refused) as a new project, reviewed.",
    schema: || import_schema(json!({})),
    example: || json!({"file": "D:\\Plans\\incoming\\plan.sdef", "context": context_example()}),
    stage: stage_sdef_import,
};

/// The file's project as the format's own import check builds it, and the report it shows.
fn single_check(imported: &Imported, msp: bool) -> Result<(Value, sam_commands::Session, Option<String>), AgentError> {
    if msp {
        use sam_exchange::msp_xml::Format;
        let format = Format::parse(imported.request.format.as_deref().unwrap_or("xml")).map_err(AgentError::invalid)?;
        let format = Format::of_file(&imported.bytes, format);
        let (checked, session) = sam_commands::msp_exchange::import_check(format, imported.bytes.clone(), imported.context.clone()).map_err(AgentError::from_command)?;
        let approval = if format != Format::Mpx { Some(sam_commands::msp_exchange::approval(&checked, &session).map_err(AgentError::from_command)?) } else { None };
        Ok((util::to_json(&checked.report)?, session, approval))
    } else {
        let (checked, session) = sam_commands::sdef_exchange::import_check(imported.bytes.clone(), imported.context.clone()).map_err(AgentError::from_command)?;
        Ok((util::to_json(&checked.report)?, session, None))
    }
}

/// The project as it is saved: a new one, or with `replace` the next version of the one the workspace has.
fn single_target(imported: &Imported, store: &sam_storage::Workspace, session: sam_commands::Session, existing: &[String], msp: bool) -> Result<sam_commands::Session, AgentError> {
    let id = session.document().input.project.id.clone();
    let replace = imported.request.replace.as_ref();
    if let Some(other) = replace.and_then(|asked| asked.keys().find(|asked| **asked != id)) {
        return Err(AgentError::invalid(format!("replace names {other}, and the file holds project {id}.")));
    }
    if !existing.contains(&id) {
        return if replace.is_some_and(|asked| !asked.is_empty()) { Err(AgentError::invalid(format!("Project {id} is not in the workspace, so there is nothing to replace."))) } else { Ok(session) };
    }
    let Some(revision) = replace.and_then(|asked| asked.get(&id)) else {
        let how = if msp { "; name it in replace to save the file as its next version" } else { "; this import creates a new project" };
        return Err(AgentError::new(Code::InvalidEdit, format!("Project {id} is already in the workspace{how}.")));
    };
    let mut stored = sam_commands::Session::open(store, &id).map_err(AgentError::from_storage)?;
    if stored.revision() != *revision {
        return Err(AgentError::new(Code::RevisionConflict, format!("Project {id} is at revision {} now, not {revision}. Read it again.", stored.revision())));
    }
    stored.take_newer_file(session.state()).map_err(AgentError::from_command)?;
    Ok(stored)
}

fn stage_single(ask: &TargetAsk<'_>, msp: bool, label: &'static str, run: TargetRunFn) -> Result<Staged, AgentError> {
    let imported = read_import(ask)?;
    let store = local_store(ask, label)?;
    let (report, session, approval) = single_check(&imported, msp)?;
    let existing = existing_ids(store)?;
    let target = single_target(&imported, store, session, &existing, msp)?;
    let mut lines = file_lines(label, &imported);
    report_lines(label, &report, &mut lines);
    if target.revision() > 0 {
        lines.push(import_line(label, "Replaces", format!("revision {}, which stays in Revision History", target.revision())));
    }
    let identity = match approval {
        Some(approval) => sam_domain::sha256(&serde_json::to_vec(&json!([approval, imported.file_sha256, existing, imported.request.replace])).map_err(|e| AgentError::new(Code::Internal, e.to_string()))?),
        None => own_identity(label, &imported, &existing)?,
    };
    Ok(Staged::target(identity, lines, vec![], json!({"import": report}), run))
}

fn commit_single(ask: &TargetAsk<'_>, msp: bool, label: &'static str) -> Result<Value, AgentError> {
    let imported = read_import(ask)?;
    let (report, session, approval) = single_check(&imported, msp)?;
    let mut store = ask.opened.writable_store()?;
    let id = session.document().input.project.id.clone();
    let existing = existing_ids(&store)?;
    let mut session = single_target(&imported, &store, session, &existing, msp)?;
    let _ = (label, approval);
    let revision = session.save(&mut store).map_err(AgentError::from_storage)?;
    Ok(json!({"project": id, "saved_revision": revision, "import": report}))
}

fn stage_msp_import(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    stage_single(ask, true, "Microsoft Project import", commit_msp_import)
}

fn commit_msp_import(ask: &TargetAsk<'_>, _identity: &str) -> Result<Value, AgentError> {
    commit_single(ask, true, "Microsoft Project import")
}

fn stage_sdef_import(ask: &TargetAsk<'_>) -> Result<Staged, AgentError> {
    stage_single(ask, false, "SDEF import", commit_sdef_import)
}

fn commit_sdef_import(ask: &TargetAsk<'_>, _identity: &str) -> Result<Value, AgentError> {
    commit_single(ask, false, "SDEF import")
}

fn register_imports(builder: &mut Builder) {
    for spec in [&IMPORT_XER, &IMPORT_XML, &IMPORT_XLSX, &IMPORT_MSP, &IMPORT_SDEF] {
        builder.reviewed_target(spec);
    }
}

#[cfg(test)]
mod agent_words_tests {
    use super::agent_import_words;

    #[test]
    fn the_import_refusal_names_the_agents_choices_parameter_not_the_command_line() {
        let command_line = "Project MGCC already exists in this workspace. Choose Create New Project (adds a copy as MGCC-1), Replace Project or Exclude from import for it; nothing was imported. On the command line use workspace import-xer-actions DB FILE ENCODING CONTEXT.json CHOICES.json, where CHOICES.json holds one choice per project ID, for example {\"MGCC\": \"replace\"} (create_new, replace or exclude).";
        let words = agent_import_words(command_line.to_owned());
        assert!(!words.contains("command line") && !words.contains("import-xer-actions"), "{words}");
        assert!(words.contains("`choices` parameter") && words.contains("{\"MGCC\": \"replace\"}"), "{words}");
        assert!(words.starts_with("Project MGCC already exists"), "{words}");
        assert_eq!(agent_import_words("Another refusal.".to_owned()), "Another refusal.");
    }
}
