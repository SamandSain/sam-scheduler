# Submission Pack

Tools > Submission Pack... builds the whole package for a submission from the open update in one step.

Code: `crates/commands/src/submission_pack/` (settings, records, build, the changes since the last submission, the narrative draft). Command line: `sam-scheduler submission-pack`. Agent operations: `submission_pack.build`, `submission_pack.list`. Desktop: `apps/desktop/src/submission_pack_ui.rs`.

What goes in, each one optional:

* The schedule file (XER) in the version the owner asked for.
* The Schedule Health report (PDF), with how each failed check is fixed and the items marked deliberate.
* The changes since the last submission (PDF and Excel): every added, deleted and changed activity, relationship, duration, constraint, calendar and progress value, against the last recorded pack's own XER.
* The Activities layout printed to PDF, as File > Print Preview shows it (the desktop prints it; a pack built from the command line lists it as printed by the desktop).
* The reports chosen in Schedule Reports (Add to Submission Pack).
* A narrative draft (Word) with the facts filled in from the project and the pack: finish movement, the critical path, the health summary, milestones; the planner writes the rest where it says "[Write here: ...]".
* A saved Window Analysis of the project.

contents.txt lists every file with its size and SHA-256, and the pack can also be one .zip. A file that already exists is never overwritten. A failing Schedule Health warns and never blocks. The pack is recorded in `<workspace folder>\submissions\<project id>\<pack name>\record.json` with a copy of its XER, so the next pack compares against it and Window Analysis can use it as an update. The pack's choices are kept per project in `pack-settings.json` beside the records.
