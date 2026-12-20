//! SAM's project risk register in and out of an XER (CONTROLS-008 part 2 of 3).
//!
//! Out: `export_with_risks` is the ordinary input-only export with two extra tables placed just before the end line:
//! `SAMRISK` (one row per risk) and `SAMRISKLVL` (the scoring matrix: probability levels, impact levels and score
//! bands). In: `risks_from_xer` reads them back into the domain types and validates them; nothing is saved here, so
//! the reviewed risk Preview (`sam_commands::risk_network`) names the change.
//!
//! These table and column names are SAM's OWN, not the standard. The standard help page 49098 and the retained evidence give no
//! risk table, so no parity is claimed and itself will not read these tables (it is expected to ignore or
//! refuse unknown tables; the testing-round capture must confirm which). The names are all in the constants below, so
//! a captured risk XER corrects them in one place. Free text is escaped (backslash, tab, CR, LF) so one risk is
//! one XER row; owners and activities are written by SAM ID.
use crate::XerDocument;
use sam_domain::risk::{self, Band, Level, ProjectRisk, RiskMatrix, RiskStatus};
use sam_domain::workspace::ProjectDocument;

const RISK: &str = "SAMRISK";
const RISK_FIELDS: [&str; 16] = [
    "risk_id", "risk_name", "risk_descr", "risk_status", "risk_type", "owner_id", "identified_by", "date_identified",
    "cause", "effect", "probability", "cost_impact", "schedule_impact", "task_ids", "response_plan", "cost_exposure",
];
const LEVELS: &str = "SAMRISKLVL";
const LEVEL_FIELDS: [&str; 4] = ["axis", "seq_num", "label", "value"];
/// gapsF2b: a probability level's percent or an impact level's cost (the standard exposure cost); older files omit the column.
const AMOUNT_FIELD: &str = "amount";
const SEPARATOR: char = '|';

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\t', "\\t").replace('\r', "\\r").replace('\n', "\\n")
}

fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('n') => out.push('\n'),
            _ => return Err("A risk table cell has an unknown escape sequence.".into()),
        }
    }
    Ok(out)
}

fn status_text(status: RiskStatus) -> String {
    serde_json::to_value(status).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn status_of(text: &str) -> Result<RiskStatus, String> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|_| format!("Unknown risk status {text:?} in the file."))
}

fn opt(value: &Option<String>) -> String {
    value.as_deref().map(escape).unwrap_or_default()
}

fn some(text: &str) -> Result<Option<String>, String> {
    Ok(if text.is_empty() { None } else { Some(unescape(text)?) })
}

/// The SAMRISK rows of `risks` (nothing for an empty list).
fn rows_text(risks: &[ProjectRisk]) -> Result<String, String> {
    if risks.is_empty() {
        return Ok(String::new());
    }
    let mut text = format!("%T\t{RISK}\r\n%F\t{}\r\n", RISK_FIELDS.join("\t"));
    for r in risks {
        if r.activity_ids.iter().any(|a| a.contains(SEPARATOR)) {
            return Err(format!("Risk {} links an activity ID containing '{SEPARATOR}', which the risk table cannot carry.", r.id));
        }
        let cells = [
            escape(&r.id),
            escape(&r.name),
            escape(&r.description),
            status_text(r.status),
            opt(&r.category),
            opt(&r.owner_resource_id),
            opt(&r.identified_by),
            opt(&r.date_identified),
            escape(&r.cause),
            escape(&r.effect),
            opt(&r.probability),
            opt(&r.cost_impact),
            opt(&r.schedule_impact),
            r.activity_ids.iter().map(|a| escape(a)).collect::<Vec<_>>().join(&SEPARATOR.to_string()),
            escape(&r.response_plan),
            opt(&r.cost_exposure),
        ];
        text.push_str(&format!("%R\t{}\r\n", cells.join("\t")));
    }
    Ok(text)
}

/// The SAMRISKLVL table: the scoring matrix.
fn levels_text(matrix: &RiskMatrix) -> String {
    let mut text = format!("%T\t{LEVELS}\r\n%F\t{}\t{AMOUNT_FIELD}\r\n", LEVEL_FIELDS.join("\t"));
    let mut line = |axis: &str, seq: usize, label: &str, value: u32, amount: Option<&str>| {
        text.push_str(&format!("%R\t{axis}\t{}\t{}\t{value}\t{}\r\n", seq + 1, escape(label), amount.unwrap_or("")));
    };
    for (i, l) in matrix.probability.iter().enumerate() {
        line("probability", i, &l.label, l.value, l.percent.as_deref());
    }
    for (i, l) in matrix.impact.iter().enumerate() {
        line("impact", i, &l.label, l.value, l.cost.as_deref());
    }
    for (i, b) in matrix.bands.iter().enumerate() {
        line("band", i, &b.label, b.min_score, None);
    }
    text
}

