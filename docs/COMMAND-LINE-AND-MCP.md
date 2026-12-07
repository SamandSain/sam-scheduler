# Command line and MCP server

SAM Scheduler has one program, `sam-scheduler`, that does three jobs without the desktop window: a command line for scripts, an agent call (`call`) that takes one JSON request and prints one JSON result, and an MCP server (`mcp`) that lets an AI agent plan with the same operations. All three read and write the same workspace file, so a plan made in the desktop can be read and changed from a script or an agent, and the other way round.

## What a workspace is

A workspace is one SQLite file that holds projects. Create one with `sam-scheduler workspace create plans.db`. Every change to a project saves a new revision, and the earlier revisions stay available (`workspace history`, `workspace restore`).

## Two rules every change follows

1. A change is two steps. A preview shows the exact lines that would change and writes nothing. A commit repeats the preview's approval code (its fingerprint) and saves only if the project is still at the revision you read and the change is still exactly the one previewed. If anything moved, the commit refuses and writes nothing: preview again.
2. A command never overwrites a file. Every file it writes, such as an export, must be new.

## The command line

`sam-scheduler help` prints an overview, `sam-scheduler help all` prints every command with its arguments, and `sam-scheduler help --json` prints every agent operation with its input format and an example.

A short session, using any XER file:

    sam-scheduler workspace create plans.db
    sam-scheduler workspace preview-xer plan.xer windows1252 context.json
    sam-scheduler workspace import-xer plans.db plan.xer windows1252 context.json
        (prints the preview and an approval code; nothing is saved)
    sam-scheduler workspace import-xer plans.db plan.xer windows1252 context.json APPROVAL_CODE
    sam-scheduler workspace list plans.db
    sam-scheduler workspace schedule plans.db PROJECT_ID 1
        (a preview of F9; sam-scheduler workspace commit-schedule plans.db PROJECT_ID 1 APPROVAL_CODE saves it)
    sam-scheduler workspace criticality-report plans.db PROJECT_ID
    sam-scheduler workspace export-xer plans.db PROJECT_ID 2026-11-28 USD out.xer calculated

`context.json` holds the four import choices, for example `{"admin_use_assigned_calendar_conversions": false, "automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false}`. The encoding is `utf8` or `windows1252`.

Command families and what they do:

| Family | What it does |
| --- | --- |
| `workspace ...` | Everything on a local workspace file: projects, activities and relationships, calendars, resources, codes, baselines, schedule, leveling, reports, import and export, backup and restore. |
| `lan ...` | The same work on a shared SAM server, with the saved sign-in (`lan sign-in ORIGIN USERNAME`, once). |
| `call OPERATION REQUEST.json` | One agent operation: JSON in, JSON out. The result is `{"ok": true, "data": ...}` or `{"ok": false, "error": {"code", "class", "message"}}`. Exit code 0 ok, 2 invalid, 3 not found, 4 conflict, 5 refused, 6 failed. |
| `batch CONFIG.json LOG.json` | A list of XER imports and exports run unattended, with a log of every job. |
| `access`, `offline`, `merge`, `planner`, `project-copy`, `reflection-project`, `connection-settings` | Project check-out, offline editing of a shared project, record merging, planner profiles, copying projects, reflections and connection settings. |
| `calculate`, `inspect-xer`, `copy-xer`, `compare`, `hash` | File tools that work on a file without a workspace. |

Exit codes: 0 success or match; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a report holds errors.

## The agent call

    sam-scheduler call activities.list request.json --workspace plans.db
    sam-scheduler call activities.add.preview add.json --workspace plans.db
    sam-scheduler call activities.add.commit commit.json --workspace plans.db

With `--workspace`, `--server`, `--out-dir`, `--in-dir`, `--host` the call can reach only what they name; `--read-only` refuses every commit. A commit request is `{"fingerprint": ..., "lines": ..., "request": the preview's request}`.

## The MCP server

    sam-scheduler mcp --workspace plans.db --out-dir exports --in-dir incoming

The agent reaches only the workspaces and servers it is started with. Exports go only into `--out-dir` folders, imports read only from `--in-dir` folders, and `--read-only` allows no commit.

