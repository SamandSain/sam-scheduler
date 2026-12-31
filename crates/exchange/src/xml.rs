//! Byte-preserving, bounded inspection of 22.12 release XML exports.
use quick_xml::{NsReader, XmlVersion, events::Event, name::ResolveResult};
use sam_domain::{ActivityKey, ActivityResult, Calculation, Producer, RunOutput, sha256};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// The most elements one XML may hold: a 128 MiB file cannot hold many more (an element is at least about 40 bytes).
const MAX_ELEMENTS: usize = 3_000_000;

pub const COMPAT_NAMESPACE: &str = concat!(crate::xml_ns_prefix!(), "22.12/API/BusinessObjects");
pub(crate) const XSI_NAMESPACE: &str = "http://www.w3.org/2001/XMLSchema-instance";
pub const XML_RESULT_FIELDS: &[&str] = &[
    "RemainingEarlyStartDate",
    "RemainingEarlyFinishDate",
    "RemainingLateStartDate",
    "RemainingLateFinishDate",
    "RemainingDuration",
];
const WARNING: &str = "Original bytes retained. Only five remaining-work XML fields are projected, without date/decimal normalization. No semantic project import, edited XML export, independent calculation or source compatibility attestation. Other information remains uninterpreted.";

#[derive(Debug)]
struct Node {
    namespace: String,
    name: String,
    start: usize,
    /// Byte offset just past the element's end tag (X9: packet partition and set export).
    end: usize,
    text: String,
    attributes: usize,
    /// `xsi:nil="true"` on the element (counted in `attributes` too).
    nil: bool,
    children: Vec<usize>,
}
#[derive(Debug)]
pub struct CompatXmlDocument {
    raw: Vec<u8>,
    nodes: Vec<Node>,
    /// The namespace the file's root names when it is another release's than `COMPAT_NAMESPACE`: the nodes are read as
    /// `COMPAT_NAMESPACE` so one reader serves every release, the file's own is kept here.
    source_namespace: Option<String>,
    /// Elements the XML import met that its lists do not read: each one's `record/element` path,
    /// whether a release's schema names it, and whether it holds a value. They stay in the original bytes; the
    /// import names them, and one no schema names that holds a value blocks Schedule.
    unlisted: std::sync::Mutex<Vec<Unlisted>>,
}
/// One element the XML import kept without reading (see `CompatXmlDocument::unlisted`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unlisted {
    pub path: String,
    pub compat_schema: bool,
    pub populated: bool,
}
/// One XML business object (a Project, or a record directly inside a Project such as an
/// Activity, ResourceAssignment or WBS, or a top-level Resource) with every scalar leaf it
/// carries, read as exact text. `None` is an `xsi:nil` or empty element. Used by the
/// `XML_RESULT_FIELDS`; nothing is normalized or interpreted here.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct XmlRecord {
    pub element: String,
    /// The containing Project's `Id`; `None` for top-level records.
    pub project: Option<String>,
    pub leaves: BTreeMap<String, Option<String>>,
}
#[derive(Serialize)]
pub struct XmlInspection {
    pub sha256: String,
    pub bytes: usize,
    pub namespace: String,
    /// Expanded names keep foreign extension elements distinct.
    pub element_counts: BTreeMap<String, usize>,
    pub projects: usize,
    pub activities: usize,
    pub unprojected_elements: Vec<String>,
    pub projection_fields: Vec<String>,
    pub warning: String,
}

