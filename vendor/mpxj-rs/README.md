# mpxj-rs (SAM Scheduler vendored copy)

Origin: crates.io mpxj-rs 0.1.1 (https://github.com/lyj-514328/rust-mpxj), an unofficial Rust port of the MPXJ reader, LGPL-2.1-or-later (LICENSE), unpacked from the cargo registry. Its own README is README-ORIGINAL.md.

SAM changes (release 0.5.4, 29 December 2026), under the same licence: tasks, assignments and links are found by their unique ID through an index (src/places.rs) instead of walking through the whole list each time. The index is only a hint: the item it points at is checked, and the list is searched as before when it is another one. A file with 10,000 tasks took a minute to open; what is read is the same. Changed files: src/places.rs (new), src/lib.rs, src/task_container.rs, src/resource_assignment_container.rs, src/relation_container.rs. Patched in through `[patch.crates-io]` in the root Cargo.toml.