The quickest way to set it up is in the desktop app: Tools > Connect an AI Agent... shows the entry below filled in for the open workspace (or the shared server you are signed in to), with the program's full path, and Copy puts it on the clipboard and creates the export and import folders.

To add it to an MCP client by hand, give the client a server entry that runs the program (the client's settings file has a place for MCP servers; the names of its fields vary):

    {
      "mcpServers": {
        "sam-scheduler": {
          "command": "sam-scheduler",
          "args": ["mcp", "--workspace", "D:\\Plans\\plans.db", "--out-dir", "D:\\Plans\\exports", "--in-dir", "D:\\Plans\\incoming"]
        }
      }
    }

The server speaks MCP over standard input and output, so any client that starts a program and talks to it that way can use it.

What the server offers:

* One tool for every read and every preview in `help --json`, named `sam_` and the operation with dots as underscores, for example `sam_activities_list`, `sam_activities_add_preview`, `sam_schedule_preview`. Each has a plain description and an input schema. Reads and previews write nothing.
* `sam_commit` saves exactly a preview: send the preview's fingerprint and its lines, with the same request. A person approves every `sam_commit` (the tool asks the client to confirm every call).
* `sam_commit_without_asking` is off by default. It is listed only while an administrator has named projects in SAM's Admin Preferences (Options, Agents), and it saves a preview without a person's approval only on those named projects; on every other project it refuses and writes nothing (use `sam_commit` there). With nothing named, the tool does not exist, and `--read-only` removes both commit tools.
* Resources: `sam://registry`, `sam://local/projects`, `sam://local/projects/ID` and `sam://local/projects/ID/activities` (a page at a time; `offset`, `limit` and `wbs` narrow it).

Results are `{"ok": true, "data": ...}`. Errors are tool errors carrying `{"ok": false, "error": {"code", "class", "message"}}` with stable codes such as `revision_conflict`, `preview_mismatch`, `invalid_request`, `invalid_edit`, `not_found`, `not_allowed` and `no_change`.

### Operations on the workspace as a whole

Each of these is a preview and a commit like the others (the commit is approved by a person), and each says in its description what it replaces or removes. The names below are the operations; the MCP tool for a change is `sam_` + the name + `_preview` (for example `sam_eps_change_preview`), followed by `sam_commit`:

* `eps_change`, `portfolios_change`, `obs_change`: edit the project structure, the portfolios and the OBS (read them with `projects_eps`, `projects_portfolios`, `projects_obs`). The preview rehearses the change on a scratch copy of the workspace and lists every node and setting that changes.
* `projects_copy`: copy a project into a new one (the lines say what the copy carries and what stays with the source). `projects_delete`: remove a project, all its stored revisions, its EPS placement and its calendar bindings; it cannot be undone and is refused while the project is locked or other projects link to it.
* `projects_restore`: put a project back to an earlier revision, saved as a new revision on top (the history keeps what it replaces). `projects_restore_from_backup`: replace a project with the one in a backup file (from an `--in-dir` folder), or add it as a new project. `workspace_backup`: write a verified backup of the whole workspace to a new file in an `--out-dir` folder; nothing in the workspace changes.
* `group_schedule`, `group_options`, `group_level_options`, `group_level`: schedule, give the same options to, and level several projects together; each project is saved as a new revision only if every project is still at the revision you named. `group_level` writes a backup of the workspace first, to a new file in an `--out-dir` folder.
* `resources_copy`: copy the resources and assignments of an imported project into a new project, from the mapping the desktop's resource copy builds.
* Reads: `report_project_checker` (the quality checks, optionally as an HTML page in the result), `report_schedule_comparison` (two projects, or a project and its baseline), `report_builtin_list`; `report_builtin_export` writes one built-in report as an HTML page or delimited text file into an `--out-dir` folder.

### A planning session an agent can run

1. `sam_import_xer_preview` with `{"file": ..., "encoding": "windows-1252", "context": {...}}`, then `sam_commit` with `"op": "import.xer"`.
2. `sam_projects_list` for each project's ID and revision.
3. `sam_schedule_preview` then `sam_commit` (`"op": "schedule"`).
4. Read: `sam_activities_list`, `sam_scheduling_criticality`, `sam_scheduling_longest_path`, `sam_scheduling_float_path_context`, `sam_resources_list`, `sam_costs_report`, `sam_relationships_list`, `sam_scheduling_check`.
5. Edit: `sam_activities_add_preview`, `sam_relationships_add_preview`, `sam_activities_update_preview` (name, duration, WBS, type), `sam_activities_constraints_preview`, `sam_activities_progress_preview`, `sam_activities_calendar_preview`, `sam_resources_change_preview` (resources and assignments), `sam_calendars_change_preview`, `sam_codes_change_preview`, `sam_activity_codes_change_preview`, `sam_baselines_change_preview`, `sam_scheduling_options_change_preview`, `sam_scheduling_level_preview`; `sam_project_edit_preview` takes any of SAM's editing commands.
6. Export: `sam_export_xer_preview`, `sam_export_xml_preview` and the other `sam_export_*_preview` tools, each followed by `sam_commit`; the file appears in an `--out-dir` folder.

Always give `expected_revision` as the project's revision from `sam_projects_list`, and after a `revision_conflict` or `preview_mismatch` read again and preview again.

## Window Analysis

Window Analysis shows, for every period between two schedule updates, how far the forecast finish moved, which activities on the longest path moved it, and how much of the move came from progress and how much from the planner's own revisions (the half-step split). It reads the updates and never changes them.

    sam-scheduler window-analysis --update UPDATE-01.xer --update UPDATE-02.xer --update UPDATE-03.xer --milestone A2900 --out WINDOWS-1.html

Options: `--update FILE` (repeat; XER or XML, or a ZIP of one), `--workspace DB --project ID` with `--current`, `--revision N` and `--baseline ID` for a workspace project's saved states, `--milestone ID` (also measure this finish), `--calendar-days` or `--calendar ID` (movement is counted in working days of each window's project default calendar unless one of these is given), `--no-half-step`, `--use-file-dates` (use each file's own dates as they are: no recalculation and no split), `--near DAYS` (default 15), `--name NAME`, `--window-end-date YYYY-MM-DD` and `--window-end-milestone ID` (windows run from the first update to each chosen end instead of between each pair of updates), `--import-context CONTEXT.json` (the four import choices an XER cannot carry; all off if left out) and `--out NEW_FILE`. The new file ends in `.json` (the report), `.html` (one page with the window table, the step chart and each window's detail) or `.xlsx` (one sheet per section). A file that exists is never overwritten. The PDF report is made by the desktop.

