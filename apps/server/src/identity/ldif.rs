//! A small LDIF reader (RFC 2849, content records only): version line, comments, folded lines, base64 values
//! (`name:: value`) and one record per blank-line group. Change records (`changetype:`) and URL values (`name:<`)
//! are refused with the line they came from. Pure text in, entries out: no directory is contacted.
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) dn: String,
    /// Attribute names in lower case; values in file order.
    pub(crate) attrs: BTreeMap<String, Vec<String>>,
    /// The 1-based line the record starts on.
    pub(crate) line: usize,
}

impl Entry {
    pub(crate) fn first(&self, attr: &str) -> Option<&str> {
        self.attrs.get(&attr.to_ascii_lowercase()).and_then(|v| v.first()).map(String::as_str)
    }
}

/// An unreadable record: the reason, and the line it starts on. The rest of the file is still read.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub(crate) struct Unreadable {
    pub(crate) line: usize,
    pub(crate) reason: String,
}

pub(crate) const MAX_ENTRIES: usize = 5000;
pub(crate) const MAX_BYTES: usize = 4 << 20;

fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut buffer, mut bits, mut padding) = (0u32, 0u32, 0usize);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => { padding += 1; continue; }
            _ => return Err("a base64 value holds a character that is not base64".into()),
        };
        if padding > 0 { return Err("a base64 value has data after its padding".into()); }
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if padding > 2 { return Err("a base64 value has too much padding".into()); }
    Ok(out)
}

fn clip(text: &str) -> String {
    text.chars().take(40).collect()
}

/// Splits one logical line into name and value. `name: value`, `name:: base64`.
fn split(line: &str) -> Result<(String, String), String> {
    let Some(colon) = line.find(':') else { return Err(format!("the line \"{}\" has no colon", clip(line))) };
    let name = line[..colon].trim().to_ascii_lowercase();
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b';')) {
        return Err(format!("\"{}\" is not an attribute name", clip(&line[..colon])));
    }
    let rest = &line[colon + 1..];
    if let Some(encoded) = rest.strip_prefix(':') {
        let bytes = decode_base64(encoded.trim())?;
        let value = String::from_utf8(bytes).map_err(|_| format!("the value of {name} is not UTF-8 text"))?;
        Ok((name, value))
    } else if rest.starts_with('<') {
        Err(format!("the value of {name} is a URL; only inline values are read"))
    } else {
        Ok((name, rest.strip_prefix(' ').unwrap_or(rest).trim_end().to_string()))
    }
}

type Lines = Vec<(usize, String)>;

fn flush(record: &mut Lines, entries: &mut Vec<Entry>, unreadable: &mut Vec<Unreadable>) {
    if record.is_empty() { return; }
    let lines = std::mem::take(record);
    match entry_of(&lines) {
        Ok(Some(entry)) => entries.push(entry),
        Ok(None) => {}
        Err((line, reason)) => unreadable.push(Unreadable { line, reason }),
    }
}

/// Reads the whole text. Returns the readable entries and the records that could not be read. A text over the
/// size limits is refused whole.
pub(crate) fn parse(text: &str) -> Result<(Vec<Entry>, Vec<Unreadable>), String> {
    if text.len() > MAX_BYTES { return Err(format!("The LDIF text is over {} MiB.", MAX_BYTES >> 20)); }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Unfold: a line that starts with one space continues the line before it. A comment's continuation stays a comment.
    let mut logical: Lines = Vec::new();
    let mut in_comment = false;
    for (index, raw) in text.lines().enumerate() {
        let raw = raw.trim_end_matches('\r');
        if let Some(rest) = raw.strip_prefix(' ') {
            if in_comment { continue; }
            if let Some((_, last)) = logical.last_mut() {
                if !last.is_empty() {
                    last.push_str(rest);
                    continue;
                }
            }
        }
        in_comment = raw.starts_with('#');
        if in_comment { continue; }
        logical.push((index + 1, raw.to_string()));
    }
    let too_many = || format!("The LDIF text holds more than {MAX_ENTRIES} records.");
    let mut entries = Vec::new();
    let mut unreadable = Vec::new();
    let mut record: Lines = Vec::new();
    for (number, line) in logical {
        if line.is_empty() { flush(&mut record, &mut entries, &mut unreadable); } else { record.push((number, line)); }
        if entries.len() + unreadable.len() > MAX_ENTRIES { return Err(too_many()); }
    }
    flush(&mut record, &mut entries, &mut unreadable);
    if entries.len() + unreadable.len() > MAX_ENTRIES { return Err(too_many()); }
    Ok((entries, unreadable))
}

