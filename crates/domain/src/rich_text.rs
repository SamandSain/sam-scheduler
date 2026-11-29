//! Rich text for notebook and description fields: a small, safe HTML subset.
//!
//! The 22.12 release's HTML editor stores formatted text, links, tables and images as HTML
//! (a retained XER holds memos as `<HTML><BODY>...</BODY></HTML>`). SAM keeps the
//! same idea with a strict allow-list: `sanitize` parses any input, keeps only the
//! tags and attributes below and writes one canonical form, so what is stored,
//! copied, exported and shown never carries script, event handlers, styles, forms,
//! frames or unsafe link and image sources. The result is idempotent:
//! `sanitize(sanitize(x)) == sanitize(x)`.
//!
//! Allowed: p, br, strong (b), em (i), u, h1..h3, ul, ol, li, a (href http, https,
//! mailto), table, tr, td, th (colspan, rowspan), img (src http, https or an inline
//! png, jpeg, gif or webp; alt, width, height). Other tags are unwrapped (their text
//! stays); script, style, frames, objects, svg and similar are dropped with their
//! contents. Nothing here fetches anything.
//!
//! Source of the mapping: The 22.12 release help "Using the HTML Editor" and the
//! retained XER memo wrapper; the editor's exact output (fonts, colours, alignment)
//! is not mapped, so those formats are dropped (behaviour).

pub const MAX_HTML_BYTES: usize = 65_536;
const MAX_INPUT_BYTES: usize = MAX_HTML_BYTES * 4;
const MAX_DEPTH: usize = 24;
const MAX_NODES: usize = 4_000;
const MAX_URL: usize = 2_048;
const MAX_ALT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    P,
    Br,
    Strong,
    Em,
    U,
    H1,
    H2,
    H3,
    Ul,
    Ol,
    Li,
    A,
    Table,
    Tr,
    Td,
    Th,
    Img,
}

impl Tag {
    pub fn name(self) -> &'static str {
        match self {
            Tag::P => "p",
            Tag::Br => "br",
            Tag::Strong => "strong",
            Tag::Em => "em",
            Tag::U => "u",
            Tag::H1 => "h1",
            Tag::H2 => "h2",
            Tag::H3 => "h3",
            Tag::Ul => "ul",
            Tag::Ol => "ol",
            Tag::Li => "li",
            Tag::A => "a",
            Tag::Table => "table",
            Tag::Tr => "tr",
            Tag::Td => "td",
            Tag::Th => "th",
            Tag::Img => "img",
        }
    }
    fn void(self) -> bool {
        matches!(self, Tag::Br | Tag::Img)
    }
    fn block(self) -> bool {
        matches!(self, Tag::P | Tag::H1 | Tag::H2 | Tag::H3 | Tag::Ul | Tag::Ol | Tag::Li | Tag::Table)
    }
    fn inline(self) -> bool {
        matches!(self, Tag::Br | Tag::Strong | Tag::Em | Tag::U | Tag::A | Tag::Img)
    }
    fn from_name(name: &str) -> Option<Tag> {
        Some(match name {
            "p" | "div" => Tag::P,
            "br" => Tag::Br,
            "strong" | "b" => Tag::Strong,
            "em" | "i" => Tag::Em,
            "u" => Tag::U,
            "h1" => Tag::H1,
            "h2" => Tag::H2,
            "h3" => Tag::H3,
            "ul" => Tag::Ul,
            "ol" => Tag::Ol,
            "li" => Tag::Li,
            "a" => Tag::A,
            "table" => Tag::Table,
            "tr" => Tag::Tr,
            "td" => Tag::Td,
            "th" => Tag::Th,
            "img" => Tag::Img,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Text(String),
    Element(Element),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub tag: Tag,
    /// Clean attributes in a fixed order per tag.
    pub attrs: Vec<(&'static str, String)>,
    pub children: Vec<Node>,
}

impl Element {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| *k == name).map(|(_, v)| v.as_str())
    }
}

/// Tags whose contents are dropped with them.
const DROPPED: &[&str] = &[
    "script", "style", "iframe", "frame", "frameset", "object", "embed", "noscript", "template", "head", "title",
    "svg", "math", "textarea", "select", "applet", "audio", "video", "canvas", "xml",
];

enum Token {
    Text(String),
    Open { name: String, attrs: Vec<(String, String)>, self_closing: bool },
    Close(String),
}

fn decode(raw: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == '&' {
            if let Some(end) = raw[i + 1..].iter().take(12).position(|&c| c == ';') {
                let name: String = raw[i + 1..i + 1 + end].iter().collect();
                let decoded = match name.as_str() {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    "nbsp" => Some('\u{a0}'),
                    _ => name.strip_prefix('#').and_then(|n| {
                        let code = match n.strip_prefix(['x', 'X']) {
                            Some(hex) => u32::from_str_radix(hex, 16).ok(),
                            None => n.parse::<u32>().ok(),
                        };
                        code.map(|c| char::from_u32(c).unwrap_or('\u{fffd}'))
                    }),
                };
                if let Some(c) = decoded {
                    if !c.is_control() || matches!(c, '\t' | '\n' | '\r') {
                        out.push(c);
                    }
                    i += end + 2;
                    continue;
                }
            }
        }
        if !raw[i].is_control() || matches!(raw[i], '\t' | '\n' | '\r' | '\u{c}') {
            out.push(raw[i]);
        }
        i += 1;
    }
    out
}

