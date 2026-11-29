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

## What an agent cannot do

* Change the shared server's accounts, passwords or other administration.
* Use passwords or tokens in any argument.
* Reach any database other than SAM's own workspace database or a shared SAM server.
* Apply an unreviewed change: there is no agent form of `workspace apply`; every change is a preview and a commit.

Window features such as print setup, columns, filters and the Visualizer have no command at all.
