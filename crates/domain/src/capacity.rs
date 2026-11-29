//! Project size is bounded by what memory allows, not by a count SAM sets.
//!
//! The standard behaviour sets no number of activities, WBS elements or relationships for a project. SAM
//! used to refuse more than 50,000 activities, 10,000 WBS elements and 100,000 relationships. Those
//! counts are gone: before an import SAM asks the system for the working memory the file will need
//! and refuses, in plain words, only when the memory cannot be had.

/// Working memory an XER needs per byte of the file across import, Schedule and export. Measured
/// on the S8 capacity cases: the highest peak working set of any
/// step over the file size was below this on every case from 1,001 to 100,020 activities.
pub const XER_MEMORY_PER_BYTE: usize = 64;

/// Refuses when this process cannot be given `needed` more bytes now. The check is a fallible
/// reservation released at once: nothing is written to it, so it uses no physical memory, and it
/// fails only where an allocation of that size would fail (the system's commit limit).
pub fn require_memory(needed: usize, what: &str) -> Result<(), String> {
    let mut probe: Vec<u8> = Vec::new();
    probe.try_reserve_exact(needed).map_err(|_| {
        format!(
            "{what} needs about {} GB of memory, and this computer cannot provide that much now. Close other programs, or use a computer with more memory. Nothing was changed.",
            needed.div_ceil(1 << 30).max(1)
)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn small_requests_pass_and_impossible_ones_are_refused_in_words() {
        assert!(super::require_memory(1 << 20, "This file").is_ok());
        let refusal = super::require_memory(usize::MAX / 2, "This file").unwrap_err();
        assert!(refusal.starts_with("This file needs about ") && refusal.ends_with("Nothing was changed."), "{refusal}");
    }
}
