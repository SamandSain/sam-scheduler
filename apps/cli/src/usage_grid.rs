//! `usage-grid` option parsing shared by the document, workspace and shared (lan) commands.
use sam_domain::usage_grid::{Request, Timescale};
pub const HELP: &str = "  sam-scheduler usage-grid DOCUMENT TIMESCALE [--cumulative] [--from YYYY-MM-DD] [--to YYYY-MM-DD] NEW_JSON\n  workspace usage-grid DB ID TIMESCALE [--cumulative] [--from D] [--to D] [NEW_JSON]\n  lan usage-grid ORIGIN ID TIMESCALE [--cumulative] [--from D] [--to D] [NEW_JSON]\nRead-only exact planned/remaining hours per resource and activity in day, week (Monday start), month, quarter or year buckets. TIMESCALE is day, week, month, quarter or year; an output file is optional only for workspace and lan.";
/// Parses `TIMESCALE [flags] [OUTPUT]`; returns the request and the optional output path.
pub fn parse<'a>(args: &[&'a str]) -> Result<(Request, Option<&'a str>), String> {
    let (scale, rest) = args.split_first().ok_or("Use usage-grid ... TIMESCALE [--cumulative] [--from D] [--to D] [OUTPUT]")?;
    let mut request = Request::new(Timescale::parse(scale)?);
    let (mut output, mut i) = (None, 0);
    while i < rest.len() {
        match rest[i] {
            "--cumulative" => request.cumulative = true,
            "--from" | "--to" => {
                let value = rest.get(i + 1).ok_or("--from and --to need a YYYY-MM-DD date")?;
                if rest[i] == "--from" { request.from = Some((*value).into()); } else { request.to = Some((*value).into()); }
                i += 1;
            }
            other if other.starts_with("--") => return Err(format!("Unknown usage-grid option {other}")),
            other if output.is_none() => output = Some(other),
            _ => return Err("Use usage-grid with at most one output file".into()),
        }
        i += 1;
    }
    Ok((request, output))
}
