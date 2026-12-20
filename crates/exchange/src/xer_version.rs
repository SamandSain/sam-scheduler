//! XER export in the standard older file versions.
//!
//! The standard Export wizard offers, beside the standard PM (XER) type, a version list: "25.12 or later" (the default; SAM names it "22.12 and later", see `DEFAULT`),
//! 15.2, 15.1, 8.2, 8.1, 8.0, 7.0, 6.2, 6.1, 6.0 and 5.0. This module turns the XER SAM writes for the current layout
//! into the file the standard behaviour writes for the version chosen.
//!
//! cost accounts and expenses, user fields, activity codes, a baseline,...). Result, in every captured case:
//! - the ERMHDR line differs from the 25.12 export only in its version field (the version chosen, "15.2", "8.1",...);
//! - every table and column is exactly the 25.12 one, except the role rates: from 15.2 down the standard behaviour writes one ROLERATE row
//!   per role, the rate in effect on the export date (the standard box: "Selection of this option will lead to current date Role
//!   rate being set for all effective dates"), and carries the rates' effective dates and maximum units per hour in a
//!   ROLELIMIT table (rolelimit_id, role_id, start_date, max_qty_per_hr) written just before ROLERATE, one row per rate
//!   the role had. The standard behaviour takes the rolelimit_id values from a database sequence that starts at 100 in a fresh database and
//!   goes on counting across exports; SAM writes the fresh-database numbers (100, 101,...).
//! Not captured (so not implemented, recorded in VERSIONS.md): an older-version export of a role whose rates are all in
//! the future of the export date (the first rate is kept), and of a project with no role rates at all (no ROLELIMIT).

use crate::Table;

/// The standard version list, in its order; the first entry is the standard default.
pub const VERSIONS: [&str; 11] = [
    "22.12 and later", "15.2", "15.1", "8.2", "8.1", "8.0", "7.0", "6.2", "6.1", "6.0", "5.0",
];

/// The default entry: the layout SAM writes, unchanged. The header it carries is 22.12 (a file SAM made) or the
/// project's own newer stamp (a file read from a newer release), so the entry is named "22.12 and later": the name says
/// what the file is, and every release from 22.12 on opens it. The audit of 0.4.1 found the old name "25.12 or later"
/// on a file that carried a 22.12 header.
pub const DEFAULT: &str = "22.12 and later";

/// The name this entry had before 0.4.2. Settings saved by older builds and command lines written for them still use
/// it; it means the same entry as `DEFAULT`.
pub const LEGACY_DEFAULT: &str = "25.12 or later";

/// The list entry `version` names: the old name of the default entry becomes `DEFAULT`, any other text is unchanged.
pub fn canonical(version: &str) -> &str {
    // "22.12" alone is the number in the entry's name ("22.12 and later"), and the way a command line writes it without
    // quotes (`version=22.12`): the same entry. So is each later release the entry stands for.
    if version == LEGACY_DEFAULT || LATER_RELEASES.contains(&version) { DEFAULT } else { version }
}

/// The number in the default entry's name, accepted for the entry on its own (`version=22.12`).
pub const DEFAULT_NUMBER: &str = "22.12";

/// The releases from 22.12 on that SAM knows by name; each is another way to write the default entry (the file SAM writes
/// opens in every one of them).
pub const LATER_RELEASES: [&str; 4] = [DEFAULT_NUMBER, "23.12", "24.12", "25.12"];

/// What the refusal of an unknown version prints: exactly the words `canonical` and `is_known` accept.
pub fn accepted_words() -> String {
    format!("{DEFAULT} (or just {}), {}", LATER_RELEASES.join(", "), VERSIONS[1..].join(", "))
}

/// The releases an XER may come from before the month-named ones: 5.0 through 23.12, with a release number of 0 to 12
/// (impossible numbers such as 22.13 are refused). A list of only the yearly releases would refuse real files from the
/// monthly releases between them.
pub const FIRST_RELEASE: (u32, u32) = (5, 0);
pub const LAST_NUMBERED_RELEASE: (u32, u32) = (23, 12);

/// Whether `major.minor` is a release SAM recognises before 24.1.
pub fn is_import_release(major: u32, minor: u32) -> bool {
    FIRST_RELEASE <= (major, minor) && (major, minor) <= LAST_NUMBERED_RELEASE && minor <= 12
}