fn tokenize(input: &str) -> Vec<Token> {
    let c: Vec<char> = input.chars().collect();
    let n = c.len();
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut text_start = 0;
    let flush = |tokens: &mut Vec<Token>, from: usize, to: usize| {
        if to > from {
            tokens.push(Token::Text(decode(&c[from..to])));
        }
    };
    while i < n {
        if c[i] != '<' {
            i += 1;
            continue;
        }
        let next = c.get(i + 1).copied().unwrap_or(' ');
        if c[i..].starts_with(&['<', '!', '-', '-']) {
            flush(&mut tokens, text_start, i);
            i = match (i + 4..n.saturating_sub(2)).find(|&k| c[k] == '-' && c[k + 1] == '-' && c[k + 2] == '>') {
                Some(k) => k + 3,
                None => n,
            };
            text_start = i;
        } else if next == '!' || next == '?' {
            flush(&mut tokens, text_start, i);
            i = c[i..].iter().position(|&x| x == '>').map_or(n, |p| i + p + 1);
            text_start = i;
        } else if next.is_ascii_alphabetic() || (next == '/' && c.get(i + 2).is_some_and(|x| x.is_ascii_alphabetic())) {
            flush(&mut tokens, text_start, i);
            let closing = next == '/';
            let mut j = i + if closing { 2 } else { 1 };
            let name_start = j;
            while j < n && (c[j].is_ascii_alphanumeric() || c[j] == '-' || c[j] == ':') {
                j += 1;
            }
            let name: String = c[name_start..j].iter().collect::<String>().to_ascii_lowercase();
            let mut attrs = Vec::new();
            let mut self_closing = false;
            let mut ended = false;
            while j < n {
                while j < n && (c[j].is_whitespace()) {
                    j += 1;
                }
                if j >= n {
                    break;
                }
                if c[j] == '>' {
                    j += 1;
                    ended = true;
                    break;
                }
                if c[j] == '/' {
                    self_closing = true;
                    j += 1;
                    continue;
                }
                let key_start = j;
                while j < n && !c[j].is_whitespace() && !matches!(c[j], '=' | '>' | '/') {
                    j += 1;
                }
                let key: String = c[key_start..j].iter().collect::<String>().to_ascii_lowercase();
                while j < n && c[j].is_whitespace() {
                    j += 1;
                }
                let mut value = String::new();
                if j < n && c[j] == '=' {
                    j += 1;
                    while j < n && c[j].is_whitespace() {
                        j += 1;
                    }
                    if j < n && (c[j] == '"' || c[j] == '\'') {
                        let q = c[j];
                        j += 1;
                        let vs = j;
                        while j < n && c[j] != q {
                            j += 1;
                        }
                        value = decode(&c[vs..j]);
                        j = (j + 1).min(n);
                    } else {
                        let vs = j;
                        while j < n && !c[j].is_whitespace() && c[j] != '>' {
                            j += 1;
                        }
                        value = decode(&c[vs..j]);
                    }
                }
                if !key.is_empty() {
                    attrs.push((key, value));
                }
            }
            if ended {
                tokens.push(if closing { Token::Close(name) } else { Token::Open { name, attrs, self_closing } });
            }
            i = j;
            text_start = i;
        } else {
            i += 1;
        }
    }
    flush(&mut tokens, text_start, n);
    tokens
}

/// An allowed absolute link: http, https or mailto, with no spaces or control characters.
fn safe_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    if url.is_empty() || url.len() > MAX_URL || url.chars().any(|c| c <= ' ' || c == '\u{7f}' || c == '\\') {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|p| lower.starts_with(p) && lower.len() > p.len()).then(|| url.to_owned())
}

