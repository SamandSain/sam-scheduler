# XER and XML compatibility

SAM Scheduler exchanges project schedules through files. XER is a widely used text format for construction schedules. SAM reads and writes it, and the matching XML format.

## Formats

| Format | Read | Write | Notes |
|---|---|---|---|
| XER (text export) | yes | yes | Releases 1.0, 5.0 through 23.12 (release numbers 0 to 12) and every month from 24.1 through 40.12 are admitted (a stamp that is no release, such as 22.13 or 99.9, is refused); 74 tables and 819 columns are known. Original bytes are retained on import. |
| XML (project interchange) | yes | yes | Project record, options, WBS, activities, relationships, calendars, resources and assignments. |
| Microsoft Project XML | yes | yes | A file SAM writes comes back with the same Activity IDs, Project ID, relationships, calendars, assignments, constraints and activity types (SAM keeps them in two text extended attributes, "Activity ID" and "SAM Types"). A file from another program is read from Microsoft Project's own fields. |
| .mpp | yes | yes | Files from 1998 to today's, read and written on your own computer; no other program is needed. A file with a password is refused; save it without one first. The import report compares the dates SAM calculates with the file's and names the tasks where they differ. |
| .schd | yes | yes | SAM's own file: one project with its baselines, layouts, dates and, if you want, its analyses, submissions and marks ([The .schd file](SCHD-FILE.md)). |
| MPX | yes | yes | A file SAM writes comes back with its Activity IDs, Project ID, calendars and types. MPX has no field for an activity's calendar, Activity ID or types, so SAM keeps them in Text1, Text2 and Text3 of its own MPX files and reads them back only from a file whose header names SAM Scheduler. Microsoft Project shows them as plain text and runs every activity on the project calendar. Use Microsoft Project XML to keep them in Microsoft Project. |
| SDEF | yes | yes | One project, with costs, early and late dates, float and its standard activity codes. Resources have no place in it; the export counts them. Activity IDs of ten characters or fewer; names and descriptions are cut to 30 characters, and the export report counts how many. |
| XLSX | yes | yes | Tabular import and export. |


## What import does

- **Inspect first.** `sam-scheduler inspect-xer` and the import preview list every table SAM reads, every table it leaves out, and every column it does not use.
- **Strict parsing.** A file is read exactly; invalid text is never replaced silently: a file declared `utf8` that holds text which is not valid UTF-8 is refused, with the line named. A file that ends before its last line is refused and the message says where it stops.
- **One set of checks for every way in.** The desktop, the command line, the agent and the shared server run the same checks before a file is imported: the release stamp must be one SAM recognises (a stamp such as 99.9 is refused), the text must be valid, the file must be complete, and the size must fit. `inspect-xer` reads XER files of up to 128 MiB; every import path accepts an XER of up to 256 MiB.
- **Export date and currency.** An export asks for a date (YYYY-MM-DD) and a three-letter currency. For a project that came in from a file the file's own date and currency are kept; the ones you give are checked and the preview says they are not used.
- **Dates.** Imported activity dates are not adopted as results. SAM calculates its own dates when you press F9. Stored dates remain visible until then.
- **Defaults.** A file that leaves something out is filled with the usual defaults: missing schedule options take the standard values; a missing project calendar falls back to the file's default calendar; an unknown activity type becomes Task Dependent; an unknown relationship type becomes FS.
- **Projects imported together** (a packet of several projects) can be saved as a group; relationships between them are kept.
- **Original source.** `export-source` restores the unchanged imported bytes; `export-revision` exports a committed revision.

## What export does

- Every export is a new file; an existing file is never overwritten.
- The export writes, in the standard XER layout with an explicit export date and currency, either the inputs a planner edits (structure, calendars, activities, relationships, constraints, resources, assignments, costs, codes, progress; `inputs`) or those plus the last Schedule's dates (`calculated`). A finished activity keeps its original duration in both. On the command line the export shows what it would write and an approval code first; the same command with the code writes the file.
- XER export versions: the default is named "22.12 and later" (just `22.12` is accepted too), and the older versions SAM can write are listed in the refusal when you name one it cannot.
- Progress values: XML holds a physical percent complete as a fraction (1 is 100 percent) and SAM reads it back as a percent; Microsoft Project XML holds a percent.
- Project, WBS and activity name edits can be written into a new copy of an imported source, preserving every other byte of it.
- Numbers are written with 6 decimals.

## Version handling

XER files carry the release of the scheduler that wrote them. SAM recognises the release, notes it, and reads each release's table layout. Files from releases SAM does not recognise (for example a header that says 99.9) are refused with an explanation rather than guessed at.

## Reporting a difference

Where SAM's results can still differ is listed, by cause, in [known differences](known-differences.md). To report one, open a "Calculation difference" issue with a small input file.