/// The releases `is_import_release` admits, as the import refusal prints them.
pub fn import_releases_text() -> String {
    format!("{}.{} through {}.{}", FIRST_RELEASE.0, FIRST_RELEASE.1, LAST_NUMBERED_RELEASE.0, LAST_NUMBERED_RELEASE.1)
}

/// The standard message box when an entry below "25.12 or later" is chosen (OK only), in the standard wording.
pub const ROLE_RATE_NOTICE: &str = "Selection of this option will lead to current date Role rate being set for all effective dates";

/// Whether `version` is one of the standard list entries.
pub fn is_known(version: &str) -> bool {
    VERSIONS.contains(&canonical(version))
}

fn split_lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

fn ending(line: &str) -> &str {
    if line.ends_with("\r\n") {
        "\r\n"
    } else if line.ends_with('\n') {
        "\n"
    } else {
        ""
    }
}

fn body(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

/// Converts XER text written for the current layout into the file the standard behaviour writes for `version`.
/// `export_date` is the export's date (YYYY-MM-DD): the role rate in effect on it is the one kept.
pub fn convert(text: &str, version: &str, export_date: &str) -> Result<String, String> {
    let version = canonical(version);
    if !is_known(version) {
        return Err(format!(
            "XER version {version} is not one of the supported export versions ({}).",
            accepted_words()
));
    }
    // A file that is already in the older layout (an imported 15.2 project's retained source) is first put back in the
    // current layout, so every conversion starts from the same form.
    let restored = to_current(text)?;
    let text = restored.as_str();
    if version == DEFAULT {
        return Ok(text.to_owned());
    }
    let lines = split_lines(text);
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + 8);
    let mut seen_header = false;
    let mut i = 0;
    let mut next_limit_id = 100u64;
    while i < lines.len() {
        let line = lines[i];
        if !seen_header && body(line).starts_with("ERMHDR") {
            seen_header = true;
            let mut fields: Vec<&str> = body(line).split('\t').collect();
            if fields.len() < 2 {
                return Err("The XER has no version field in its ERMHDR line.".into());
            }
            fields[1] = version;
            out.push(format!("{}{}", fields.join("\t"), ending(line)));
            i += 1;
            continue;
        }
        if body(line) == "%T\tROLERATE" {
            let nl = if ending(line).is_empty() { "\r\n" } else { ending(line) };
            let mut j = i + 1;
            while j < lines.len() && !body(lines[j]).starts_with("%T\t") && body(lines[j]) != "%E" {
                j += 1;
            }
            let block = &lines[i + 1..j];
            let (limit, rate) = split_rates(block, export_date, &mut next_limit_id, nl)?;
            out.extend(limit);
            out.push(line.to_owned());
            out.extend(rate);
            i = j;
            continue;
        }
        out.push(line.to_owned());
        i += 1;
    }
    if !seen_header {
        return Err("The XER has no ERMHDR line.".into());
    }
    Ok(out.concat())
}

/// The list entry the standard behaviour would offer by default for a project that came from `release`: its own entry when the list has
/// one (15.2 and older), else the largest entry below it, else "22.12 and later" (every release from 22.1 on, and no
/// release: SAM standing alone). The export's other side can always choose another entry.
pub fn default_for(release: Option<sam_domain::compat_version::Release>) -> &'static str {
    let Some(release) = release else { return DEFAULT };
    if release > sam_domain::compat_version::LAST_ROLE_LIMIT_RELEASE {
        return DEFAULT;
    }
    VERSIONS[1..]
.iter()
.copied()
.filter(|entry| sam_domain::compat_version::Release::parse(entry).is_some_and(|r| r <= release))
.max_by_key(|entry| sam_domain::compat_version::Release::parse(entry))
.unwrap_or("5.0")
}