Each update is recalculated by SAM at its own data date with its own saved schedule options, and the file's own dates are kept beside SAM's: every difference is a row on that update's checks. Two updates at the same data date, or of different projects, are refused with the reason, naming the files.

The agent operation is `window_analysis.run` (area reports, local workspace, read only). Its request is `{"workspace": DB, "request": {"updates": [{"source": {"kind": "file", "path": ...}}, ...], "settings": {...}}}`; a source is a file, a workspace revision (`{"kind": "revision", "project_id", "revision"}`) or a baseline. It returns the same report JSON as `--out FILE.json`. A restricted agent reads update files only from its `--in-dir` folders.

## Time Impact Analysis

Time Impact Analysis shows what one event does to the finish. The event's new activities and the ties that put them into the schedule (the fragment) are inserted into a copy of the last update before the event. SAM calculates the copy at the update's data date with the update's own saved options, without and then with the fragment. The result is the finish without and with, the delay in working days, the float the fragment used, the milestones moved and the driving path through the event. The update is only read: a file is never written, and a workspace project is copied in memory.

    sam-scheduler time-impact --update UPDATE-04.xer --event "Revised pump specification (RFI 118)" --notice 2027-05-12 --fragment fragment.json --out TIA-1.html

The fragment file holds the new activities and the ties. Each end of a tie is an activity of the update or a new activity. A tie's type is FS, SS, FF or SF (default FS) and its lag is in working days (default 0). A new activity's calendar defaults to the update's default calendar.

    {
      "activities": [
        {"id": "F-01", "name": "Redesign pump bases", "duration_days": 15},
        {"id": "F-02", "name": "Approve revised pump bases", "duration_days": 10, "calendar": "CAL5"}
      ],
      "ties": [
        {"predecessor": "A0820", "successor": "F-01"},
        {"predecessor": "F-01", "successor": "F-02", "type": "FS", "lag_days": 0},
        {"predecessor": "F-02", "successor": "A1300"}
      ]
    }

