//! Table edits over an immutable XER. Unchanged tables keep their original bytes.
use crate::cells::{Cells, Columns};
use crate::{
    Table, TextEncoding, XerDocument, project_export::Record,
};
use sam_domain::workspace::{MAX_XER_EXPORT_BYTES, MAX_XER_EXPORT_MIB};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

/// Tables that start with the 22.12 release's own header when the retained packet lacks them (the columns
/// are xer_layout's, from standard-exported files such as crates/commands/tests/fixtures/longest-path/
/// *.xer). A calculated export then conforms every table to the standard layout (`xer_layout::conform`).
const COMPAT_HEADERS: &[&str] = &["TASKPRED"];

pub(crate) fn records(rows: Vec<Record>) -> Vec<Cells> {
    // Rows of a table builder list the same names in the same order: they share one description of the columns
    //.
    let columns = rows.first().and_then(|row| Cells::columns_of_record(row));
    rows.into_iter().map(|row| Cells::from_record(columns.as_ref(), row)).collect()
}

pub(crate) struct Overlay<'a> {
    base: &'a XerDocument,
    changed: BTreeMap<String, Table>,
}

impl<'a> Overlay<'a> {
    pub(crate) fn new(base: &'a XerDocument) -> Self {
        Self {
            base,
            changed: BTreeMap::new(),
        }
    }

    /// The supplied rows are the full table in original row order, including any
    /// opaque rows. Missing original columns in a row are emitted as blanks.
    pub(crate) fn replace(&mut self, name: &str, rows: Vec<Cells>) {
        // A table the packet lacks starts with the standard header where SAM has it from the standard behaviour exports,
        // as the retained writer did before X3; other columns follow.
        let mut fields = self.base.table(name).map(|t| t.fields.clone()).unwrap_or_else(|_| {
            COMPAT_HEADERS
.contains(&name)
.then(|| crate::xer_layout::columns(crate::xer_layout::Release::P2512, name))
.flatten()
.map(|columns| columns.into_iter().map(str::to_owned).collect())
.unwrap_or_default()
        });
        let mut known: BTreeSet<_> = fields.iter().cloned().collect();
        for field in rows.iter().flat_map(|r| r.keys()) {
            // A key already known is only looked up.
            if !known.contains(field.as_str()) {
                known.insert(field.clone());
                fields.push(field.clone());
            }
        }
        self.replace_with_fields(name, fields, rows);
    }

    /// Replaces a table with exactly these columns in this order (other keys of a row are
    /// dropped, a missing cell is written blank). True when the result differs from the base.
    pub(crate) fn replace_with_fields(&mut self, name: &str, fields: Vec<String>, rows: Vec<Cells>) -> bool {
        let replacement = self.replacement(name, fields, rows);
        self.commit_replacement(name, replacement)
    }

    /// Records what `replacement` made: the table when it differs from the base, otherwise the table is left as the
    /// base has it. True when the result differs from the base.
    pub(crate) fn commit_replacement(&mut self, name: &str, replacement: Option<Table>) -> bool {
        match replacement {
            Some(table) => {
                self.changed.insert(name.into(), table);
                true
            }
            None => {
                self.changed.remove(name);
                false
            }
        }
    }

    /// The table `replace_with_fields` would record for these columns and rows, or None when that is the base's own
    /// table (or nothing). It reads the overlay only, so tables can be built side by side.
    pub(crate) fn replacement(&self, name: &str, fields: Vec<String>, rows: Vec<Cells>) -> Option<Table> {
        if fields.is_empty() || (rows.is_empty() && self.base.table(name).is_err()) {
            return None;
        }
        // Rows read from one table share its columns: each cell moves to its column by position. Other rows
        // are read by name.
        let shared = rows.first().and_then(|r| r.columns().cloned()).filter(|c| rows.iter().all(|r| r.columns().is_some_and(|x| std::sync::Arc::ptr_eq(x, c))));
        let unique = fields.iter().collect::<std::collections::BTreeSet<_>>().len() == fields.len();
        let positions: Option<Vec<Option<usize>>> = shared.as_ref().filter(|_| unique).map(|c| fields.iter().map(|f| Cells::position_in(c, f)).collect());
        let mut order: Vec<usize> = (0..fields.len()).collect();
        order.sort_by(|&a, &b| fields[a].cmp(&fields[b]));
        let table = Table {
            name: name.into(),
            rows: rows
.into_iter()
.map(|mut row| {
                    if let Some(positions) = &positions {
                        return fields
.iter()
.zip(positions)
.map(|(field, at)| match at {
                                Some(i) => row.take_at(*i),
                                None => row.remove(field),
                            }.unwrap_or_default())
.collect();
                    }
                    let mut out = vec![String::new(); fields.len()];
                    let mut cells = row.into_iter().peekable();
                    for (position, &index) in order.iter().enumerate() {
                        let field = fields[index].as_str();
                        while cells.next_if(|(key, _)| key.as_str() < field).is_some() {}
                        if cells.peek().is_some_and(|(key, _)| key.as_str() == field) {
                            let repeated = order.get(position + 1).is_some_and(|&next| fields[next] == field);
                            if repeated {
                                if let Some((_, value)) = cells.peek() {
                                    out[index].clone_from(value);
                                }
                            } else if let Some((_, value)) = cells.next() {
                                out[index] = value;
                            }
                        }
                    }
                    out
                })
.collect(),
            fields,
        };
        (self.base.table(name).ok() != Some(&table)).then_some(table)
    }