/// Puts a file written in the older layout (15.2 and older: ROLELIMIT beside one ROLERATE row per role) back in the
/// current layout: the ROLELIMIT table goes, ROLERATE holds the dated rates again (`fold_role_limits`), and the ERMHDR
/// version becomes "25.12". A file already in the current layout is returned as it is.
pub fn to_current(text: &str) -> Result<String, String> {
    let lines = split_lines(text);
    let stamp = lines.iter().find(|l| body(l).starts_with("ERMHDR")).and_then(|l| body(l).split('\t').nth(1));
    if !stamp.is_some_and(writes_role_limits) {
        return Ok(text.to_owned());
    }
    let block_of = |name: &str| -> Option<(usize, usize)> {
        let start = lines.iter().position(|l| body(l) == format!("%T\t{name}"))?;
        let mut end = start + 1;
        while end < lines.len() && !body(lines[end]).starts_with("%T\t") && body(lines[end]) != "%E" {
            end += 1;
        }
        Some((start, end))
    };
    let table = |name: &str, (a, b): (usize, usize)| -> Table {
        let mut t = Table { name: name.into(), fields: vec![], rows: vec![] };
        for l in &lines[a + 1..b] {
            if let Some(rest) = body(l).strip_prefix("%F\t") {
                t.fields = rest.split('\t').map(str::to_owned).collect();
            } else if let Some(rest) = body(l).strip_prefix("%R\t") {
                t.rows.push(rest.split('\t').map(str::to_owned).collect());
            }
        }
        t
    };
    let (Some(limit_at), Some(rate_at)) = (block_of("ROLELIMIT"), block_of("ROLERATE")) else {
        return Ok(restamp(text));
    };
    let mut tables = vec![table("ROLERATE", rate_at), table("ROLELIMIT", limit_at)];
    fold_role_limits(&mut tables);
    let nl = {
        let e = ending(lines[rate_at.0]);
        if e.is_empty() { "
" } else { e }
    };
    let rate = &tables[0];
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if (limit_at.0..limit_at.1).contains(&i) {
            continue;
        }
        if i == rate_at.0 {
            out.push_str(&format!("%T\tROLERATE{nl}%F\t{}{nl}", rate.fields.join("\t")));
            for r in &rate.rows {
                out.push_str(&format!("%R\t{}{nl}", r.join("\t")));
            }
        }
        if (rate_at.0..rate_at.1).contains(&i) {
            continue;
        }
        out.push_str(line);
    }
    Ok(restamp(&out))
}

/// The ERMHDR line with version "25.12" (the layout `to_current` returns).
fn restamp(text: &str) -> String {
    let lines = split_lines(text);
    let mut out = String::with_capacity(text.len());
    let mut done = false;
    for line in lines {
        if !done && body(line).starts_with("ERMHDR") {
            done = true;
            let mut fields: Vec<&str> = body(line).split('\t').collect();
            if fields.len() > 1 {
                fields[1] = "25.12";
            }
            out.push_str(&format!("{}{}", fields.join("\t"), ending(line)));
        } else {
            out.push_str(line);
        }
    }
    out
}

/// The standard behaviour refuses an XER whose header version is newer than itself ("A version 25.12 XER file cannot be imported." by the 22.12 release).
/// When the file's header names a release newer than `release`, returns the bytes with the header version set to `release`
/// ("22.12"); `None` when the header is not newer (or not a version). Only the version field of the first line changes.
pub fn limit_header(bytes: &[u8], release: sam_domain::compat_version::Release) -> Option<Vec<u8>> {
    let end = bytes.iter().position(|b| *b == b'\n').unwrap_or(bytes.len());
    let line = std::str::from_utf8(&bytes[..end]).ok()?;
    let mut fields: Vec<&str> = line.trim_end_matches('\r').split('\t').collect();
    if fields.first() != Some(&"ERMHDR") || fields.len() < 2 {
        return None;
    }
    let newer = sam_domain::compat_version::Release::parse(fields[1]).is_some_and(|r| r > release);
    if !newer {
        return None;
    }
    let label = release.label();
    fields[1] = &label;
    let mut out = fields.join("\t").into_bytes();
    if line.ends_with('\r') {
        out.push(b'\r');
    }
    out.extend_from_slice(&bytes[end..]);
    Some(out)
}

