# Known differences

This page lists where SAM's results can still differ, by cause.

## Differences by cause

Every remaining difference has a known first cause. The largest groups:

1. **Calculated values on uncommon setups**: scheduled dates, float, remaining duration and driving flags where an activity's crew uses a different calendar from the activity, night shifts, Expected Finish dates, and lags on resource assignments.
2. **Resource assignment dates**, mostly minutes apart.
3. **Multiple float path numbering**: a different path number or order near critical paths, or a path number where none is expected.
4. **Driving flag** left blank on a Total Float project where Y or N is expected (generated cases only).
5. **Units per time** for some duration types and rate changes.
6. **Planned values** that SAM recalculates where the stored value is expected to stay.
7. **Number precision**: SAM writes 6 decimals; some expected values carry more.
8. **Work quantity roll-up and assignment cost recomputation** in a few cases.

Counts are values, not activities: one wrong activity moves the values of everything after it.

## Limits of the file formats

- **Microsoft Project XML and MPX** have no field for several things a schedule holds. SAM keeps its own Activity ID, the activity and duration types and the activity's own calendar in text fields of the files it writes, and reads them back from its own files only. Microsoft Project shows those fields as plain text and does not apply them: in Microsoft Project every activity of an MPX file runs on the project calendar. Use Microsoft Project XML, not MPX, to keep calendars and types when the file is opened in Microsoft Project. A file from another program is read from its own fields as before, so its Activity IDs are Microsoft Project's task numbers.
- **SDEF** carries one project with its costs, early and late dates, float and its standard activity codes. It has no place for resources, which the export counts, and activity IDs of at most ten characters (longer ones are refused), plain letters only, and names of at most 30 characters: a longer activity name or description is shortened, and the export report counts how many.
- **Resource types, resource IDs and WBS codes** in a Microsoft Project file are written as work resources named by their name, and the project's schedule options (retained logic, float type) take SAM's defaults in that projection.

## Not in this release

- Large-project performance and a walkthrough of every window.

## By design

- SAM stores projects in its own SQLite workspace, or its own PostgreSQL server.
- Imported dates are never treated as calculated results.
- Unsupported input is refused with an explanation instead of a guessed result.

## Reporting a difference

Open a **Calculation difference** issue with the smallest input file that shows it, the setting that matters, the value you expected and the value SAM gave. One difference per report.