Options: `--update FILE` (XER or XML, or a ZIP of one) or `--workspace DB --project ID` with `--revision N` or `--baseline ID` (no choice reads the project's current state), `--event NAME`, `--notice YYYY-MM-DD`, `--fragment FILE.json`, `--milestone ID` (repeat; none measures every milestone), `--calendar ID` (the calendar working days are counted on; default the update's), `--name NAME`, `--import-context FILE.json`, `--out NEW_FILE` (`.json`, `.html`, `.xlsx` or `.pdf`; it must not exist), `--save NAME` with `--workspace DB` and optional `--note TEXT` (repeat). `sam-scheduler time-impact --list --workspace DB`, `--open NAME --workspace DB [--out NEW_FILE]` and `--delete NAME --workspace DB` work on the saved analyses, which are files `<workspace folder>/time-impact/NAME.json` (version 1). Opening one names a source that has changed since it was saved.

Delay is the working days from the finish without to the finish with (positive is later). Added is the length in working days of the longest chain through the fragment's own activities. Float used is added minus delay, never below 0 nor above added. A fragment that cannot be calculated is refused with every reason in plain words: an ID already in the update, a tie to an unknown activity, a loop, an empty fragment, a bad tie type or duration. The command exits 2 and writes nothing. The PDF is made by the desktop.

The agent operations are `time_impact.run` (area reports, local workspace, read only), `time_impact.list_saved` and `time_impact.open_saved`. The request of `time_impact.run` is `{"workspace": DB, "request": {"update": {"kind": "file", "path": ...}, "event": ..., "notice_date": ..., "fragment": {...}}}`, with the same fields as the command line, and it returns the same JSON as `--out FILE.json`. Saving and deleting a saved analysis write a file beside the workspace, so they are done from the command line or the desktop.
## Excel progress sheet

The progress sheet is an Excel workbook the field fills in with actual dates, remaining days and notes, and SAM reads back. Export writes a new file, preview reads a sheet and changes nothing, apply stages the sheet's changes through the same Preview and Commit every reviewed edit uses.

    sam-scheduler progress-sheet export DB PROJECT_ID NEW_FILE.xlsx [--by YYYY-MM-DD | --all | --activities ID,ID,...] [--one-sheet] [--percent] [--no-actuals] [--no-notes]
    sam-scheduler progress-sheet preview DB PROJECT_ID SHEET.xlsx [NEW_PREVIEW.json]
    sam-scheduler progress-sheet apply DB PROJECT_ID SHEET.xlsx [PREVIEW_SHA256]

Export: the unfinished work starting within three weeks of the data date (or by the date given, all of it, or the IDs named), one sheet per WBS element for each foreman (`--one-sheet` for one), with Activity, Activity Name, Planned Start and Planned Finish, then the shaded, unlocked cells to fill: Actual Start, Actual Finish and Remaining (days), and `% Complete` and Notes when chosen. The sheets are protected without a password so the rest stays as it is. A heading says what to fill, the last row names the project and a hidden sheet `SAM` holds the fingerprint (project ID and name, data date, revision, export time, column map). Cells SAM already knows are filled in, so a sheet handed back untouched changes nothing. The file is never written over an existing one.

Preview: refuses a workbook without the fingerprint or from another project, in plain words. A different data date is a "needs you" note and the rows are still read. Each filled cell is unchanged, changes (an actual finish makes Remaining 0 and the status Completed; an actual start makes it In Progress), needs you (a value that cannot be read, an actual finish without a start, a finish before the start, remaining below 0, a date after the data date, a milestone with resource assignments, whose progress is entered with its assignment hours) or not read (an activity that is not in the project). Starting or finishing before a predecessor allows is still a change, flagged out of sequence. Blank cells are never read. A resource-loaded activity that the sheet starts or finishes takes its assignments along: each assignment without its own actual start takes the activity's, a finished activity's assignments take its actual finish and have no remaining units, and one set back to Not Started loses its assignments' actual dates and has its planned units again; a new Remaining Duration moves each assignment's remaining units by the activity's duration type (Fixed Units/Time and Fixed Duration and Units/Time keep the units per hour and the units follow; Fixed Units and Fixed Duration and Units keep the units and the units per hour follow); the preview says so in one line per activity (`assignment_dates`: "BA-P1-10: 1 resource assignment takes the activity's actual start, 07-May-12."). The same rule applies to every activity progress edit (`activity_progress`, `assigned_activity_progress`, Apply Actuals, Update Progress). Exit 2 for a refused sheet.