/// `convert` on Windows-1252 bytes, the encoding of every XER SAM writes.
pub fn convert_bytes(bytes: &[u8], version: &str, export_date: &str) -> Result<Vec<u8>, String> {
    // A file written as UTF-8 (it holds letters Windows-1252 cannot write) stays UTF-8.
    let (text, encoding) = crate::TextEncoding::decode_written(bytes);
    let converted = convert(&text, version, export_date)?;
    Ok(match encoding {
        crate::TextEncoding::Utf8 => converted.into_bytes(),
        crate::TextEncoding::Windows1252 => crate::TextEncoding::windows_1252_as_compat(&converted).0,
    })
}

fn cell<'a>(row: &[&'a str], at: usize) -> &'a str {
    row.get(at).copied().unwrap_or("")
}

fn column(fields: &[&str], name: &str) -> Result<usize, String> {
    fields
.iter()
.position(|f| *f == name)
.ok_or_else(|| format!("The ROLERATE table has no {name} column."))
}

/// ROLELIMIT lines (table, fields, one row per rate) and the ROLERATE lines (fields, the rate in effect per role).
fn split_rates(
    block: &[&str],
    export_date: &str,
    next_id: &mut u64,
    nl: &str,
) -> Result<(Vec<String>, Vec<String>), String> {
    let mut header: Option<Vec<&str>> = None;
    let mut rows: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in block {
        let text = body(line);
        if let Some(rest) = text.strip_prefix("%F\t") {
            header = Some(rest.split('\t').collect());
        } else if let Some(rest) = text.strip_prefix("%R\t") {
            rows.push((line, rest.split('\t').collect()));
        }
    }
    let header = header.ok_or("The ROLERATE table has no %F line.")?;
    // A file from the 6.0 release and older (real-hotel, ERMHDR 6.0) holds one undated rate per role: ROLERATE has no
    // start_date or max_qty_per_hr column and there are no dated limits to move. Such a table is already in the older
    // layout, so it is written back with the columns and rows it has.
    if !header.contains(&"start_date") {
        return Ok((Vec::new(), block.iter().map(|l| (*l).to_owned()).collect()));
    }
    let role = column(&header, "role_id")?;
    let start = column(&header, "start_date")?;
    let max = column(&header, "max_qty_per_hr")?;
    let mut limit = Vec::new();
    let mut rate = Vec::new();
    if rows.is_empty() {
        let mut keep = vec![format!("%F\t{}{nl}", header.join("\t"))];
        keep.extend(block.iter().filter(|l| body(l).starts_with("%R\t")).map(|l| (*l).to_owned()));
        return Ok((limit, keep));
    }
    limit.push(format!("%T\tROLELIMIT{nl}"));
    limit.push(format!("%F\trolelimit_id\trole_id\tstart_date\tmax_qty_per_hr{nl}"));
    for (_, row) in &rows {
        limit.push(format!(
            "%R\t{}\t{}\t{}\t{}{nl}",
            *next_id,
            cell(row, role),
            cell(row, start),
            cell(row, max)
));
        *next_id += 1;
    }
    rate.push(format!("%F\t{}{nl}", header.join("\t")));
    // The rate in effect on the export date, per role: the latest start date on or before it, else the earliest.
    let mut roles: Vec<&str> = Vec::new();
    for (_, row) in &rows {
        let id = cell(row, role);
        if !roles.contains(&id) {
            roles.push(id);
        }
    }
    let date_of = |value: &str| value.chars().take(10).collect::<String>();
    let today = date_of(export_date);
    for id in roles {
        let mine: Vec<&(&str, Vec<&str>)> = rows.iter().filter(|(_, r)| cell(r, role) == id).collect();
        let pick = mine
.iter()
.filter(|(_, r)| date_of(cell(r, start)) <= today)
.max_by(|a, b| cell(&a.1, start).cmp(cell(&b.1, start)))
.or_else(|| mine.iter().min_by(|a, b| cell(&a.1, start).cmp(cell(&b.1, start))))
.ok_or("A role has no rate row.")?;
        let row_line = pick.0;
        rate.push(format!("{}{}", body(row_line), if ending(row_line).is_empty() { nl } else { ending(row_line) }));
    }
    Ok((limit, rate))
}