/// The legacy SAM risk tables as XER lines (%T, %F, %R), each line ending CR LF: every risk, then the matrix. A project
/// with no risks writes nothing. Still read back by `risks_from_xer`; the export now writes `companion_text`.
pub fn table_text(risks: &[ProjectRisk], matrix: &RiskMatrix) -> Result<String, String> {
    if risks.is_empty() {
        return Ok(String::new());
    }
    Ok(rows_text(risks)? + &levels_text(matrix))
}

/// X6: what the export adds beside PRORISK and RISKTYPE (which the project writer emits): SAMRISK rows only for the
/// risks holding what PRORISK has no column for (cost exposure, activity links), and the scoring matrix. One register
/// is never written twice: the importer takes PRORISK as the register and reads SAMRISK only for those two fields.
pub fn companion_text(risks: &[ProjectRisk], matrix: &RiskMatrix) -> Result<String, String> {
    if risks.is_empty() {
        return Ok(String::new());
    }
    let carrying: Vec<ProjectRisk> = risks.iter().filter(|r| r.cost_exposure.is_some() || !r.activity_ids.is_empty()).cloned().collect();
    Ok(rows_text(&carrying)? + &levels_text(matrix))
}

/// Put `extra` just ahead of the end line. The file must have one.
pub(crate) fn splice(text: &str, extra: &str) -> Result<String, String> {
    let at = text.rfind("%E\r\n").ok_or("The exported XER has no end line to place the risk tables ahead of.")?;
    Ok(format!("{}{extra}{}", &text[..at], &text[at..]))
}

/// The input-only export of `doc` with its risk register written as the SAM risk tables. Refuses what
/// `project_export::export` refuses, and a register whose records cannot be read (nothing is written then).
pub fn export_with_risks(doc: &ProjectDocument, exported_on: &str, currency: &str) -> Result<crate::project_export::Export, String> {
    export_with_risks_and_obs(doc, exported_on, currency, None)
}
/// The same export, writing the OBS table and responsible managers when the enterprise OBS is given (STRUCTURE-004).
pub fn export_with_risks_and_obs(
    doc: &ProjectDocument, exported_on: &str, currency: &str, obs: Option<&sam_domain::obs::Directory>,
) -> Result<crate::project_export::Export, String> {
    let export = match obs {
        Some(obs) => crate::project_export::export_with_obs(doc, exported_on, currency, obs)?,
        None => crate::project_export::export(doc, exported_on, currency)?,
    };
    with_risk_rows(doc, export)
}

fn with_risk_rows(doc: &ProjectDocument, mut export: crate::project_export::Export) -> Result<crate::project_export::Export, String> {
    let extra = companion_text(&risk::risks_of(doc)?, &risk::matrix_of(doc)?)?;
    if extra.is_empty() {
        return Ok(export);
    }
    let (text, _) = crate::TextEncoding::decode_written(&export.bytes);
    let text = splice(&text, &extra)?;
    let (bytes, written_as) = crate::TextEncoding::encode_written(&text);
    if matches!(written_as, crate::TextEncoding::Utf8) {
        export.report.encoding = "utf8";
    }
    export.bytes = bytes;
    export.report.sha256 = sam_domain::sha256(&export.bytes);
    export.report.bytes = export.bytes.len();
    export.report.warnings.push(
        "SAMRISK (cost exposure and activity links only) and SAMRISKLVL (the scoring matrix) are SAM's own tables beside the PRORISK and RISKTYPE rows; other readers may ignore or refuse them. Linked activities are written by SAM ID.".into(),
);
    Ok(export)
}

pub fn export_calculated_with_risks_and_obs(
    doc: &ProjectDocument, exported_on: &str, currency: &str, obs: Option<&sam_domain::obs::Directory>,
    calculation: &sam_domain::workspace::CalculatedSchedule,
) -> Result<crate::project_export::Export, String> {
    let export = crate::project_export::checked_schedule_inputs(doc, exported_on, currency, obs)?;
    let export = with_risk_rows(doc, export)?;
    crate::xer_calculated::native(doc, calculation, export)
}

/// What a file's risk tables hold: the risks, the matrix when the file carries one, and notes in plain words.
#[derive(Debug, PartialEq, Eq)]
pub struct Imported {
    pub risks: Vec<ProjectRisk>,
    pub matrix: Option<RiskMatrix>,
    pub notes: Vec<String>,
}

fn cell(row: &[String], index: usize) -> &str {
    row.get(index).map(String::as_str).unwrap_or("")
}

