# Progress sheet

File > Export Progress Sheet... and File > Import Progress Sheet... take the field's progress through an Excel workbook.

Code: `crates/commands/src/progress_sheet/`. Command line: `sam-scheduler progress-sheet export | preview | apply`. Agent operations: `progress_sheet.export`, `progress_sheet.preview`, and apply through the agent's Preview / Commit. Desktop: `apps/desktop/src/progress_sheet_ui.rs`.

* Export: the unfinished work starting by a date (the data date plus three weeks unless chosen otherwise), all unfinished work, or the activities chosen in Activities; one sheet per WBS for each foreman, or one sheet. Each row carries the activity, its name and its planned start and finish; the cells to fill are shaded: actual start, actual finish, remaining duration in working days, percent complete and notes, as chosen. The rest of the sheet is protected, without a password. A hidden sheet holds the project's fingerprint and data date, and the last row names the project.
* Import: the workbook is checked to belong to this project (another project's sheet, or one without the fingerprint, is refused); a different data date is shown at the top. Every filled value is listed as a change, unchanged, or needing a person: a value that cannot be read, a finish without a start, a finish before its start, an activity not in the project (not read), and work out of sequence (still a change, kept as reported, and listed for review in Schedule Health). An actual finish makes the remaining duration 0.
* Apply sends every change, as the ordinary activity edits, to Review Changes: nothing changes until it is confirmed there. Notes go into each activity's Notebook under the topic Progress. The workbook itself is never changed.
