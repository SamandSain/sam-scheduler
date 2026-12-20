# Submission Pack

Tools > Submission Pack... builds the whole package for a submission from the open update in one step.

Code: `crates/commands/src/submission_pack/` (settings, records, build, the changes since the last submission, the narrative draft). Command line: `sam-scheduler submission-pack`. Agent operations: `submission_pack.build`, `submission_pack.list`. Desktop: `apps/desktop/src/submission_pack_ui.rs`.

What goes in, each one optional:

* The schedule file (XER) in the version the owner asked for.
* The Schedule Health report (PDF), with how each failed check is fixed and the items marked deliberate.
* The changes since the last submission (PDF and Excel): every added, deleted and changed activity, relationship, duration, constraint, calendar and progress value, against the last recorded pack's own XER.
* The layouts printed to PDF, one PDF for each layout ticked (only the desktop prints them: Tools > Submission Pack. A pack built from the command line or by an agent holds no layout PDF; `--layout NAME` only records which layouts to print, and contents.txt says so).
* The reports chosen in Schedule Reports (Add to Submission Pack).
* A narrative draft (Word) with the facts filled in from the project and the pack: finish movement, the critical path, the health summary, milestones; the planner writes the rest where it says "[Write here: ...]".
* A saved Window Analysis of the project.

contents.txt lists every file with its size and SHA-256 (and a line for the .zip, which holds everything and cannot list its own size), and the pack can also be one .zip. A file that already exists is never overwritten. A failing Schedule Health warns and never blocks. The pack is recorded inside the workspace file, with a copy of its XER, so the next pack compares against it and Window Analysis can use it as an update. The pack's choices are kept per project in the workspace file too. A backup or copy of the workspace carries the records, and two workspace files in one folder never share them.

## Records on a shared project

On a project on SAM's shared server the submission records, each with the copy of the submitted schedule (up to 10 MB), and the pack settings are kept on the server for the whole team, not in one computer's workspace. The next pack compares against the newest record whoever recorded it, Window Analysis lists those submissions as updates, and Schedule Reports' Progress This Period starts from the newest one's data date. A pack name that is already recorded is refused, and a settings save made from an older read is refused ("Someone else changed this since you opened it"). The files of the pack itself are still written to the folder you choose. See docs/COMMAND-LINE-AND-MCP.md, "Shared records".