fn sam_risks(xer: &XerDocument) -> Result<Vec<ProjectRisk>, String> {
    let table = xer.table(RISK).map_err(|_| format!("The XER file holds no {RISK} table; it has no SAM risk register to read."))?;
    // The first 14 columns are required; the response plan and cost exposure columns may be absent (an older file).
    let at = RISK_FIELDS[..14].iter().map(|f| table.field(f)).collect::<Result<Vec<_>, _>>()?;
    let extra: Vec<Option<usize>> = RISK_FIELDS[14..].iter().map(|f| table.field(f).ok()).collect();
    let mut risks = Vec::new();
    for row in &table.rows {
        let get = |i: usize| cell(row, at[i]);
        risks.push(ProjectRisk {
            id: unescape(get(0))?,
            name: unescape(get(1))?,
            description: unescape(get(2))?,
            status: status_of(get(3))?,
            category: some(get(4))?,
            owner_resource_id: some(get(5))?,
            identified_by: some(get(6))?,
            date_identified: some(get(7))?,
            cause: unescape(get(8))?,
            effect: unescape(get(9))?,
            probability: some(get(10))?,
            cost_impact: some(get(11))?,
            schedule_impact: some(get(12))?,
            activity_ids: if get(13).is_empty() {
                vec![]
            } else {
                get(13).split(SEPARATOR).map(unescape).collect::<Result<_, _>>()?
            },
            response_plan: unescape(extra[0].map_or("", |i| cell(row, i)))?,
            cost_exposure: some(extra[1].map_or("", |i| cell(row, i)))?,
            compat: None,
            // gapsF2b's fields travel in PRORISK (risk_compat.rs); SAMRISK keeps its own columns.
            risk_type: None,
            response_type: None,
            post_probability: None,
            post_schedule_impact: None,
            post_cost_impact: None,
            notes: String::new(),
        });
    }
    Ok(risks)
}

fn matrix_from(xer: &XerDocument) -> Result<Option<RiskMatrix>, String> {
    let Ok(levels) = xer.table(LEVELS) else { return Ok(None) };
    let a = LEVEL_FIELDS.iter().map(|f| levels.field(f)).collect::<Result<Vec<_>, _>>()?;
    let amount_at = levels.field(AMOUNT_FIELD).ok();
    let mut axes: [Vec<(i64, String, u32, Option<String>)>; 3] = Default::default();
    for row in &levels.rows {
        let slot = match cell(row, a[0]) {
            "probability" => 0,
            "impact" => 1,
            "band" => 2,
            other => return Err(format!("Unknown scoring matrix axis {other:?} in the file.")),
        };
        let seq = cell(row, a[1]).trim().parse::<i64>().map_err(|_| "A scoring matrix row has no valid sequence number.".to_string())?;
        let value = cell(row, a[3]).trim().parse::<u32>().map_err(|_| "A scoring matrix row has no valid value.".to_string())?;
        let amount = amount_at.map(|i| cell(row, i).trim().to_owned()).filter(|t| !t.is_empty());
        axes[slot].push((seq, unescape(cell(row, a[2]))?, value, amount));
    }
    for axis in &mut axes {
        axis.sort();
    }
    let [probability, impact, bands] = axes;
    let matrix = RiskMatrix {
        probability: probability.into_iter().map(|(_, label, value, percent)| Level { label, value, percent, cost: None }).collect(),
        impact: impact.into_iter().map(|(_, label, value, cost)| Level { label, value, percent: None, cost }).collect(),
        bands: bands.into_iter().map(|(_, label, min_score, _)| Band { label, min_score }).collect(),
    };
    matrix.validate()?;
    Ok(Some(matrix))
}