fn safe_image_src(raw: &str) -> Option<String> {
    let src = raw.trim();
    let lower = src.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return safe_url(src);
    }
    for kind in ["png", "jpeg", "gif", "webp"] {
        let head = format!("data:image/{kind};base64,");
        if lower.starts_with(&head) {
            let body = &src[head.len()..];
            let ok = !body.is_empty() && body.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='));
            return ok.then(|| src.to_owned());
        }
    }
    None
}

fn number(raw: &str, min: u32, max: u32) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() || t.len() > 5 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v: u32 = t.parse().ok()?;
    (min..=max).contains(&v).then(|| v.to_string())
}

fn clean_alt(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(MAX_ALT).collect()
}

/// The element a start tag becomes, or None when the tag is not kept.
fn element_for(name: &str, attrs: &[(String, String)]) -> Option<Element> {
    let tag = Tag::from_name(name)?;
    let get = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
    let mut clean = Vec::new();
    match tag {
        Tag::A => clean.push(("href", safe_url(get("href")?)?)),
        Tag::Img => {
            clean.push(("src", safe_image_src(get("src")?)?));
            if let Some(alt) = get("alt").map(clean_alt).filter(|a| !a.is_empty()) {
                clean.push(("alt", alt));
            }
            for k in ["width", "height"] {
                if let Some(v) = get(k).and_then(|v| number(v, 1, 4000)) {
                    clean.push((if k == "width" { "width" } else { "height" }, v));
                }
            }
        }
        Tag::Td | Tag::Th => {
            for k in ["colspan", "rowspan"] {
                if let Some(v) = get(k).and_then(|v| number(v, 2, 100)) {
                    clean.push((if k == "colspan" { "colspan" } else { "rowspan" }, v));
                }
            }
        }
        _ => {}
    }
    Some(Element { tag, attrs: clean, children: Vec::new() })
}

struct Builder {
    stack: Vec<Element>,
    root: Vec<Node>,
    nodes: usize,
}

impl Builder {
    fn push_node(&mut self, node: Node) -> Result<(), String> {
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err("Formatted text has too many elements".into());
        }
        match self.stack.last_mut() {
            Some(top) => top.children.push(node),
            None => self.root.push(node),
        }
        Ok(())
    }
    fn pop(&mut self) {
        if let Some(done) = self.stack.pop() {
            match self.stack.last_mut() {
                Some(top) => top.children.push(Node::Element(done)),
                None => self.root.push(Node::Element(done)),
            }
        }
    }
    fn top_is(&self, tags: &[Tag]) -> bool {
        self.stack.last().is_some_and(|e| tags.contains(&e.tag))
    }
    fn open(&mut self, el: Element) -> Result<(), String> {
        let tag = el.tag;
        if tag.block() {
            while self.top_is(&[Tag::P]) {
                self.pop();
            }
        }
        match tag {
            Tag::Li => {
                if self.top_is(&[Tag::Li]) {
                    self.pop();
                }
            }
            Tag::Td | Tag::Th => {
                if self.top_is(&[Tag::Td, Tag::Th]) {
                    self.pop();
                }
            }
            Tag::Tr => {
                while self.top_is(&[Tag::Td, Tag::Th, Tag::Tr]) {
                    self.pop();
                }
            }
            _ => {}
        }
        if tag.void() {
            return self.push_node(Node::Element(el));
        }
        if self.stack.len() >= MAX_DEPTH {
            return Err("Formatted text is nested too deeply".into());
        }
        self.nodes += 1;
        if self.nodes > MAX_NODES {
            return Err("Formatted text has too many elements".into());
        }
        self.stack.push(el);
        Ok(())
    }
    fn close(&mut self, tag: Tag) {
        if let Some(pos) = self.stack.iter().rposition(|e| e.tag == tag) {
            while self.stack.len() > pos {
                self.pop();
            }
        }
    }
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

fn is_blank(node: &Node) -> bool {
    matches!(node, Node::Text(t) if t.chars().all(|c| c == ' '))
}

fn is_inline(node: &Node) -> bool {
    match node {
        Node::Text(_) => true,
        Node::Element(e) => e.tag.inline(),
    }
}