/// What a person is told who gives a Microsoft Project.mpp to a reader of another format.
pub(crate) fn mpp_message() -> String {
    "This is a Microsoft Project .mpp file. Open it with File > Import, Microsoft Project. Nothing was imported.".into()
}
/// True when the bytes begin like a Microsoft Project.mpp (an OLE compound file).
pub(crate) fn is_mpp(raw: &[u8]) -> bool {
    raw.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
}
/// A plain reason when the file is plainly not XML (a.mpp, or text that does not start with a tag), before the XML
/// reader's own words ("Only UTF-8 XML is supported [byte 0]") could mislead. UTF-16 files keep the reader's message.
fn not_xml_reason(raw: &[u8]) -> Option<String> {
    if is_mpp(raw) {
        return Some(mpp_message());
    }
    if raw.starts_with(&[0xFF, 0xFE]) || raw.starts_with(&[0xFE, 0xFF]) {
        return Some("This file is saved as UTF-16 text, which SAM does not read. Save it again as UTF-8 (in a text editor choose Save As, encoding UTF-8), then use it. Nothing was imported.".into());
    }
    let body = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    let Some(first) = body.iter().find(|b| !b.is_ascii_whitespace()) else {
        return Some("The file is empty: it holds no XML. Choose the exported XML file. Nothing was imported.".into());
    };
    let head: String = body.iter().take(256).map(|b| char::from(*b).to_ascii_lowercase()).collect();
    let head = head.trim_start();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        return Some("This file is a web page (HTML), not XML. Choose the exported XML file, not a saved or downloaded page. Nothing was imported.".into());
    }
    (*first != b'<').then(|| "This file is not XML: it does not start with an XML tag. Check that you chose the exported XML file, not another kind of file. Nothing was imported.".into())
}

fn located(raw: &[u8], message: &str, offset: usize) -> String {
    let line = 1 + raw[..offset.min(raw.len())].iter().filter(|&&b| b == b'\n').count();
    format!("XML line {line}: {message} [byte {offset}]")
}
fn parse_context(nodes: &[Node], stack: &[usize], message: String) -> String {
    let mut parts = Vec::new();
    for kind in ["Project", "Activity"] {
        if let Some(&parent) = stack
.iter()
.rev()
.find(|&&i| nodes[i].name == kind && nodes[i].namespace == COMPAT_NAMESPACE)
        {
            let ids: Vec<_> = nodes[parent]
.children
.iter()
.copied()
.filter(|&i| nodes[i].name == "Id" && nodes[i].namespace == COMPAT_NAMESPACE)
.collect();
            if let [id] = ids.as_slice() {
                let n = &nodes[*id];
                if !stack.contains(id)
                    && n.children.is_empty()
                    && n.attributes == 0
                    && !n.text.trim().is_empty()
                {
                    parts.push(format!("{kind} Id={:?}", n.text));
                }
            }
        }
    }
    if parts.is_empty() {
        message
    } else {
        format!("{message} [{}]", parts.join(", "))
    }
}
fn valid_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}
// The observed vocabulary uses ASCII names. Reject other names explicitly
// rather than claiming a complete Unicode XML-name implementation.
fn check_name(name: &[u8]) -> Result<(), String> {
    let parts: Vec<_> = name.split(|b| *b == b':').collect();
    if parts.len() > 2
        || parts.iter().any(|p| {
            p.is_empty()
                || !(p[0].is_ascii_alphabetic() || p[0] == b'_')
                || p.iter()
.any(|b| !(b.is_ascii_alphanumeric() || b"_.-".contains(b)))
        })
    {
        return Err("Only valid ASCII XML qualified names are supported".into());
    }
    Ok(())
}
fn namespace(value: ResolveResult<'_>) -> Result<String, String> {
    match value {
        ResolveResult::Bound(n) => std::str::from_utf8(n.as_ref())
.map(str::to_owned)
.map_err(|e| e.to_string()),
        ResolveResult::Unbound => Ok(String::new()),
        ResolveResult::Unknown(_) => Err("Unbound XML namespace prefix".into()),
    }
}
fn append_text(nodes: &mut [Node], stack: &[usize], text: &str) -> Result<(), String> {
    if !text.chars().all(valid_char) {
        return Err("Invalid XML 1.0 character".into());
    }
    if let Some(index) = stack.last() {
        nodes[*index].text.push_str(text);
    } else if !text.trim().is_empty() {
        return Err("Text outside XML root".into());
    }
    Ok(())
}
/// The release named by the format's schema namespace (see `xml_namespace`).
pub fn schema_release(namespace: &str) -> Option<sam_domain::compat_version::Release> {
    let rest = namespace.strip_prefix(crate::xml_namespace::PREFIX)?;
    let release = rest.strip_suffix("/API/BusinessObjects")?;
    sam_domain::compat_version::Release::parse(release).filter(|r| r.label() == release)
}