/// Read the risks of `xer`. The standard PRORISK (with RISKTYPE and RSRC) is the register when the file has it; SAMRISK then
/// supplies only cost exposure and activity links, matched by risk ID, and a SAMRISK row with no PRORISK row is left
/// out and counted (one register, never two). A file with only SAMRISK is read as before (SAM's legacy tables). A file
/// with neither is refused. A missing SAMRISKLVL keeps the project's own matrix (the notes say so). Records and
/// matrix are validated here; links to activities, resources and levels are checked when the reviewed Preview applies
/// them.
pub fn risks_from_xer(xer: &XerDocument) -> Result<Imported, String> {
    let (has_compat, has_sam) = (xer.table(crate::risk_compat::table_of(xer)).is_ok(), xer.table(RISK).is_ok());
    if !has_compat && !has_sam {
        return Err(format!("The XER file holds no PRORISK or {RISK} table; it has no risk register to read."));
    }
    let matrix = matrix_from(xer)?;
    let mut notes = Vec::new();
    if matrix.is_none() {
        notes.push(format!("The file has no {LEVELS} table; SAM keeps the project's own scoring matrix."));
    }
    let risks = if has_compat {
        let default = RiskMatrix::default();
        let read = crate::risk_compat::read(xer, matrix.as_ref().unwrap_or(&default))?;
        let mut risks = read.risks;
        notes.extend(read.notes);
        if matrix.is_none() {
            notes.push("PRORISK probability and impact values were read against SAM's default matrix levels.".into());
        }
        if has_sam {
            let mut left_out = 0;
            for companion in sam_risks(xer)? {
                match risks.iter_mut().find(|r| r.id == companion.id) {
                    Some(r) => {
                        r.cost_exposure = companion.cost_exposure;
                        r.activity_ids = companion.activity_ids;
                    }
                    None => left_out += 1,
                }
            }
            if left_out > 0 {
                notes.push(format!("{left_out} SAMRISK row(s) had no PRORISK row and were left out: the file's register is PRORISK."));
            }
        }
        risks
    } else {
        sam_risks(xer)?
    };
    risk::validate_risks(&risks)?;
    Ok(Imported { risks, matrix, notes })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextEncoding;

    fn xer_of(extra: &str) -> XerDocument {
        let text = format!("ERMHDR\t22.12\t2026-11-19\tProject\tx\tx\tdb\tx\tUSD\r\n{extra}%E\r\n");
        XerDocument::parse(text.into_bytes(), TextEncoding::Utf8).unwrap()
    }

    fn risk(id: &str) -> ProjectRisk {
        ProjectRisk {
            id: id.into(),
            name: "Late permit".into(),
            description: "Line one\nLine two\twith a tab and a \\ slash".into(),
            status: RiskStatus::Open,
            category: Some("Schedule".into()),
            owner_resource_id: None,
            identified_by: Some("Pat".into()),
            date_identified: Some("2026-11-19".into()),
            cause: String::new(),
            effect: "Delay".into(),
            probability: Some("High".into()),
            cost_impact: None,
            schedule_impact: Some("Very High".into()),
            response_plan: "Order early
and confirm".into(),
            cost_exposure: Some("12500.50".into()),
            activity_ids: vec!["A1".into(), "A2".into()],
            compat: None,
            risk_type: None,
            response_type: None,
            post_probability: None,
            post_schedule_impact: None,
            post_cost_impact: None,
            notes: String::new(),
        }
    }

    #[test]
    fn what_the_export_writes_reads_back_as_the_same_risks_and_matrix() {
        let matrix = RiskMatrix::default();
        let risks = vec![risk("R1"), risk("R2")];
        let xer = xer_of(&table_text(&risks, &matrix).unwrap());
        let imported = risks_from_xer(&xer).unwrap();
        assert_eq!(imported.risks, risks);
        assert_eq!(imported.matrix, Some(matrix));
        assert!(imported.notes.is_empty());
    }

    #[test]
    fn no_risks_write_no_tables_and_a_file_without_them_is_refused() {
        assert_eq!(table_text(&[], &RiskMatrix::default()).unwrap(), "");
        assert!(risks_from_xer(&xer_of("%T\tCURRTYPE\r\n%F\tcurr_id\r\n%R\t1\r\n")).is_err());
    }

    #[test]
    fn a_file_without_the_matrix_keeps_the_projects_own_and_says_so() {
        let text = table_text(&[risk("R1")], &RiskMatrix::default()).unwrap();
        let cut = &text[..text.find("%T\tSAMRISKLVL").unwrap()];
        let imported = risks_from_xer(&xer_of(cut)).unwrap();
        assert_eq!(imported.matrix, None);
        assert!(imported.notes.iter().any(|n| n.contains("SAMRISKLVL")));
    }

    #[test]
    fn the_tables_go_ahead_of_the_end_line_and_a_bad_status_or_matrix_is_refused() {
        assert_eq!(splice("ERMHDR\tx\r\n%T\tT\r\n%E\r\n", "%T\tX\r\n").unwrap(), "ERMHDR\tx\r\n%T\tT\r\n%T\tX\r\n%E\r\n");
        assert!(splice("ERMHDR\tx\r\n", "x").is_err());
        let text = table_text(&[risk("R1")], &RiskMatrix::default()).unwrap();
        assert!(risks_from_xer(&xer_of(&text.replace("\topen\t", "\tvague\t"))).is_err());
        assert!(risks_from_xer(&xer_of(&text.replace("%R\tband\t1\tLow\t0", "%R\tband\t1\tLow\t3"))).is_err());
    }

    #[test]
    fn an_activity_id_with_the_separator_is_refused_on_export() {
        let mut r = risk("R1");
        r.activity_ids = vec!["A|1".into()];
        assert!(table_text(&[r], &RiskMatrix::default()).is_err());
    }
}
