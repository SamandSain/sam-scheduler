//! The text of a problem report: what a person emails to us after a crash or a stall, and the rule that keeps names out of
//! the log it carries. The desktop's log is a file (`sam_storage::run_log`), the browser's is kept in the page.

/// How much of a log goes into a report.
const REPORT_LINES: usize = 400;

/// `text` without what is written in quotation marks and without paths: that is where a message carries the names of
/// projects, files and folders. `names` are the open project's own; each is taken out wherever it stands.
pub fn without_names<'a>(text: &str, names: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = text.to_owned();
    // The longest first, so a name inside a longer one leaves nothing of the longer one behind.
    let mut found: Vec<&str> = names.into_iter().map(str::trim).filter(|n| n.chars().count() >= 3 && out.contains(*n)).collect();
    found.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for name in found { out = out.replace(name, "(name)"); }
    for (open, close) in [('"', '"'), ('\u{201c}', '\u{201d}')] {
        let mut rest = out.as_str();
        let mut kept = String::new();
        while let Some(from) = rest.find(open) {
            let after = &rest[from + open.len_utf8()..];
            let Some(to) = after.find(close) else { break };
            kept.push_str(&rest[..from]);
            kept.push_str("(name)");
            rest = &after[to + close.len_utf8()..];
        }
        kept.push_str(rest);
        out = kept;
    }
    without_paths(&out)
}

/// `text` with every path (`C:\...`, `\\server\...`, `/Users/...`) as "(file)". A path runs to the end of its sentence part:
/// folder names hold spaces, so it is cut at ": ", "; ", ", " or a closing bracket, not at the first space.
fn without_paths(text: &str) -> String {
    let bytes = text.as_bytes();
    let starts = |i: usize| {
        let free = i == 0 || matches!(bytes[i - 1], b' ' | b'(' | b'\'' | b'=' | b',' | b'|');
        free && ((bytes[i].is_ascii_alphabetic() && bytes.get(i + 1) == Some(&b':') && matches!(bytes.get(i + 2), Some(b'\\' | b'/')))
            || (bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'\\'))
            || (bytes[i] == b'/' && text[i + 1..].split(' ').next().is_some_and(|word| word.contains('/'))))
    };
    let mut out = String::new();
    let mut i = 0;
    while i < text.len() {
        if text.is_char_boundary(i) && starts(i) {
            // The drive and its colon, the two backslashes, or the one slash.
            let head = if bytes[i] == b'/' { 1 } else { 2 };
            let rest = &text[i + head..];
            let end = [": ", "; ", ", ", ")", " (", " | ", "'", ". "].iter().filter_map(|stop| rest.find(stop)).min().unwrap_or(rest.trim_end_matches('.').len());
            out.push_str("(file)");
            i += head + end;
        } else {
            let c = text[i..].chars().next().unwrap_or(' ');
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

thread_local! { static EXPECTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Runs a reader of other people's files that may stop in the middle of a damaged one, which its caller catches: no crash report is
/// made of that (`is_expected`).
pub fn expected<T>(run: impl FnOnce() -> T) -> T {
    let before = EXPECTED.replace(true);
    let out = run();
    EXPECTED.set(before);
    out
}
/// Whether this thread is inside `expected`: SAM's crash reports, the server's log and the browser's page leave such a stop alone.
pub fn is_expected() -> bool { EXPECTED.get() }

/// The message of a crash without names. "called... on an `Err` value: "..."" carries SAM's own error sentence in
/// quotation marks: the sentence is kept and only what it quotes is taken out.
pub fn crash_message(message: &str) -> String {
    match message.split_once(": \"") {
        Some((head, error)) if message.ends_with('"') => {
            let error = error.trim_end_matches('"').replace("\\\"", "\"").replace("\\\\", "\\");
            format!("{}: {}", without_names(head, []), without_names(&error, []))
        }
        _ => without_names(message, []),
    }
}

/// What a report is about.
#[derive(Clone, Debug, Default)]
pub struct About {
    /// "SAM Scheduler", its version and the computer's system, one line.
    pub program: String,
    /// The person's own time.
    pub written: String,
    /// What happened, in one sentence.
    pub happened: String,
    /// What the person wrote.
    pub words: String,
    /// The text of the crash report.
    pub crash: Option<String>,
    /// The logs, the run it is about first.
    pub logs: Vec<String>,
}

/// The whole text of a report, as the person sees it before sending it.
pub fn report(about: &About) -> String {
    let words = about.words.trim();
    let mut out = format!("{} problem report\r\nWritten: {}\r\nWhat happened: {}\r\n\r\nIn your words:\r\n{}\r\n",
        about.program, about.written, about.happened, if words.is_empty() { "(nothing written)" } else { words });
    if let Some(text) = &about.crash {
        out.push_str(&format!("\r\n===== The error =====\r\n{}\r\n", text.trim()));
    }
    for (i, log) in about.logs.iter().enumerate() {
        let lines: Vec<&str> = log.lines().collect();
        let from = lines.len().saturating_sub(REPORT_LINES);
        out.push_str(&format!("\r\n===== {} =====\r\n", if i == 0 { "The log" } else { "The log of the run before" }));
        // The first line names the version and system, whatever is cut.
        if from > 0 { out.push_str(&format!("{}\r\n({} lines left out)\r\n", lines[0], from - 1)); }
        for line in &lines[from..] { out.push_str(line); out.push_str("\r\n"); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths_stay_out_and_the_error_stays() {
        assert_eq!(without_names("/é/plan.xer: not found", []), "(file): not found");
        let names = ["Harbour Tower", "Harbour Tower East", "A1"];
        assert_eq!(without_names("Harbour Tower East is open elsewhere.", names), "(name) is open elsewhere.");
        assert_eq!(without_names("The calendar \"Night shift\" has no work time.", []), "The calendar (name) has no work time.");
        assert_eq!(without_names(r"C:\Users\Jo Smith\My Jobs\tower.xer: Access is denied. (os error 5)", []), "(file): Access is denied. (os error 5)");
        assert_eq!(without_names(r"Could not open \\server\jobs\a b.xer: not found", []), "Could not open (file): not found");
        assert_eq!(without_names("Saved to /Users/jo/Documents/tower.xer.", []), "Saved to (file).");
        assert_eq!(without_names("Start 24/12 and 3/4 inch, and/or é", []), "Start 24/12 and 3/4 inch, and/or é");
    }

    #[test]
    fn a_crash_message_keeps_the_error_and_not_what_it_quotes() {
        assert_eq!(crash_message("index out of bounds: the len is 3 but the index is 7"), "index out of bounds: the len is 3 but the index is 7");
        assert_eq!(crash_message(r#"called `Result::unwrap()` on an `Err` value: "The calendar \"Night shift\" has no work time""#),
            "called `Result::unwrap()` on an `Err` value: The calendar (name) has no work time");
    }

    #[test]
    fn a_report_carries_the_words_the_error_and_the_end_of_the_log() {
        let log: String = (0..900).map(|i| format!("line {i}\r\n")).collect();
        let text = report(&About { program: "SAM Scheduler 9.9.9 (Windows)".into(), happened: "SAM closed because of an error.".into(), words: " I pressed F9 ".into(), crash: Some("Message: the test error".into()), logs: vec![log], ..Default::default() });
        for part in ["SAM Scheduler 9.9.9 (Windows) problem report", "I pressed F9\r\n", "the test error", "line 0\r\n(499 lines left out)\r\nline 500\r\n", "line 899\r\n"] { assert!(text.contains(part), "{part}"); }
        assert!(!text.contains("line 499\r\n"));
    }
}