/// Many programs write the schema only where it is to be found (`xsi:schemaLocation`), and leave its name off the elements. The release that
/// stands there, of the program's own schema or of its API's (`.../the standard/the standard behaviour/V18.1/API/BusinessObjects`).
fn release_in_location(raw: &[u8]) -> Option<sam_domain::compat_version::Release> {
    let head = String::from_utf8_lossy(&raw[..raw.len().min(8192)]);
    let root = &head[head.find("<APIBusinessObjects")?..];
    let root = &root[..root.find('>')?];
    let at = root.find("schemaLocation")?;
    let named = &root[at + root[at..].find("/V")? + 2..];
    let release = named.split('/').next()?;
    (named[release.len()..].starts_with("/API/BusinessObjects")).then(|| sam_domain::compat_version::Release::parse(release)).flatten().filter(|r| r.label() == release)
}

/// The release an XML's schema namespace names, read from the start of the file without parsing it.
pub fn release_in_bytes(bytes: &[u8]) -> Option<sam_domain::compat_version::Release> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]);
    let at = head.find(crate::xml_namespace::SEGMENT)? + crate::xml_namespace::SEGMENT.len();
    let release = head[at..].split('/').next()?;
    sam_domain::compat_version::Release::parse(release).filter(|r| r.label() == release)
}

