# XER and XML compatibility

SAM Scheduler exchanges project schedules through files. XER is a widely used text format for construction schedules. SAM reads and writes it, and the matching XML format.

## Formats

| Format | Read | Write | Notes |
|---|---|---|---|
| XER (text export) | yes | yes | Releases 5.0 to 26.1 are recognised; 74 tables and 819 columns are known. Original bytes are retained on import. |
| XML (project interchange) | yes | yes | Project record, options, WBS, activities, relationships, calendars, resources and assignments. |
| Microsoft Project XML | yes | yes | |
| MPX | yes | yes | |
| XLSX | yes | yes | Tabular import and export. |


## What import does

- **Inspect first.** `sam-scheduler inspect-xer` and the import preview list every table SAM reads, every table it leaves out, and every column it does not use.
- **Strict parsing.** A file is read exactly; invalid text is never replaced silently. XER files are size-bounded (128 MiB).
- **Dates.** Imported activity dates are not adopted as results. SAM calculates its own dates when you press F9. Stored dates remain visible until then.
- **Defaults.** A file that leaves something out is filled with the usual defaults: missing schedule options take the standard values; a missing project calendar falls back to the file's default calendar; an unknown activity type becomes Task Dependent; an unknown relationship type becomes FS.
- **Projects imported together** (a packet of several projects) can be saved as a group; relationships between them are kept.
- **Original source.** `export-source` restores the unchanged imported bytes; `export-revision` exports a committed revision.

## What export does

- Every export is a new file; an existing file is never overwritten.
- The export writes the inputs a planner edits (structure, calendars, activities, relationships, constraints, resources, assignments, costs, codes, progress) with an explicit export date and currency, in the standard XER layout.
- Project, WBS and activity name edits can be written into a new copy of an imported source, preserving every other byte of it.
- Numbers are written with 6 decimals.

## Version handling

XER files carry the release of the scheduler that wrote them. SAM recognises the release, notes it, and reads each release's table layout. Files from releases SAM does not recognise are refused with an explanation rather than guessed at.

## Test results

The test results are in the README and in [known differences](known-differences.md). To report a difference, open a "Calculation difference" issue with a small input file.