/// Merge text, collapse white space, drop blanks where they have no meaning, and
/// give root-level inline runs a paragraph.
fn normalize(children: Vec<Node>, parent: Option<Tag>) -> Vec<Node> {
    let structural = matches!(parent, None | Some(Tag::Table | Tag::Tr | Tag::Ul | Tag::Ol));
    let mut merged: Vec<Node> = Vec::new();
    for node in children {
        match node {
            Node::Text(t) => match merged.last_mut() {
                Some(Node::Text(prev)) => prev.push_str(&t),
                _ => merged.push(Node::Text(t)),
            },
            Node::Element(mut e) => {
                e.children = normalize(std::mem::take(&mut e.children), Some(e.tag));
                merged.push(Node::Element(e));
            }
        }
    }
    let mut cleaned = Vec::new();
    for node in merged {
        match node {
            Node::Text(t) => {
                let c = collapse(&t);
                if !c.is_empty() {
                    cleaned.push(Node::Text(c));
                }
            }
            e => cleaned.push(e),
        }
    }
    if parent.is_none() {
        let mut out = Vec::new();
        let mut run: Vec<Node> = Vec::new();
        let finish = |run: &mut Vec<Node>, out: &mut Vec<Node>| {
            if !run.is_empty() && !run.iter().all(is_blank) {
                out.push(Node::Element(Element { tag: Tag::P, attrs: Vec::new(), children: std::mem::take(run) }));
            }
            run.clear();
        };
        for node in cleaned {
            if is_inline(&node) {
                run.push(node);
            } else {
                finish(&mut run, &mut out);
                out.push(node);
            }
        }
        finish(&mut run, &mut out);
        return out;
    }
    if structural {
        cleaned.retain(|n| !is_blank(n));
    }
    cleaned
}

/// Parse into the allowed tree. Errors: input over 256 KiB, too deep or too many elements.
pub fn parse(input: &str) -> Result<Vec<Node>, String> {
    if input.len() > MAX_INPUT_BYTES {
        return Err("Formatted text is too large".into());
    }
    let mut b = Builder { stack: Vec::new(), root: Vec::new(), nodes: 0 };
    let mut skipping: Option<(String, usize)> = None;
    for token in tokenize(input) {
        if let Some((name, depth)) = skipping.as_mut() {
            match &token {
                Token::Open { name: n, self_closing: false, .. } if n == name => *depth += 1,
                Token::Close(n) if n == name => {
                    *depth -= 1;
                    if *depth == 0 {
                        skipping = None;
                    }
                }
                _ => {}
            }
            continue;
        }
        match token {
            Token::Text(t) => b.push_node(Node::Text(t))?,
            Token::Open { name, attrs, self_closing } => {
                if DROPPED.contains(&name.as_str()) {
                    if !self_closing {
                        skipping = Some((name, 1));
                    }
                } else if let Some(el) = element_for(&name, &attrs) {
                    b.open(el)?;
                }
            }
            Token::Close(name) => {
                if let Some(tag) = Tag::from_name(&name) {
                    if !tag.void() {
                        b.close(tag);
                    }
                }
            }
        }
    }
    while !b.stack.is_empty() {
        b.pop();
    }
    Ok(normalize(b.root, None))
}

fn escape_text(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            c => out.push(c),
        }
    }
}

fn escape_attr(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

pub fn serialize(nodes: &[Node]) -> String {
    let mut out = String::new();
    write_nodes(nodes, &mut out);
    out
}

fn write_nodes(nodes: &[Node], out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => escape_text(t, out),
            Node::Element(e) => {
                out.push('<');
                out.push_str(e.tag.name());
                for (k, v) in &e.attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    escape_attr(v, out);
                    out.push('"');
                }
                out.push('>');
                if !e.tag.void() {
                    write_nodes(&e.children, out);
                    out.push_str("</");
                    out.push_str(e.tag.name());
                    out.push('>');
                }
            }
        }
    }
}

/// The canonical safe HTML for any input, or the plain reason it is refused.
pub fn sanitize(input: &str) -> Result<String, String> {
    let html = serialize(&parse(input)?);
    if html.len() > MAX_HTML_BYTES {
        return Err(format!("Formatted text exceeds {MAX_HTML_BYTES} bytes after cleaning"));
    }
    Ok(html)
}

/// True when the text is already exactly what `sanitize` would write.
pub fn is_canonical(html: &str) -> bool {
    sanitize(html).is_ok_and(|clean| clean == html)
}