/// Whether an ERMHDR version stamp is one release writes in its role-limit layout (15.2 and older: dated role limits in
/// ROLELIMIT, one ROLERATE row per role). Stamps are read as the standard behaviour writes them ("15.2", "8.1", "22.12.0").
pub fn writes_role_limits(stamp: &str) -> bool {
    let mut parts = stamp.split('.');
    let (Some(major), Some(minor)) = (
        parts.next().and_then(|p| p.parse::<u32>().ok()),
        parts.next().and_then(|p| p.parse::<u32>().ok()),
) else {
        return false;
    };
    (major, minor) <= (15, 2)
}

/// Reads a file written in the standard older layout the way the 25.12 release reads it: the dated role limits of ROLELIMIT are put back
/// as dated role rates. The 25.12 release writes for 15.2 and older one
/// ROLERATE row per role, the rate in effect on the export date, and the dated limits in ROLELIMIT. The older file does
/// not carry the other dates' prices, so each date gets the price the file carries, which is the standard wording of what
/// the export does ("the current date Role rate being set for all effective dates"). A date that is also the kept
/// rate's date keeps that row (and its id); the other dates get new role_rate_ids after the largest in the table.
/// Returns the note to show, or `None` when the file has nothing to fold. ROLELIMIT is dropped from the reading
/// (the original bytes keep it).
pub fn fold_role_limits(tables: &mut Vec<Table>) -> Option<String> {
    let at = tables.iter().position(|t| t.name == "ROLELIMIT")?;
    let limit = tables.remove(at);
    let (Ok(l_role), Ok(l_start), Ok(l_max)) = (limit.field("role_id"), limit.field("start_date"), limit.field("max_qty_per_hr")) else {
        return None;
    };
    let rate = tables.iter_mut().find(|t| t.name == "ROLERATE")?;
    let (Ok(r_id), Ok(r_role), Ok(r_start), Ok(r_max)) = (
        rate.field("role_rate_id"),
        rate.field("role_id"),
        rate.field("start_date"),
        rate.field("max_qty_per_hr"),
) else {
        return None;
    };
    let mut next_id = rate.rows.iter().filter_map(|r| r[r_id].parse::<u64>().ok()).max().unwrap_or(0) + 1;
    let mut folded = 0usize;
    let mut added: Vec<Vec<String>> = Vec::new();
    for row in &limit.rows {
        let role = &row[l_role];
        let start = &row[l_start];
        let existing = rate.rows.iter_mut().find(|r| &r[r_role] == role && &r[r_start] == start);
        if let Some(existing) = existing {
            existing[r_max] = row[l_max].clone();
            continue;
        }
        // The price the file carries for the role: its row with the latest start date.
        let Some(template) = rate.rows.iter().filter(|r| &r[r_role] == role).max_by(|a, b| a[r_start].cmp(&b[r_start])) else {
            continue;
        };
        let mut new = template.clone();
        new[r_id] = next_id.to_string();
        new[r_start] = start.clone();
        new[r_max] = row[l_max].clone();
        next_id += 1;
        folded += 1;
        added.push(new);
    }
    rate.rows.extend(added);
    // The standard order: per role, earliest effective date first (the file's own order is kept for the roles).
    let (role_at, start_at) = (r_role, r_start);
    let mut order: Vec<String> = Vec::new();
    for r in &rate.rows {
        if !order.contains(&r[role_at]) {
            order.push(r[role_at].clone());
        }
    }
    rate.rows.sort_by(|a, b| {
        let ra = order.iter().position(|x| x == &a[role_at]);
        let rb = order.iter().position(|x| x == &b[role_at]);
        ra.cmp(&rb).then_with(|| a[start_at].cmp(&b[start_at]))
    });
    Some(format!(
        "ROLELIMIT: {} dated role limit rows read as dated role rates ({folded} added; the file carries one price per role, which applies to every effective date).",
        limit.rows.len()
))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "ERMHDR\t25.12\t2026-11-22\tProject\tSAMREF\tsamref\tdb\tProject Management\tUSD\r\n%T\tROLES\r\n%F\trole_id\trole_name\r\n%R\t332\tEngineer\r\n%T\tROLERATE\r\n%F\trole_rate_id\trole_id\tcost_per_qty\tstart_date\tmax_qty_per_hr\r\n%R\t103\t332\t6.0000\t2022-01-01 00:00\t1\r\n%R\t104\t332\t31.0000\t2023-01-01 00:00\t0.5\r\n%R\t105\t332\t41.0000\t2024-01-01 00:00\t2\r\n%T\tCALENDAR\r\n%F\tclndr_id\r\n%R\t1\r\n%E\r\n";

    #[test]
    fn default_version_is_unchanged() {
        assert_eq!(convert(SAMPLE, DEFAULT, "2026-11-22").unwrap(), SAMPLE);
    }

    #[test]
    fn the_bare_number_of_the_default_entry_is_the_default_entry() {
        assert!(is_known("22.12") && is_known("22.12 and later"));
        assert_eq!(canonical("22.12"), DEFAULT);
        assert_eq!(convert(SAMPLE, "22.12", "2026-11-22").unwrap(), SAMPLE);
        // The refusal lists exactly the words that are accepted.
        let refused = convert(SAMPLE, "9.0", "2026-11-22").unwrap_err();
        assert!(refused.contains("22.12 and later (or just 22.12, 23.12, 24.12, 25.12), 15.2,"), "{refused}");
        let words = accepted_words();
        let (entry, rest) = words.split_once(" (or just ").unwrap();
        let (later, older) = rest.split_once("), ").unwrap();
        for word in std::iter::once(entry).chain(later.split(", ")).chain(older.split(", ")) {
            assert!(is_known(word), "{word}");
        }
        // Each later release the entry stands for is another way to write it; a release that does not exist is not.
        assert!(is_known("22.12") && is_known("23.12") && is_known("24.12") && is_known("25.12"));
        assert!(!is_known("22.13") && !is_known("26.12"));
        assert!(is_import_release(22, 12) && is_import_release(8, 4) && is_import_release(20, 6) && !is_import_release(22, 13) && !is_import_release(4, 9) && !is_import_release(24, 1));
        assert_eq!(import_releases_text(), "5.0 through 23.12");
        for version in &VERSIONS[1..] {
            let (major, minor) = version.split_once('.').unwrap();
            assert!(is_import_release(major.parse().unwrap(), minor.parse().unwrap()), "{version}");
        }
    }

    #[test]
    fn unknown_version_is_refused() {
        assert!(convert(SAMPLE, "9.0", "2026-11-22").is_err());
    }

    #[test]
    fn older_version_stamps_the_header_and_moves_the_dated_rates_to_rolelimit() {
        let out = convert(SAMPLE, "8.2", "2026-11-22").unwrap();
        assert!(out.starts_with("ERMHDR\t8.2\t2026-11-22\tProject\t"));
        assert!(out.contains(
            "%T\tROLELIMIT\r\n%F\trolelimit_id\trole_id\tstart_date\tmax_qty_per_hr\r\n%R\t100\t332\t2022-01-01 00:00\t1\r\n%R\t101\t332\t2023-01-01 00:00\t0.5\r\n%R\t102\t332\t2024-01-01 00:00\t2\r\n%T\tROLERATE\r\n"
));
        assert!(out.contains("%R\t105\t332\t41.0000\t2024-01-01 00:00\t2\r\n%T\tCALENDAR"));
        assert!(!out.contains("%R\t103\t332"));
    }

    #[test]
    fn a_rate_after_the_export_date_is_not_the_one_in_effect() {
        let out = convert(SAMPLE, "15.2", "2023-06-01").unwrap();
        assert!(out.contains("%R\t104\t332\t31.0000\t2023-01-01 00:00\t0.5\r\n%T\tCALENDAR"));
        assert!(!out.contains("%R\t105\t332"));
    }

    #[test]
    fn role_limits_are_folded_back_into_dated_rates() {
        let older = convert(SAMPLE, "15.2", "2026-11-22").unwrap();
        let (doc, notes) = crate::XerDocument::parse_as_compat_loads(older.into_bytes(), crate::TextEncoding::Windows1252).unwrap();
        assert!(doc.table("ROLELIMIT").is_err());
        assert!(notes.iter().any(|n| n.contains("ROLELIMIT: 3 dated role limit rows")), "{notes:?}");
        let t = doc.table("ROLERATE").unwrap();
        let rows: Vec<(&str, &str, &str, &str)> = t.rows.iter().map(|r| (r[0].as_str(), r[2].as_str(), r[3].as_str(), r[4].as_str())).collect();
        // The kept row (id 105, 2024) is first by id only in the file; the reading is earliest date first per role.
        assert_eq!(
            rows,
            vec![
                ("106", "41.0000", "2022-01-01 00:00", "1"),
                ("107", "41.0000", "2023-01-01 00:00", "0.5"),
                ("105", "41.0000", "2024-01-01 00:00", "2"),
            ]
);
    }

    #[test]
    fn a_rolerate_table_without_start_date_is_written_back_as_the_file_has_it() {
        // The ROLERATE of the real-hotel input (the 6.0 release, ERMHDR 6.0): one undated rate per role, no start_date column.
        let file = "ERMHDR	6.0	2013-01-22	Project	admin	Adminstrator	dbxDatabaseNoName	Project Management	USD
%T	ROLERATE
%F	role_rate_id	role_id	cost_per_qty	cost_per_qty2	cost_per_qty3	cost_per_qty4	cost_per_qty5
%R	216	515	125.00				
%T	CALENDAR
%F	clndr_id
%R	1
%E
";
        for version in ["6.0", "8.2", "15.2"] {
            let out = convert(file, version, "2026-11-23").unwrap();
            assert!(out.starts_with(&format!("ERMHDR	{version}	")), "{version}");
            assert!(out.contains("%T	ROLERATE
%F	role_rate_id	role_id	cost_per_qty	cost_per_qty2	cost_per_qty3	cost_per_qty4	cost_per_qty5
%R	216	515	125.00				
%T	CALENDAR"), "{version}: {out}");
            assert!(!out.contains("ROLELIMIT"), "{version}: no dated limits to write");
        }
        assert!(convert(file, DEFAULT, "2026-11-23").unwrap().contains("%R	216	515	125.00"));
    }

    #[test]
    fn only_15_2_and_older_stamps_write_role_limits() {
        for stamp in ["15.2", "15.1", "8.2", "5.0", "6.0"] {
            assert!(writes_role_limits(stamp), "{stamp}");
        }
        for stamp in ["25.12", "22.12.0", "23.4", "x", ""] {
            assert!(!writes_role_limits(stamp), "{stamp}");
        }
    }

    #[test]
    fn an_older_file_goes_back_to_the_current_layout_and_on_to_any_version() {
        let older = convert(SAMPLE, "15.2", "2026-11-22").unwrap();
        let current = convert(&older, DEFAULT, "2026-11-22").unwrap();
        assert!(current.starts_with("ERMHDR\t25.12\t"));
        assert!(!current.contains("ROLELIMIT"));
        assert_eq!(current.matches("%R\t10").count(), 3, "{current}");
        // Older to older is the same file as current to older.
        assert_eq!(convert(&older, "8.1", "2026-11-22").unwrap(), convert(SAMPLE, "8.1", "2026-11-22").unwrap());
    }

    #[test]
    fn the_default_entry_follows_the_release_the_project_came_from() {
        use sam_domain::compat_version::Release;
        let r = |a, b| Some(Release::new(a, b));
        assert_eq!(default_for(None), DEFAULT);
        assert_eq!(default_for(r(25, 12)), DEFAULT);
        assert_eq!(default_for(r(22, 12)), DEFAULT);
        assert_eq!(default_for(r(15, 2)), "15.2");
        assert_eq!(default_for(r(8, 1)), "8.1");
        assert_eq!(default_for(r(7, 5)), "7.0");
        assert_eq!(default_for(r(4, 0)), "5.0");
    }

    #[test]
    fn a_header_newer_than_the_release_is_limited_to_it() {
        use sam_domain::compat_version::{P22_12, P25_12};
        let text = b"ERMHDR\t25.12\t2026-11-22\n%T\tX\n";
        let out = limit_header(text, P22_12).unwrap();
        assert!(out.starts_with(b"ERMHDR\t22.12\t2026-11-22\n"));
        assert!(out.ends_with(b"%T\tX\n"));
        assert!(limit_header(text, P25_12).is_none());
        assert!(limit_header(b"ERMHDR\t15.2\t", P22_12).is_none());
        assert!(limit_header(b"junk", P22_12).is_none());
    }
}