Data date: when the sheet holds actual dates after the project's data date, the preview names the data date it suggests (`suggested_data_date`: the sheet's own "progress to" date when it covers every actual, else the day after the latest actual). `--data-date DATE` (preview and apply; the MCP `data_date` field) reads the sheet against that new data date, so those rows become ordinary changes (dates after the new data date still need you), and apply moves the project's data date there first, in the same change, before the actuals.

Apply: without `PREVIEW_SHA256` it prints the exact change and writes nothing; with the digest it saved exactly that. The activities take the sheet's actual dates, remaining duration and status through the ordinary progress edit, % Complete as the Physical % Complete, and each note goes into the activity's Notebook under the topic Progress (added under an existing Progress note). Run Schedule (F9) afterwards.

Agent operations (area exchange): `progress_sheet.export.preview` and `.commit` write the new file (the request is `{"file", "activities"?: {"kind": "starting_by", "date"} | {"kind": "all_unfinished"} | {"kind": "given", "ids": [...]}, "one_sheet_per_wbs"?, "columns"?: {"actuals", "percent_complete", "notes"}}`); `progress_sheet.preview` (a read, `{"file"}`) returns the same preview JSON as the command line; `progress_sheet.apply.preview` and `.commit` (`{"file"}`) stage and save the changes. A restricted agent reads sheets only from its read folders and writes only to its export folders.
## Schedule Reports

Six reports a scheduler prints for a progress update or a submission, from the project as saved with its last Schedule (the same reports the desktop's Tools > Schedule Reports window runs): Look-Ahead, Progress This Period, Critical Activities, Milestones, Baseline Variance, and Open Ends and Constraints. Nothing is written into the project.

    sam-scheduler schedule-report look-ahead --workspace plans.db --project UPDATE-04 --weeks 3 --paper "A3 landscape" --out lookahead.pdf
    sam-scheduler schedule-report variance --workspace plans.db --project UPDATE-04 --out variance.json

Options: the report (`look-ahead`, `progress`, `critical`, `milestones`, `variance`, `open-ends`), `--workspace DB --project ID`, `--out NEW_FILE` (.pdf, .html, .xlsx or .json; the file must not exist), `--weeks 3|6` or `--from DATE --to DATE` (YYYY-MM-DD), `--no-wbs-groups`, `--no-bars`, `--all-work`, `--baseline-bars`, `--float-days N` (Critical Activities, default 10) and `--paper` (A3, A4, Letter or Tabloid, landscape or portrait; default A3 landscape). Variance is counted in working days of the project's default calendar and is negative when the activity is later than its baseline. Baseline Variance and Milestones read the project baseline; without one, Baseline Variance says so and stops. Progress This Period starts at the data date of the last recorded submission (`submissions/<project id>/*/record.json` beside the workspace file) unless `--from` is given. Open Ends and Constraints shows the reasons marked deliberate in Schedule Health (`schedule-health/<project id>.json` beside the workspace file) when that file exists.

The agent operation is `schedule_report.run` (area reports, read only). Its request is `{"workspace": DB, "project": ID, "kind": "baseline_variance", "period": {...}?, "group_by_wbs"?, "bars"?, "only_unfinished"?, "baseline_bars"?, "critical_float_days"?}` and it returns the same JSON as the command line's .json output.

## Schedule Health

Schedule Health runs the 14 standard schedule checks on a project: what passes, what fails, which activities or relationships cause each failure, how to fix it, the critical path test, the critical path length index, review items (dangling ends, start-to-finish links, level of effort with a side open, out-of-sequence progress) and the planner's deliberate marks. It reads the project and changes nothing in it. The command line, the agent and the desktop's Export give the same JSON.

* `sam-scheduler health (--workspace DB | --server ORIGIN) --project ID [--settings SETTINGS.json] [--out NEW_FILE] [--no-items] [--no-fix] [--no-review]` prints the report as JSON, or writes a new .json, .html, .xlsx or .pdf file (never overwrites). `--settings` is a Check Schedule settings file; left out, the project's saved Check Schedule settings are used, so checks 1 to 11 and 14 equal Check Schedule's rows.
* `sam-scheduler health marks --workspace DB --project ID` lists the deliberate marks and whether each marked item still fails.
* `sam-scheduler health mark --workspace DB --project ID --check N (--activity ID | --predecessor ID --successor ID --type FS) --reason TEXT` marks an item that the check lists as failing; the reason is required. `health unmark` with the same item (no reason) takes it back. Marks are kept in `schedule-health\<project id>.json` beside the workspace file, never in the project; a marked item is still counted and every output shows it as deliberate with the reason.
* Agent: `schedule_health.run` and `schedule_health.marks` are reads (local or shared). `schedule_health.mark` and `schedule_health.unmark` are reviewed (Preview, then Commit) with the file effect: they write only the marks file beside a local workspace.

A check that cannot be counted (it needs a baseline, the project has not been scheduled, there is no finish target) says why and is neither a pass nor a fail.

## Submission Pack

The Submission Pack builds the month's package from one update into a folder: the schedule file (XER, in the version chosen), the Schedule Health report (PDF), the changes since the last submission (PDF and Excel: every added, deleted and changed activity, relationship, duration, constraint, calendar and progress value), the layouts printed to PDF, the chosen Schedule Reports in one PDF, a narrative draft (Word) with the facts filled in (finish movement, the longest path's first activities, the health summary and fails, the milestones) and "[Write here: ...]" lines where the planner writes, a saved Window Analysis when chosen, `<short name> contents.txt` (each file, its size and SHA-256) and, when chosen, one .zip holding the files and contents.txt. A failing Schedule Health check warns and never blocks. The project is never changed. The pack never overwrites: when a file it would write exists in the folder, the build is refused and the file is named.

