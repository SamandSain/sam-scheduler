//! Internal storage projection for active and original XER attachments.
//! Public project JSON stays self-contained. Stores may hold the same bytes
//! once by digest and use JSON null at the attachment's byte position.
use crate::{
    sha256,
    workspace::{MAX_XER_SOURCE_BYTES, ProjectDocument, XerSource},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::ops::Range;

#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    document: Option<Document<'a>>,
}

#[derive(Deserialize)]
struct Document<'a> {
    #[serde(borrow)]
    source_xer: Option<Attachment<'a>>,
    #[serde(borrow)]
    original_source_xer: Option<Attachment<'a>>,
}

#[derive(Deserialize)]
struct Attachment<'a> {
    sha256: &'a str,
    encoding: &'a str,
    #[serde(borrow)]
    bytes: &'a RawValue,
}

/// A borrowed view of the two top-level source roles. Raw JSON offsets allow
/// storage to restore the exact serialized revision without reordering fields
/// or reserializing unfamiliar project records.
pub struct Slots<'a> {
    payload: &'a str,
    attachments: [Option<Attachment<'a>>; 2],
}

impl<'a> Slots<'a> {
    pub fn inspect(payload: &'a str) -> Result<Self, String> {
        let envelope: Envelope<'_> = serde_json::from_str(payload).map_err(|e| e.to_string())?;
        let attachments = envelope.document.map_or([None, None], |doc| [doc.source_xer, doc.original_source_xer]);
        Ok(Self { payload, attachments })
    }

    pub fn detached_digests(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.attachments.iter().flatten().filter(|a| a.bytes.get() == "null").map(|a| a.sha256)
    }

    /// Prepare a canonical saved payload. The caller publishes each verified
    /// attachment and the returned revision together in its save transaction.
    pub fn detach(&self, document: &ProjectDocument) -> Result<String, String> {
        let mut changes = Vec::new();
        for (slot, source) in self.attachments.iter().zip(attachments(document)) {
            match (slot, source) {
                (Some(slot), Some(source)) if slot.sha256 == source.sha256
                    && slot.encoding == source.encoding && slot.bytes.get().starts_with('"') =>
                {
                    verify_encoding(slot.encoding)?;
                    verify(slot.sha256, &source.bytes)?;
                    changes.push((self.span(slot.bytes), "null".into()));
                }
                (None, None) => {}
                _ => return Err("Project payload has inconsistent XER attachment references".into()),
            }
        }
        Ok(self.replace(changes))
    }

    pub fn materialize<B: AsRef<[u8]>>(&self, mut read: impl FnMut(&str) -> Result<B, String>) -> Result<String, String> {
        let mut changes = Vec::new();
        for slot in self.attachments.iter().flatten().filter(|a| a.bytes.get() == "null") {
            verify_encoding(slot.encoding)?;
            let bytes = read(slot.sha256)?;
            verify(slot.sha256, bytes.as_ref())?;
            changes.push((self.span(slot.bytes), format!("\"{}\"", STANDARD.encode(bytes))));
        }
        Ok(self.replace(changes))
    }

    fn span(&self, value: &RawValue) -> Range<usize> {
        let text = value.get();
        let start = text.as_ptr() as usize - self.payload.as_ptr() as usize;
        start..start + text.len()
    }

    fn replace(&self, mut changes: Vec<(Range<usize>, String)>) -> String {
        changes.sort_unstable_by_key(|(span, _)| span.start);
        let capacity = changes.iter().fold(self.payload.len(), |len, (span, text)| len - span.len() + text.len());
        let mut result = String::with_capacity(capacity);
        let mut prior_end = 0;
        for (span, text) in changes {
            result.push_str(&self.payload[prior_end..span.start]);
            result.push_str(&text);
            prior_end = span.end;
        }
        result.push_str(&self.payload[prior_end..]);
        result
    }
}

pub fn attachments(document: &ProjectDocument) -> [Option<&XerSource>; 2] {
    [document.source_xer.as_ref(), document.original_source_xer.as_ref()]
}

fn verify(digest: &str, bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > MAX_XER_SOURCE_BYTES || sha256(bytes) != digest {
        return Err("Stored XER attachment failed its size or SHA-256 check".into());
    }
    Ok(())
}

/// The checks a save makes of the document's retained XER files (encoding name, size, SHA-256), so a preview can refuse
/// what the commit would refuse.
pub fn check_attachments(document: &ProjectDocument) -> Result<(), String> {
    for source in attachments(document).into_iter().flatten() {
        verify_encoding(&source.encoding)?;
        verify(&source.sha256, &source.bytes)?;
    }
    Ok(())
}

fn verify_encoding(encoding: &str) -> Result<(), String> {
    if !matches!(encoding, "utf8" | "windows1252") {
        return Err("Stored XER attachment has an unsupported encoding".into());
    }
    Ok(())
}