impl CompatXmlDocument {
    pub fn parse(raw: Vec<u8>) -> Result<Self, String> {
        let mut doc = Self::parse_any_root(raw)?;
        let root = &doc.nodes[0];
        // Any release's V<major>.<minor> schema namespace (V22.12, V25.12, V8.2,...): the elements are the same names.
        let release = schema_release(&root.namespace);
        if release.is_none() && root.name == "APIBusinessObjects" && (root.namespace.is_empty() || root.namespace.ends_with("/API/BusinessObjects"))
            && let Some(release) = release_in_location(&doc.raw).or_else(|| root.namespace.strip_prefix(crate::xml_namespace::WEB_PREFIX).and_then(|r| sam_domain::compat_version::Release::parse(r.strip_suffix("/API/BusinessObjects")?))) {
            let own = root.namespace.clone();
            for n in &mut doc.nodes { if n.namespace == own { n.namespace = COMPAT_NAMESPACE.into(); } }
            doc.source_namespace = Some(crate::xml_namespace::namespace(&release.label()));
            return Ok(doc);
        }
        if root.name == "Project" {
            return Err("This is a Microsoft Project XML file, not the XML SAM's XML commands read (the file SAM's own XML export writes). Use workspace preview-msp or import-msp xml for a Microsoft Project file.".into());
        }
        if root.name != "APIBusinessObjects" || release.is_none() {
            return Err(located(
                &doc.raw,
                "This XML file does not start with the schedule and release information SAM needs. Choose a schedule XML export with an APIBusinessObjects root and a release such as V22.12 or V25.12.",
                root.start,
));
        }
        if root.namespace != COMPAT_NAMESPACE {
            let own = root.namespace.clone();
            for n in &mut doc.nodes {
                if n.namespace == own {
                    n.namespace = COMPAT_NAMESPACE.into();
                }
            }
            doc.source_namespace = Some(own);
        }
        Ok(doc)
    }
    /// The release whose schema namespace the file names (22.12 when it names that one).
    pub fn schema_release(&self) -> Option<sam_domain::compat_version::Release> {
        match &self.source_namespace {
            Some(ns) => schema_release(ns),
            None => schema_release(COMPAT_NAMESPACE),
        }
    }
    /// The same strict reader without the root check (Microsoft Project XML, msp_xml).
    pub(crate) fn parse_any_root(raw: Vec<u8>) -> Result<Self, String> {
        if raw.len() > 128 * 1024 * 1024 {
            return Err("XML inspection limit is 128 MiB".into());
        }
        if let Some(reason) = not_xml_reason(&raw) {
            return Err(reason);
        }
        let text = std::str::from_utf8(&raw)
.map_err(|e| located(&raw, "Save the XML file as UTF-8 and try again.", e.valid_up_to()))?;
        if let Some((offset, character)) = text.char_indices().find(|(_, c)| !valid_char(*c)) {
            return Err(located(&raw, &format!("Invalid XML 1.0 character U+{:04X}. Remove it and try again.", u32::from(character)), offset));
        }
        let bom = if text.starts_with('\u{feff}') { 3 } else { 0 };
        let mut reader = NsReader::from_str(text.strip_prefix('\u{feff}').unwrap_or(text));
        reader.config_mut().enable_all_checks(true);
        reader.config_mut().expand_empty_elements = true;
        let mut nodes: Vec<Node> = Vec::new();
        let mut stack: Vec<usize> = Vec::new();
        let mut declaration_seen = false;
        loop {
            let event_position = reader.buffer_position();
            let event = match reader.read_event() {
                Ok(event) => event,
                Err(e) => {
                    // A file that ends inside a tag is told as cut off, without a byte number or an element name.
                    let said = e.to_string();
                    if said.contains("not found before end of input") || said.contains("tag not closed") || said.contains("unexpected end") {
                        return Err("The XML file may be cut off (it ends in the middle of a tag); export it again and use the new file. Nothing was imported.".into());
                    }
                    return Err(parse_context(
                        &nodes,
                        &stack,
                        located(
                            &raw,
                            &format!("Invalid XML. Check the opening and closing tags or export the file again. Details: {e}"),
                            reader.error_position() as usize + bom,
),
));
                }
            };
            let eof = matches!(event, Event::Eof);
            (|| -> Result<(), String> {
                match event {
                    Event::Start(e) => {
                        check_name(e.name().as_ref())?;
                        if stack.is_empty() && !nodes.is_empty() {
                            return Err("Multiple XML roots".into());
                        }
                        if stack.len() >= 128 {
                            return Err("XML nesting exceeds inspection limit".into());
                        }
                        if nodes.len() >= MAX_ELEMENTS {
                            return Err("The XML holds more than 3,000,000 elements, which SAM does not read. Split the project into several files".into());
                        }
                        let (ns, local) = reader.resolver().resolve_element(e.name());
                        let ns = namespace(ns)?;
                        let name = std::str::from_utf8(local.as_ref())
.map_err(|e| e.to_string())?
.to_owned();
                        let mut attributes = 0;
                        let mut nil = false;
                        let mut expanded_attributes = BTreeSet::new();
                        for a in e.attributes() {
                            let a = a.map_err(|e| format!("Invalid XML attribute: {e}"))?;
                            check_name(a.key.as_ref())?;
                            if a.value.contains(&b'<') {
                                return Err("Unescaped '<' in XML attribute".into());
                            }
                            let value = a
.decoded_and_normalized_value(
                                    XmlVersion::Explicit1_0,
                                    reader.decoder(),
)
.map_err(|e| e.to_string())?;
                            if !value.chars().all(valid_char) {
                                return Err("Invalid XML attribute character".into());
                            }
                            if a.key.as_ref() == b"xmlns" || a.key.as_ref().starts_with(b"xmlns:") {
                                continue;
                            }
                            let (ans, aname) = reader.resolver().resolve_attribute(a.key);
                            let key = (namespace(ans)?, aname.as_ref().to_vec());
                            let is_nil = key.0 == XSI_NAMESPACE && key.1 == b"nil";
                            if !expanded_attributes.insert(key) {
                                return Err("Duplicate expanded XML attribute".into());
                            }
                            if is_nil && value.trim() == "true" {
                                nil = true;
                            }
                            attributes += 1;
                        }
                        let index = nodes.len();
                        if let Some(parent) = stack.last() {
                            nodes[*parent].children.push(index);
                        }
                        nodes.push(Node {
                            namespace: ns,
                            name,
                            start: event_position as usize + bom,
                            end: 0,
                            text: String::new(),
                            attributes,
                            nil,
                            children: vec![],
                        });
                        stack.push(index);
                    }
                    Event::End(_) => {
                        let closed = stack.pop().ok_or("Unexpected XML closing element")?;
                        // An expanded empty element's synthetic end leaves the position after `/>`.
                        nodes[closed].end = reader.buffer_position() as usize + bom;
                    }
                    Event::Text(e) => {
                        if (*e).windows(3).any(|w| w == b"]]>") {
                            return Err("Unescaped CDATA terminator in XML text".into());
                        }
                        append_text(
                            &mut nodes,
                            &stack,
                            &e.xml10_content().map_err(|e| e.to_string())?,
)?;
                    }
                    Event::CData(e) => {
                        if stack.is_empty() {
                            return Err("CDATA outside XML root".into());
                        }
                        append_text(
                            &mut nodes,
                            &stack,
                            &e.xml10_content().map_err(|e| e.to_string())?,
)?;
                    }
                    Event::GeneralRef(e) => {
                        if stack.is_empty() {
                            return Err("Entity reference outside XML root".into());
                        }
                        let value =
                            if let Some(c) = e.resolve_char_ref().map_err(|e| e.to_string())? {
                                c.to_string()
                            } else {
                                quick_xml::escape::resolve_xml_entity(
                                    &e.decode().map_err(|e| e.to_string())?,
)
.ok_or("Unsupported XML entity")?
.to_owned()
                            };
                        append_text(&mut nodes, &stack, &value)?;
                    }
                    Event::Decl(e) => {
                        if declaration_seen || !nodes.is_empty() || event_position != 0 {
                            return Err("Misplaced XML declaration".into());
                        }
                        declaration_seen = true;
                        let declaration = quick_xml::events::BytesStart::from_content(
                            std::str::from_utf8(e.as_ref()).map_err(|e| e.to_string())?,
                            3,
);
                        let mut standalone_seen = false;
                        for attribute in declaration.attributes() {
                            let attribute = attribute.map_err(|e| e.to_string())?;
                            match attribute.key.as_ref() {
                                b"version" => {}
                                b"encoding" if !standalone_seen => {}
                                b"standalone"
                                    if matches!(attribute.value.as_ref(), b"yes" | b"no") =>
                                {
                                    standalone_seen = true;
                                }
                                _ => {
                                    return Err(
                                        "Unsupported or misplaced XML declaration attribute".into(),
);
                                }
                            }
                        }
                        if e.version().map_err(|e| e.to_string())?.as_ref() != b"1.0" {
                            return Err("Only XML 1.0 is supported".into());
                        }
                        if let Some(encoding) = e.encoding()
                            && !encoding
.map_err(|e| e.to_string())?
.eq_ignore_ascii_case(b"utf-8")
                        {
                            return Err("Only UTF-8 XML is supported".into());
                        }
                    }
                    Event::DocType(_) => {
                        return Err("DTD and external entities are not supported".into());
                    }
                    Event::PI(_) => {
                        return Err("XML processing instructions are not supported".into());
                    }
                    Event::Comment(_) => {}
                    Event::Eof => {}
                    Event::Empty(_) => unreachable!("empty elements are expanded"),
                }
                Ok(())
            })()
.map_err(|e| {
                parse_context(&nodes, &stack, located(&raw, &e, event_position as usize + bom))
            })?;
            if eof {
                break;
            }
        }
        if !stack.is_empty() {
            return Err("The XML file may be cut off (it ends before its last closing tag); export it again and use the new file".into());
        }
        let root = nodes
.first()
.ok_or_else(|| located(&raw, "Empty XML document", raw.len()))?;
        let _ = root;
        Ok(Self { raw, nodes, source_namespace: None, unlisted: Default::default() })
    }
    /// Records an element the XML import keeps without reading.
    pub(crate) fn note_unlisted(&self, path: String, compat_schema: bool, populated: bool) {
        if let Ok(mut list) = self.unlisted.lock() {
            list.push(Unlisted { path, compat_schema, populated });
        }
    }
    /// The elements recorded by `note_unlisted`, in the order met.
    pub(crate) fn unlisted(&self) -> Vec<Unlisted> {
        self.unlisted.lock().map(|list| list.clone()).unwrap_or_default()
    }
    /// Whether an element holds text or child elements (not nil, not empty).
    pub(crate) fn holds_value(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        !n.nil && (!n.children.is_empty() || !n.text.trim().is_empty())
    }
    pub fn original_bytes(&self) -> &[u8] {
        &self.raw
    }
    fn children(&self, parent: usize, name: &str) -> Vec<usize> {
        self.nodes[parent]
.children
.iter()
.copied()
.filter(|i| self.nodes[*i].namespace == COMPAT_NAMESPACE && self.nodes[*i].name == name)
.collect()
    }
    /// Scalar leaves of one element, first occurrence of each name. Elements with children
    /// (nested records such as UDF or code values) are not leaves and are left out.
    fn leaves(&self, parent: usize) -> BTreeMap<String, Option<String>> {
        let mut out = BTreeMap::new();
        for &child in &self.nodes[parent].children {
            let n = &self.nodes[child];
            if n.namespace != COMPAT_NAMESPACE || !n.children.is_empty() {
                continue;
            }
            let value = (!n.nil && !n.text.trim().is_empty()).then(|| n.text.clone());
            out.entry(n.name.clone()).or_insert(value);
        }
        out
    }
    /// Every Project, every record directly inside a Project and every top-level record
    /// (Resource, Calendar and so on), each with its scalar leaves. Read-only.
    pub fn records(&self) -> Vec<XmlRecord> {
        let mut out = Vec::new();
        for &top in &self.nodes[0].children {
            let n = &self.nodes[top];
            if n.namespace != COMPAT_NAMESPACE || n.children.is_empty() {
                continue;
            }
            if n.name != "Project" {
                out.push(XmlRecord { element: n.name.clone(), project: None, leaves: self.leaves(top) });
                continue;
            }
            let leaves = self.leaves(top);
            let project = leaves.get("Id").cloned().flatten();
            for &inner in &n.children {
                let m = &self.nodes[inner];
                if m.namespace == COMPAT_NAMESPACE && !m.children.is_empty() {
                    out.push(XmlRecord { element: m.name.clone(), project: project.clone(), leaves: self.leaves(inner) });
                }
            }
            out.push(XmlRecord { element: "Project".into(), project, leaves });
        }
        out
    }
    fn scalar(&self, parent: usize, name: &str) -> Result<String, String> {
        let matches = self.children(parent, name);
        if matches.len() != 1 {
            let at = matches.get(1).copied().unwrap_or(parent);
            return Err(self.diagnostic(
                parent,
                &format!("{} requires exactly one {name}", self.nodes[parent].name),
                at,
));
        }
        let n = &self.nodes[matches[0]];
        if !n.children.is_empty() || n.attributes != 0 || n.text.trim().is_empty() {
            return Err(self.diagnostic(
                parent,
                &format!(
                    "{name} must be nonempty scalar text without attributes (nil is unsupported)"
),
                matches[0],
));
        }
        Ok(n.text.clone())
    }
    fn diagnostic(&self, node: usize, message: &str, at: usize) -> String {
        let mut context = Vec::new();
        for (label, kind) in [("Project", "Project"), ("Activity", "Activity")] {
            let ancestor = if self.nodes[node].name == kind {
                Some(node)
            } else {
                self.nodes
.iter()
.position(|n| n.name == kind && n.children.contains(&node))
            };
            if let Some(parent) = ancestor {
                let ids = self.children(parent, "Id");
                if ids.len() == 1 {
                    let id = &self.nodes[ids[0]];
                    if id.children.is_empty() && id.attributes == 0 && !id.text.trim().is_empty() {
                        context.push(format!("{label} Id={:?}", id.text));
                    }
                }
            }
        }
        let suffix = if context.is_empty() {
            String::new()
        } else {
            format!(" [{}]", context.join(", "))
        };
        format!("{}{suffix}", located(&self.raw, message, self.nodes[at].start))
    }
    // ---- read access for the semantic profile (xml_import / xml_export) ----
    pub(crate) fn kids(&self, i: usize) -> &[usize] {
        &self.nodes[i].children
    }
    /// Local name of an element in the namespace; a foreign element has none.
    pub(crate) fn compat_name(&self, i: usize) -> Option<&str> {
        (self.nodes[i].namespace == COMPAT_NAMESPACE).then_some(self.nodes[i].name.as_str())
    }
    pub(crate) fn namespace_of(&self, i: usize) -> &str {
        &self.nodes[i].namespace
    }
    pub(crate) fn local_name(&self, i: usize) -> &str {
        &self.nodes[i].name
    }
    pub(crate) fn start_of(&self, i: usize) -> usize {
        self.nodes[i].start
    }
    /// The element's whole byte range in `original_bytes`, from `<` of its start tag to just past its end tag.
    pub(crate) fn span_of(&self, i: usize) -> (usize, usize) {
        (self.nodes[i].start, self.nodes[i].end)
    }
    pub(crate) fn is_nil(&self, i: usize) -> bool {
        self.nodes[i].nil
    }
    /// An element with no children whose only attribute, if any, is `xsi:nil`.
    pub(crate) fn plain_leaf(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        n.children.is_empty() && n.attributes == usize::from(n.nil)
    }
    /// Decoded text, exactly as written (no trimming).
    pub(crate) fn text_of(&self, i: usize) -> &str {
        &self.nodes[i].text
    }
    /// Byte range of the content of a plain leaf element, and whether it is written as CDATA.
    pub(crate) fn content_span(&self, i: usize) -> Result<(usize, usize, bool), String> {
        let n = &self.nodes[i];
        if !self.plain_leaf(i) || n.nil {
            return Err(located(&self.raw, &format!("{} is not a plain text element", n.name), n.start));
        }
        let raw = &self.raw;
        let mut at = n.start;
        while at < raw.len() && raw[at] != b'>' {
            at += 1;
        }
        let begin = at + 1;
        let mut pos = begin;
        let mut cdata = false;
        while pos < raw.len() {
            if raw[pos..].starts_with(b"<![CDATA[") {
                cdata = true;
                match raw[pos..].windows(3).position(|w| w == b"]]>") {
                    Some(k) => pos += k + 3,
                    None => break,
                }
            } else if raw[pos..].starts_with(b"<!--") {
                match raw[pos..].windows(3).position(|w| w == b"-->") {
                    Some(k) => pos += k + 3,
                    None => break,
                }
            } else if raw[pos..].starts_with(b"</") {
                return Ok((begin, pos, cdata));
            } else {
                pos += 1;
            }
        }
        Err(located(&self.raw, "Element end not found", n.start))
    }
    pub fn inspect(&self) -> XmlInspection {
        let mut counts = BTreeMap::new();
        for n in &self.nodes {
            *counts
.entry(format!("{{{}}}{}", n.namespace, n.name))
.or_insert(0) += 1;
        }
        let projects = self.children(0, "Project");
        let mut projected = BTreeSet::from([0]);
        let mut activities = 0;
        for p in &projects {
            projected.insert(*p);
            for name in ["Id", "ObjectId"] {
                projected.extend(self.children(*p, name));
            }
            for a in self.children(*p, "Activity") {
                activities += 1;
                projected.insert(a);
                for name in ["Id", "ObjectId", "ProjectObjectId"]
.into_iter()
.chain(XML_RESULT_FIELDS.iter().copied())
                {
                    projected.extend(self.children(a, name));
                }
            }
        }
        let unprojected_elements = self
.nodes
.iter()
.enumerate()
.filter(|(i, _)| !projected.contains(i))
.map(|(_, n)| format!("{{{}}}{}", n.namespace, n.name))
.collect::<BTreeSet<_>>()
.into_iter()
.collect();
        XmlInspection {
            sha256: sha256(&self.raw),
            bytes: self.raw.len(),
            namespace: self.source_namespace.clone().unwrap_or_else(|| COMPAT_NAMESPACE.into()),
            element_counts: counts,
            projects: projects.len(),
            activities,
            unprojected_elements,
            projection_fields: XML_RESULT_FIELDS.iter().map(|s| s.to_string()).collect(),
            warning: WARNING.into(),
        }
    }
    pub fn activity_results(
        &self,
        input: &[u8],
        settings: &[u8],
        compat_build: &str,
) -> Result<RunOutput, String> {
        if compat_build.trim().is_empty() {
            return Err("Exact source build is required".into());
        }
        if !self.nodes[0].text.trim().is_empty() {
            return Err(self.diagnostic(0, "Unexpected text in APIBusinessObjects", 0));
        }
        let mut project_ids = BTreeSet::new();
        let mut project_objects = BTreeSet::new();
        let mut keys = BTreeSet::new();
        let mut activity_objects = BTreeSet::new();
        let mut activities = vec![];
        for p in self.children(0, "Project") {
            if self.nodes[p].attributes != 0 || !self.nodes[p].text.trim().is_empty() {
                return Err(self.diagnostic(
                    p,
                    "Unsupported Project attributes or mixed content",
                    p,
));
            }
            let project = self.scalar(p, "Id")?;
            let object = self.scalar(p, "ObjectId")?;
            if !project_ids.insert(project.clone()) || !project_objects.insert(object.clone()) {
                return Err(self.diagnostic(p, "Duplicate project identity", p));
            }
            for a in self.children(p, "Activity") {
                if self.nodes[a].attributes != 0 || !self.nodes[a].text.trim().is_empty() {
                    return Err(self.diagnostic(
                        a,
                        "Unsupported Activity attributes or mixed content",
                        a,
));
                }
                if self.scalar(a, "ProjectObjectId")? != object {
                    return Err(self.diagnostic(
                        a,
                        "Activity ProjectObjectId differs from containing Project",
                        a,
));
                }
                let key = ActivityKey {
                    project: project.clone(),
                    activity: self.scalar(a, "Id")?,
                };
                if !keys.insert(key.clone())
                    || !activity_objects.insert(self.scalar(a, "ObjectId")?)
                {
                    return Err(self.diagnostic(a, "Duplicate activity identity", a));
                }
                let values = XML_RESULT_FIELDS
.iter()
.map(|name| Ok((name.to_string(), self.scalar(a, name)?)))
.collect::<Result<_, String>>()?;
                activities.push(ActivityResult { key, values });
            }
        }
        if activities.is_empty() {
            return Err(self.diagnostic(0, "No direct Project/Activity records to project", 0));
        }
        Ok(RunOutput {
            schema_version: 1,
            producer: Producer::CompatExport,
            version: compat_build.into(),
            calculation: Calculation::ExternalExport,
            input_sha256: sha256(input),
            settings_sha256: sha256(settings),
            source_sha256: Some(sha256(&self.raw)),
            activities,
        })
    }
}