    /// Every table the output holds: the base's in file order, then tables `replace` added.
    pub(crate) fn table_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.base.tables.iter().map(|t| t.name.clone()).collect();
        for name in self.changed.keys() {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    pub(crate) fn rows(&self, name: &str) -> Vec<Cells> {
        self.table(name)
.map(|t| {
                // The rows share one description of the table's columns; each holds its cells in column order
                //.
                let columns = Columns::new(t.fields.clone());
                t.rows.iter().map(|row| Cells::dense(&columns, row)).collect()
            })
.unwrap_or_default()
    }

    /// The retained file's own table, whatever the overlay has since replaced it with.
    pub(crate) fn base_table(&self, name: &str) -> Option<&Table> {
        self.base.table(name).ok()
    }

    /// True when the table is the base's own (no replacement recorded for it).
    pub(crate) fn is_base(&self, name: &str) -> bool {
        !self.changed.contains_key(name)
    }

    pub(crate) fn table(&self, name: &str) -> Option<&Table> {
        self.changed
.get(name)
.or_else(|| self.base.table(name).ok())
    }

    pub(crate) fn finish(self, encoding: TextEncoding) -> Result<Vec<u8>> {
        self.finish_as(encoding).map(|(bytes, _)| bytes)
    }

    /// True when a changed table holds a letter Windows-1252 cannot write (Arabic, Hebrew, Greek, Chinese...).
    fn holds_letters_outside_1252(&self) -> bool {
        self.changed.values().any(|table| {
            table.rows.iter().flatten().any(|cell| !cell.is_ascii() && TextEncoding::windows_1252_as_compat(cell).1 > 0)
        })
    }

    /// The file and the encoding it is written in. A Windows-1252 file that must hold a letter outside Windows-1252 is
    /// written whole as UTF-8 (the unchanged lines are decoded from Windows-1252 first), so no letter becomes "?" and the
    /// file never mixes two encodings; the caller labels the file with the encoding returned.
    pub(crate) fn finish_as(self, encoding: TextEncoding) -> Result<(Vec<u8>, TextEncoding)> {
        if matches!(encoding, TextEncoding::Windows1252) && self.holds_letters_outside_1252() {
            let (text, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(self.base.original_bytes());
            let mut widened = self.base.clone();
            widened.raw = text.as_bytes().to_vec();
            let overlay = Overlay { base: &widened, changed: self.changed };
            return overlay.finish_in(TextEncoding::Utf8).map(|bytes| (bytes, TextEncoding::Utf8));
        }
        self.finish_in(encoding).map(|bytes| (bytes, encoding))
    }

    fn finish_in(self, encoding: TextEncoding) -> Result<Vec<u8>> {
        if self.changed.is_empty() {
            return Ok(self.base.original_bytes().to_vec());
        }
        if self.changed.values().all(|table| {
            self.base
.table(&table.name)
.is_ok_and(|old| old.fields == table.fields && old.rows.len() == table.rows.len())
        }) {
            let mut edits = BTreeMap::new();
            for (ti, old) in self.base.tables.iter().enumerate() {
                let Some(table) = self.changed.get(&old.name) else {
                    continue;
                };
                for (ri, (before, after)) in old.rows.iter().zip(&table.rows).enumerate() {
                    for (ci, (from, to)) in before.iter().zip(after).enumerate() {
                        if from != to {
                            if to.contains(['\t', '\r', '\n', '\0']) {
                                return Err(format!(
                                    "{} contains a value with an XER record delimiter",
                                    old.name
));
                            }
                            let mut value = Vec::new();
                            append_encoded(&mut value, to, encoding, &table.name)?;
                            edits.insert((ti, ri, ci), value);
                        }
                    }
                }
            }
            let bytes = crate::source_names::patch_cells(self.base.original_bytes(), &edits)?;
            if bytes.len() > MAX_XER_EXPORT_BYTES {
                return Err(format!("Edited XER exceeds the {MAX_XER_EXPORT_MIB} MiB XER export limit"));
            }
            return Ok(bytes);
        }
        let mut appended: Vec<_> = self
.changed
.values()
.filter(|t| self.base.table(&t.name).is_err())
.collect();
        appended.sort_by_key(|t| crate::project_export::table_order(&t.name));
        let mut pending = appended.into_iter().peekable();
        let mut suppress_records = false;
        let mut output = Vec::with_capacity(self.base.original_bytes().len());
        let newline = if self
.base
.original_bytes()
.split_inclusive(|b| *b == b'\n')
.next()
.is_some_and(|line| line.ends_with(b"\r\n"))
        {
            "\r\n"
        } else {
            "\n"
        };
        // A header line ending in a blank field name (files from other tools; the lenient reader
        // drops it) keeps that blank at its end when the table is rewritten.
        let mut trailing_blank_header = BTreeSet::new();
        let mut current_table = "";
        for line in self.base.original_bytes().split(|b| *b == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if let Some(name) = line.strip_prefix(b"%T\t") {
                current_table = std::str::from_utf8(name).unwrap_or("");
            } else if line.starts_with(b"%F\t") && line.ends_with(b"\t") {
                trailing_blank_header.insert(current_table);
            }
        }
        // The changed tables are rendered side by side; the file is assembled in its own order below, so a
        // table's text and the order of any error are what the one-after-another writer gave.
        let rendered: std::cell::RefCell<BTreeMap<&str, Result<Vec<u8>>>> = std::cell::RefCell::new(std::thread::scope(|scope| {
            let render = |table: &Table, blank: bool| {
                let mut text = Vec::new();
                write_table(&mut text, table, encoding, newline, blank).map(|()| text)
            };
            let mut spawned = Vec::new();
            let mut done = BTreeMap::new();
            for (name, table) in &self.changed {
                let blank = trailing_blank_header.contains(name.as_str());
                // The browser cannot start a thread: every table is rendered here, in the same order and to the same bytes.
                if cfg!(not(target_arch = "wasm32")) && table.rows.len() >= 1000 {
                    spawned.push((name.as_str(), scope.spawn(move || render(table, blank))));
                } else {
                    done.insert(name.as_str(), render(table, blank));
                }
            }
            for (name, handle) in spawned {
                done.insert(name, handle.join().unwrap_or_else(|_| Err("Writing an XER table failed".to_owned())));
            }
            done
        }));
        let mut write_missing = |output: &mut Vec<u8>, before: usize| -> Result<()> {
            while pending
.peek()
.is_some_and(|t| crate::project_export::table_order(&t.name) < before)
            {
                if !output.ends_with(b"\n") {
                    output.extend_from_slice(newline.as_bytes());
                }
                let table = pending.next().unwrap();
                match rendered.borrow_mut().remove(table.name.as_str()) {
                    Some(text) => output.extend_from_slice(&text?),
                    None => write_table(output, table, encoding, newline, false)?,
                }
            }
            Ok(())
        };
        for (index, line) in self
.base
.original_bytes()
.split_inclusive(|b| *b == b'\n')
.enumerate()
        {
            let content = line.strip_suffix(b"\n").unwrap_or(line);
            let content = content.strip_suffix(b"\r").unwrap_or(content);
            if let Some(name) = content.strip_prefix(b"%T\t") {
                let name =
                    std::str::from_utf8(name).map_err(|_| "Unexpected non-ASCII XER table name")?;
                write_missing(&mut output, crate::project_export::table_order(name))?;
                suppress_records = self.changed.contains_key(name);
                if let Some(table) = self.changed.get(name) {
                    match rendered.borrow_mut().remove(name) {
                        Some(text) => output.extend_from_slice(&text?),
                        None => write_table(&mut output, table, encoding, newline, trailing_blank_header.contains(name))?,
                    }
                    continue;
                }
            } else if index > 0
                && (content.starts_with(b"%E")
                    || (!content.starts_with(b"%") && !content.iter().all(u8::is_ascii_whitespace)))
            {
                write_missing(&mut output, usize::MAX)?;
                suppress_records = false;
            }
            if !suppress_records || !(content.starts_with(b"%F\t") || content.starts_with(b"%R\t"))
            {
                output.extend_from_slice(line);
            }
        }
        write_missing(&mut output, usize::MAX)?;
        if output.len() > MAX_XER_EXPORT_BYTES {
            return Err(format!("Edited XER exceeds the {MAX_XER_EXPORT_MIB} MiB XER export limit"));
        }
        Ok(output)
    }
}

fn write_table(
    out: &mut Vec<u8>,
    table: &Table,
    encoding: TextEncoding,
    newline: &str,
    trailing_blank_header: bool,
) -> Result<()> {
    let blank = if trailing_blank_header && table.fields.last().is_some_and(|f| !f.is_empty()) { "\t" } else { "" };
    let mut text = format!(
        "%T\t{}{newline}%F\t{}{blank}{newline}",
        table.name,
        table.fields.join("\t")
);
    for row in &table.rows {
        if row
.iter()
.any(|value| value.contains(['\t', '\r', '\n', '\0']))
        {
            return Err(format!(
                "{} contains a value with an XER record delimiter",
                table.name
));
        }
        text.push_str("%R\t");
        text.push_str(&row.join("\t"));
        text.push_str(newline);
    }
    append_encoded(out, &text, encoding, &table.name)
}

fn append_encoded(
    out: &mut Vec<u8>,
    text: &str,
    encoding: TextEncoding,
    table: &str,
) -> Result<()> {
    match encoding {
        TextEncoding::Utf8 => out.extend_from_slice(text.as_bytes()),
        TextEncoding::Windows1252 => {
            // The standard behaviour writes what Windows-1252 lacks as "?" (see `TextEncoding::windows_1252_as_compat`), as `table` is written.
            let _ = table;
            out.extend_from_slice(&TextEncoding::windows_1252_as_compat(text).0);
        }
    }
    Ok(())
}
