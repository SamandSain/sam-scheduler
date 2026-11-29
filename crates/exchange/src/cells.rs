//! A row of an XER table as the exporter edits it.
//!
//! It behaves as the ordered map from column name to text that the exporter used for every row (absent columns read
//! as blank, iteration is in name order, a column it did not have can be added), but a row read from a table keeps its
//! cells in the table's column order in one list beside a shared description of the columns. Reading a table into rows
//! and writing rows back to a table then copy cell text only: no key per cell, no tree per row.
use std::collections::BTreeMap;
use std::sync::Arc;

/// The columns of one table, shared by every row read from it.
#[derive(Debug)]
pub(crate) struct Columns {
    names: Vec<String>,
    /// Column positions in name order (a name repeated keeps its last position, as a map built from the pairs does).
    sorted: Vec<usize>,
    lookup: BTreeMap<String, usize>,
}

impl Columns {
    pub(crate) fn new(names: Vec<String>) -> Arc<Self> {
        let mut lookup = BTreeMap::new();
        for (i, name) in names.iter().enumerate() {
            lookup.insert(name.clone(), i);
        }
        let mut sorted: Vec<usize> = lookup.values().copied().collect();
        sorted.sort_by(|&a, &b| names[a].cmp(&names[b]));
        Arc::new(Self { names, sorted, lookup })
    }
    pub(crate) fn names(&self) -> &[String] {
        &self.names
    }
}

#[derive(Clone, Default, Debug)]
pub(crate) struct Cells {
    columns: Option<Arc<Columns>>,
    /// Cell text by column position; None for a column removed from this row or absent (a short row).
    dense: Vec<Option<String>>,
    /// Columns not in `columns` (all of them for a row made from pairs).
    extra: BTreeMap<String, String>,
}

impl Cells {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// A row of `columns` with these cells (a row shorter than the columns has the cells it has).
    pub(crate) fn dense(columns: &Arc<Columns>, row: &[String]) -> Self {
        let n = columns.names.len().min(row.len());
        // A name repeated in the columns reads as its last position only, as the map built from the pairs did.
        let mut dense: Vec<Option<String>> = row[..n].iter().cloned().map(Some).collect();
        if columns.lookup.len() != columns.names.len() {
            for (i, name) in columns.names.iter().enumerate().take(n) {
                if columns.lookup.get(name) != Some(&i) {
                    dense[i] = None;
                }
            }
        }
        Self { columns: Some(columns.clone()), dense, extra: BTreeMap::new() }
    }

