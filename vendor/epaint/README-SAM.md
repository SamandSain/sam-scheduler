# epaint and egui (SAM Scheduler vendored copies)

Origin: crates.io epaint 0.37.0 and egui 0.37.0 (Emil Ernerfeldt and contributors, MIT OR Apache-2.0), unpacked from the cargo registry.

SAM change: text that runs from right to left (Persian, Arabic, Hebrew), also mixed with Latin letters and numbers in one line. It is the
source part (`crates/epaint/src`, `crates/egui/src`) of the pull request https://github.com/emilk/egui/pull/8828 by Ahmed Hosny
(`ahmedhosnypro`), state e0bc7924da of 14 November 2026, offered to egui under its licences and not merged there yet; it stands on his pull
requests 8818 and 8822. epaint gets one more dependency, `unicode-bidi`, which SAM uses already. One line of our own is in
`reorder_row_visually` (epaint/src/text/text_layout.rs, marked "SAM:"): the cursor after a sign made of two letters. A second one is in egui/src/text_selection
and egui/src/widgets/text_edit/builder.rs (`mirrored`, `turned`, marked "SAM:"): the mouse and the typing cursor inside a text when the finished
picture is turned (crates/ui-kit/src/mirror.rs). Nothing else in the two crates is changed.
Patched in through `[patch.crates-io]` in the root Cargo.toml.

When egui releases this itself, take both folders and the two patch lines out again.