fn newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn plain_nodes(nodes: &[Node], out: &mut String, ordered: &mut Vec<Option<u32>>) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(&t.replace('\u{a0}', " ")),
            Node::Element(e) => match e.tag {
                Tag::Br => out.push('\n'),
                Tag::Img => {
                    let alt = e.attr("alt").unwrap_or("");
                    out.push_str(&if alt.is_empty() { "[image]".to_owned() } else { format!("[image: {alt}]") });
                }
                Tag::A => {
                    let start = out.len();
                    plain_nodes(&e.children, out, ordered);
                    let url = e.attr("href").unwrap_or("");
                    if out[start..].trim() != url {
                        out.push_str(&format!(" ({url})"));
                    }
                }
                Tag::Ul | Tag::Ol => {
                    newline(out);
                    ordered.push(if e.tag == Tag::Ol { Some(0) } else { None });
                    plain_nodes(&e.children, out, ordered);
                    ordered.pop();
                    newline(out);
                }
                Tag::Li => {
                    newline(out);
                    out.push_str(&"  ".repeat(ordered.len().saturating_sub(1)));
                    match ordered.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            out.push_str(&format!("{n}. "));
                        }
                        _ => out.push_str("- "),
                    }
                    plain_nodes(&e.children, out, ordered);
                }
                Tag::Tr => {
                    newline(out);
                    for (i, cell) in e.children.iter().enumerate() {
                        if i > 0 {
                            out.push('\t');
                        }
                        if let Node::Element(c) = cell {
                            plain_nodes(&c.children, out, ordered);
                        }
                    }
                    newline(out);
                }
                Tag::Td | Tag::Th => plain_nodes(&e.children, out, ordered),
                Tag::P | Tag::H1 | Tag::H2 | Tag::H3 | Tag::Table => {
                    newline(out);
                    plain_nodes(&e.children, out, ordered);
                    newline(out);
                }
                Tag::Strong | Tag::Em | Tag::U => plain_nodes(&e.children, out, ordered),
            },
        }
    }
}

/// A plain-text view: line breaks for blocks and `<br>`, "- " or "1. " for list items,
/// tab-separated table cells, link addresses in brackets and `[image: alt]` for images.
/// Safe to store in a plain note field and to compare, search and report on.
pub fn to_plain(html: &str) -> String {
    let nodes = parse(html).unwrap_or_default();
    let mut out = String::new();
    plain_nodes(&nodes, &mut out, &mut Vec::new());
    out.trim_end_matches('\n').to_owned()
}

/// Plain text as one paragraph: line breaks become `<br>`, runs of spaces and tabs
/// are kept with `&nbsp;`. The result is canonical.
pub fn from_plain(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.is_empty() {
        return String::new();
    }
    let mut out = String::from("<p>");
    for (i, line) in normalized.split('\n').enumerate() {
        if i > 0 {
            out.push_str("<br>");
        }
        let mut previous_space = true;
        for c in line.chars() {
            match c {
                ' ' if previous_space => out.push_str("&nbsp;"),
                ' ' => {
                    out.push(' ');
                    previous_space = true;
                    continue;
                }
                '\t' => out.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                c if c.is_control() => {}
                c => out.push(c),
            }
            previous_space = matches!(c, '\t');
        }
    }
    out.push_str("</p>");
    out
}

/// The wrapper the standard behaviour writes around every memo in an XER file.
pub fn to_compat_memo(html: &str) -> String {
    format!("<HTML><BODY>{html}</BODY></HTML>")
}