    /// The columns of a projected table's first row, when every name is different: rows of one projection
    /// that list the same names in the same order share them (see `from_record`).
    pub(crate) fn columns_of_record(row: &[(&'static str, String)]) -> Option<Arc<Columns>> {
        let columns = Columns::new(row.iter().map(|(name, _)| (*name).to_owned()).collect());
        (columns.lookup.len() == columns.names.len()).then_some(columns)
    }

    /// A row built by a table builder, in `columns` when it lists exactly those names in that order (no key text and
    /// no tree per row), otherwise held by name as before.
    pub(crate) fn from_record(columns: Option<&Arc<Columns>>, row: Vec<(&'static str, String)>) -> Self {
        if let Some(columns) = columns
            && row.len() == columns.names.len()
            && row.iter().zip(&columns.names).all(|((name, _), known)| *name == known.as_str())
        {
            return Self { columns: Some(columns.clone()), dense: row.into_iter().map(|(_, value)| Some(value)).collect(), extra: BTreeMap::new() };
        }
        row.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
    }

    /// The columns this row was read with, when it was read from a table.
    pub(crate) fn columns(&self) -> Option<&Arc<Columns>> {
        self.columns.as_ref()
    }

    /// The cell at column position `i` of the row's columns, moved out.
    pub(crate) fn take_at(&mut self, i: usize) -> Option<String> {
        self.dense.get_mut(i).and_then(Option::take)
    }

    /// The position of a column of this set of columns.
    pub(crate) fn position_in(columns: &Columns, name: &str) -> Option<usize> {
        columns.lookup.get(name).copied()
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.columns.as_ref().and_then(|c| c.lookup.get(key).copied())
    }

    pub(crate) fn get(&self, key: &str) -> Option<&String> {
        match self.position(key) {
            Some(i) => self.dense.get(i).and_then(Option::as_ref),
            None => self.extra.get(key),
        }
    }

    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    pub(crate) fn insert(&mut self, key: String, value: String) -> Option<String> {
        match self.position(&key) {
            Some(i) => {
                if self.dense.len() <= i {
                    self.dense.resize(i + 1, None);
                }
                self.dense[i].replace(value)
            }
            None => self.extra.insert(key, value),
        }
    }

    pub(crate) fn remove(&mut self, key: &str) -> Option<String> {
        match self.position(key) {
            Some(i) => self.dense.get_mut(i).and_then(Option::take),
            None => self.extra.remove(key),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.dense.iter().flatten().count() + self.extra.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every column with its text, in name order.
    pub(crate) fn iter(&self) -> std::vec::IntoIter<(&String, &String)> {
        let mut pairs: Vec<(&String, &String)> = Vec::with_capacity(self.len());
        if let Some(columns) = &self.columns {
            for &i in &columns.sorted {
                if let Some(Some(value)) = self.dense.get(i) {
                    pairs.push((&columns.names[i], value));
                }
            }
        }
        if !self.extra.is_empty() {
            pairs.extend(self.extra.iter());
            pairs.sort_by(|a, b| a.0.cmp(b.0));
        }
        pairs.into_iter()
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &String> {
        self.iter().map(|(key, _)| key)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &String> {
        self.iter().map(|(_, value)| value)
    }

    pub(crate) fn extend<I: IntoIterator<Item = (String, String)>>(&mut self, pairs: I) {
        for (key, value) in pairs {
            self.insert(key, value);
        }
    }
}

impl PartialEq for Cells {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.iter().zip(other.iter()).all(|(a, b)| a == b)
    }
}

impl Eq for Cells {}

impl FromIterator<(String, String)> for Cells {
    fn from_iter<I: IntoIterator<Item = (String, String)>>(pairs: I) -> Self {
        Self { columns: None, dense: Vec::new(), extra: pairs.into_iter().collect() }
    }
}

impl<'a> IntoIterator for &'a Cells {
    type Item = (&'a String, &'a String);
    type IntoIter = std::vec::IntoIter<(&'a String, &'a String)>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl IntoIterator for Cells {
    type Item = (String, String);
    type IntoIter = std::vec::IntoIter<(String, String)>;
    fn into_iter(self) -> Self::IntoIter {
        let mut pairs: Vec<(String, String)> = Vec::with_capacity(self.len());
        if let Some(columns) = &self.columns {
            for &i in &columns.sorted {
                if let Some(Some(value)) = self.dense.get(i) {
                    pairs.push((columns.names[i].clone(), value.clone()));
                }
            }
        }
        pairs.extend(self.extra);
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        pairs.into_iter()
    }
}

impl<'a> IntoIterator for &'a mut Cells {
    type Item = (&'a String, &'a mut String);
    type IntoIter = std::vec::IntoIter<(&'a String, &'a mut String)>;
    fn into_iter(self) -> Self::IntoIter {
        let Cells { columns, dense, extra } = self;
        let mut pairs: Vec<(&'a String, &'a mut String)> = Vec::new();
        if let Some(columns) = columns.as_ref() {
            for (name, value) in columns.names.iter().zip(dense.iter_mut()) {
                if let Some(value) = value {
                    pairs.push((name, value));
                }
            }
        }
        pairs.extend(extra.iter_mut().map(|(k, v)| (&*k, v)));
        pairs.into_iter()
    }
}

impl<const N: usize> From<[(String, String); N]> for Cells {
    fn from(pairs: [(String, String); N]) -> Self {
        pairs.into_iter().collect()
    }
}

/// Reading a cell by column name from a row, however the row is held.
pub(crate) trait CellLookup {
    fn cell(&self, field: &str) -> Option<&String>;
}

impl CellLookup for Cells {
    fn cell(&self, field: &str) -> Option<&String> {
        self.get(field)
    }
}

impl CellLookup for BTreeMap<String, String> {
    fn cell(&self, field: &str) -> Option<&String> {
        self.get(field)
    }
}

impl<T: CellLookup + ?Sized> CellLookup for &T {
    fn cell(&self, field: &str) -> Option<&String> {
        (**self).cell(field)
    }
}

impl<T: CellLookup + ?Sized> CellLookup for &mut T {
    fn cell(&self, field: &str) -> Option<&String> {
        (**self).cell(field)
    }
}