The pack records itself as the submission the next one compares against: `submissions/<project id>/<pack name>/record.json` beside the workspace file (name, data date, packed time, folder, every file with its SHA-256) with a copy of the pack's XER. The project's choices are kept in `submissions/<project id>/pack-settings.json` (Schedule Reports' "Add to Submission Pack" writes the chosen reports there).

* `sam-scheduler submission-pack build --workspace DB --project ID [--folder DIR] [--name NAME] [--compared-with SUBMISSION | --first] [--no-xer] [--xer-version V] [--no-health] [--no-changes] [--no-layouts] [--no-reports] [--reports milestones,variance,critical] [--no-narrative] [--window-analysis NAME] [--no-zip] [--preview]` builds the pack (or, with `--preview`, lists the files it would write and writes nothing). The name defaults to the next number and the data date's month ("UP04, May 2027"), the comparison to the last recorded submission, the folder to `Submission Packs/<project id>/UP04` beside the workspace.
* `sam-scheduler submission-pack list --workspace DB --project ID` lists the recorded submissions as JSON.
* `sam-scheduler submission-pack settings --workspace DB --project ID [pack choices]` shows the project's pack settings, or saves the choices given.
* Agent: `submission_pack.list` is a read. `submission_pack.build` is reviewed (Preview, then Commit) with the file effect: the Preview lists the folder and every file, the Commit writes them and records the pack. It takes the same choices as the command line (`name`, `folder`, `compared_with`, `first`, `xer`, `xer_version`, `health`, `changes`, `layouts`, `reports`, `report_kinds`, `narrative`, `window_analysis`, `zip`). A restricted agent writes only inside its export folders. The command line and the agent give the same file list. The layouts are printed to PDF by the desktop; a pack built from the command line or by an agent lists them as "printed by the desktop" in contents.txt.

## What an agent cannot do

* Change the shared server's accounts, passwords or other administration.
* Use passwords or tokens in any argument.
* Reach any database other than SAM's own workspace database or a shared SAM server.
* Apply an unreviewed change: there is no agent form of `workspace apply`; every change is a preview and a commit.

Window features such as print setup, columns, filters and the Visualizer have no command at all.