/// A memo value as safe HTML. A value with no markup at all is plain text.
pub fn from_compat_memo(raw: &str) -> Result<String, String> {
    if tokenize(raw).iter().any(|t| matches!(t, Token::Open { .. } | Token::Close(_))) {
        sanitize(raw)
    } else {
        sanitize(&from_plain(&decode(&raw.chars().collect::<Vec<_>>())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_events_styles_and_unsafe_urls_are_removed() {
        let dirty = "<p onclick=\"x()\" style=\"color:red\">Hi <script>alert(1)</script><b>there</b></p>\
            <a href=\"javascript:alert(1)\">bad</a><a href=\" JaVaScRiPt:x\">bad2</a><a href=\"https://example.com/a?b=1&c=2\">ok</a>\
            <img src=\"javascript:x\" alt=\"no\"><img src=\"data:image/svg+xml;base64,AAAA\"><iframe src=\"https://x\">frame</iframe><style>p{}</style>";
        let clean = sanitize(dirty).unwrap();
        assert_eq!(
            clean,
            "<p>Hi <strong>there</strong></p><p>badbad2<a href=\"https://example.com/a?b=1&amp;c=2\">ok</a></p>"
);
        for banned in ["script", "onclick", "style", "javascript", "iframe", "svg"] {
            assert!(!clean.to_ascii_lowercase().contains(banned), "{banned} survived");
        }
    }

    #[test]
    fn allowed_formatting_links_tables_and_images_are_kept() {
        let html = "<h1>T</h1><p><b>bold</b> <i>it</i> <u>un</u> <a href=\"mailto:a@b.co\">mail</a></p>\
            <ul><li>one</li><li>two</li></ul><ol><li>a</li></ol>\
            <table><tr><th colspan=\"2\">H</th></tr><tr><td>1</td><td rowspan=\"3\">2</td></tr></table>\
            <p><img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"pic\" width=\"40\" height=\"30\" onerror=\"x\"></p>";
        let clean = sanitize(html).unwrap();
        assert!(clean.contains("<th colspan=\"2\">H</th>"));
        assert!(clean.contains("<td rowspan=\"3\">2</td>"));
        assert!(clean.contains("<img src=\"data:image/png;base64,iVBORw0KGgo=\" alt=\"pic\" width=\"40\" height=\"30\">"));
        assert!(clean.contains("<strong>bold</strong> <em>it</em> <u>un</u>"));
        assert!(!clean.contains("onerror"));
    }

    #[test]
    fn sanitizing_twice_changes_nothing() {
        for input in [
            "<HTML><HEAD><TITLE>x</TITLE></HEAD><BODY>plain <B>b<I>i</B> tail</I></BODY></HTML>",
            "text only & more < than > this",
            "<p>a<p>b<ul><li>x<li>y</ul>tail<table><tr><td>a<td>b<tr><td>c</table>",
            "<div><div>deep &amp; &#65; &#x42; &nbsp;&nbsp;x</div></div><br><br>",
            "<!-- c --><p>one</p>   <p>two</p>\n\n<span>loose</span>",
            "<a href=\"http://x.test\"><b><p>odd nesting</p></b></a>",
        ] {
            let once = sanitize(input).unwrap();
            assert_eq!(sanitize(&once).unwrap(), once, "not idempotent for {input}");
            assert!(is_canonical(&once));
        }
    }

    #[test]
    fn compat_memo_wrapper_and_plain_memos_round_trip() {
        let html = sanitize("<p>Line one<br>Line two</p>").unwrap();
        let memo = to_compat_memo(&html);
        assert_eq!(memo, "<HTML><BODY><p>Line one<br>Line two</p></BODY></HTML>");
        assert_eq!(from_compat_memo(&memo).unwrap(), html);
        assert_eq!(from_compat_memo("<HTML><BODY></BODY></HTML>").unwrap(), "");
        assert_eq!(from_compat_memo("Note").unwrap(), "<p>Note</p>");
        assert_eq!(from_compat_memo("a & b").unwrap(), "<p>a &amp; b</p>");
    }

    #[test]
    fn plain_view_and_plain_import() {
        let html = sanitize(
            "<h2>Head</h2><p>Para <a href=\"https://e.test\">site</a> <img src=\"https://e.test/i.png\" alt=\"logo\"></p>\
             <ul><li>one</li><li>two</li></ul><table><tr><td>a</td><td>b</td></tr></table>",
)
.unwrap();
        assert_eq!(to_plain(&html), "Head\nPara site (https://e.test) [image: logo]\n- one\n- two\na\tb");
        let text = "first line\n\n  indented & <tag>\nlast";
        assert_eq!(to_plain(&from_plain(text)), text);
        assert!(is_canonical(&from_plain(text)));
        assert_eq!(from_plain(""), "");
    }

    #[test]
    fn limits_refuse_with_plain_reasons() {
        let deep = "<ul>".repeat(40);
        assert!(sanitize(&deep).unwrap_err().contains("nested too deeply"));
        let many = "<b>x</b>".repeat(MAX_NODES);
        assert!(sanitize(&many).unwrap_err().contains("too many elements"));
        let big = format!("<p>{}</p>", "x".repeat(MAX_HTML_BYTES));
        assert!(sanitize(&big).unwrap_err().contains("exceeds"));
        assert!(sanitize(&"y".repeat(MAX_INPUT_BYTES + 1)).unwrap_err().contains("too large"));
    }

    #[test]
    fn broken_markup_never_panics() {
        for input in ["<", "<p", "<p a=\"", "<a href=", "</", "<!--", "<!x", "&#", "&#99999999;", "&;", "<p>&", "<\u{0}>"] {
            let clean = sanitize(input).unwrap();
            assert_eq!(sanitize(&clean).unwrap(), clean);
        }
    }
}