fn entry_of(lines: &[(usize, String)]) -> Result<Option<Entry>, (usize, String)> {
    let start = lines[0].0;
    let mut dn: Option<String> = None;
    let mut attrs: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (position, (number, line)) in lines.iter().enumerate() {
        let (name, value) = split(line).map_err(|reason| (*number, reason))?;
        // RFC 2849 lets the first record follow "version: 1" with no blank line between; only the version line is skipped
        //.
        if position == 0 && name == "version" { return if lines.len() == 1 { Ok(None) } else { entry_of(&lines[1..]) }; }
        if name == "changetype" {
            return Err((*number, "change records (changetype) are not supported; use a content LDIF".into()));
        }
        if name == "dn" {
            if dn.is_some() { return Err((*number, "the record has two dn lines".into())); }
            dn = Some(value);
            continue;
        }
        if dn.is_none() { return Err((*number, "the record does not start with a dn line".into())); }
        // Attribute options (`cn;lang-fr`) are dropped: the base name carries the value.
        let base = name.split(';').next().unwrap_or(&name).to_string();
        attrs.entry(base).or_default().push(value);
    }
    let Some(dn) = dn else { return Err((start, "the record has no dn line".into())) };
    if dn.is_empty() { return Err((start, "the dn is empty".into())); }
    Ok(Some(Entry { dn, attrs, line: start }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "version: 1\n# a comment\n#  folded comment\n  continued\ndn: uid=ann,ou=people,dc=example,dc=org\nobjectClass: person\nuid: ann\ncn: Ann\n Lee\nmail: ann@example.org\n\ndn: uid=bob,ou=people,dc=example,dc=org\nuid: bob\ncn:: Qm9iIMOpbWls\n";

    #[test]
    fn reads_records_folding_comments_and_base64() {
        let (entries, bad) = parse(SAMPLE).unwrap();
        assert!(bad.is_empty(), "{bad:?}");
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].first("uid"), Some("ann"));
        assert_eq!(entries[0].first("CN"), Some("AnnLee"));
        assert_eq!(entries[1].first("cn"), Some("Bob \u{e9}mil"));
    }

    #[test]
    fn refuses_change_records_urls_and_a_missing_dn_without_losing_the_rest() {
        let text = "dn: uid=a\nchangetype: delete\n\nuid: x\n\ndn: uid=u\ncn:< file:///etc/passwd\n\ndn: uid=ok\nuid: ok\n";
        let (entries, bad) = parse(text).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].dn, "uid=ok");
        assert_eq!(bad.len(), 3);
        assert_eq!(bad[0].line, 2);
        assert!(bad[1].reason.contains("dn"));
        assert!(bad[2].reason.contains("URL"));
    }

    #[test]
    fn bad_base64_and_size_limits_are_refused() {
        let (_, bad) = parse("dn: uid=a\ncn:: !!!\n").unwrap();
        assert_eq!(bad.len(), 1);
        assert!(parse(&"x".repeat(MAX_BYTES + 1)).is_err());
        let many: String = (0..=MAX_ENTRIES).map(|i| format!("dn: uid=u{i}\nuid: u{i}\n\n")).collect();
        assert!(parse(&many).is_err());
    }

    #[test]
    fn attribute_options_fold_into_the_base_name() {
        let (entries, _) = parse("dn: uid=a\ncn;lang-fr: Anne\n").unwrap();
        assert_eq!(entries[0].first("cn"), Some("Anne"));
    }
}
