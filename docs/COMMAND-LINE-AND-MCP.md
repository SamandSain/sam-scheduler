# Command line and MCP server

SAM Scheduler has one program, `sam-scheduler`, that does three jobs without the desktop window: a command line for scripts, an agent call (`call`) that takes one JSON request and prints one JSON result, and an MCP server (`mcp`) that lets an AI agent plan with the same operations. All three read and write the same workspace file, so a plan made in the desktop can be read and changed from a script or an agent, and the other way round.

## Connect an AI app to your cloud or shared server

1. Sign in to SAM in your browser or open a shared project in the desktop app. Choose **Tools > Connect an AI Agent** and copy the address. It is your server address followed by `/mcp`, for example `https://team.example/mcp`.
2. In Claude or ChatGPT, add a connector. In Cursor, VS Code or Codex, add an HTTP MCP server. Paste the address, sign in and check the app, return address and account before you allow access.
3. Keep **Read only** for questions and previews. To allow saves, clear it and set the AI app to ask before every save. The app must show the preview first. SAM checks the changes and revision again. Only projects listed under **Admin Preferences > Options > Agents** allow the automatic save tool.

The agent sees the same saved projects as you, within your permissions. Refresh an open project to see a new revision. The agent cannot manage accounts, read files on the server or switch to another server.

For a script or an app that accepts a header, make a named personal token in the same window. Choose its access and an expiry of 1 to 365 days, copy it once and keep it private. Use `Authorization: Bearer <token>` in the app’s protected header settings. Never paste a token into a chat or command. The window shows the prefix, last use and expiry. Choose **Revoke** to disconnect. After a password reset, connect again. Administrators can also select a person in **SAM Accounts** and open **Connected apps**.

For the command line, run `sam-scheduler login https://team.example` and finish in the browser. Use the same address without `/mcp` for `lan` commands or `sam-scheduler mcp --server https://team.example`. Run `sam-scheduler logout` to forget the most recent sign-in, or add the server address to choose one.

## What a workspace is

A workspace is one SQLite file that holds projects. Create one with `sam-scheduler workspace create plans.db`. Every change to a project saves a new revision, and the earlier revisions stay available (`workspace history`, `workspace restore`).

Two steps for every change that saves: the first run of a command that changes a workspace, a project or a saved record shows what would change and an approval code and saves nothing; the same command repeated with `--approve CODE` added at the end saves exactly that, and only if nothing moved in between. The first run runs every check the save runs, so a Preview that passes is a save that passes. This covers `delete-layout`, `delete-report`, `save-layout` (new and replace), `select-layout`, `reset-layout`, `save-report` (new and replace), `set-constraints`, `save-performance`, `clear-performance`, `clear-leveling`, `apply-eps`, `apply-portfolios`, `apply-obs`, `group-leveling-options`, `capture-baseline`, `assign-baseline`, `remove-baseline`, `restore-baseline`, `import-baselines`, `restore`, `restore-project`, `import`, the import commands (`import-msp xml` and `import-msp mpx`, `import-sdef`, `import-xml`) and, as `--approve CODE`, `time-impact --save` (new and `--replace`), `time-impact --delete`, `access check-out`, `access check-in`, `access take-exclusive`, `access release`, `access break` (and their `lan-` forms), `commit-user-preferences`, `health mark`, `health unmark` and `submission-pack settings`. Choosing a layout or a baseline slot is a saved change like any other, so it has the two steps too. So have `workspace apply`, `schedule` (with the code, as `--approve CODE`, it saves what the Preview showed, like `commit-schedule`) and `undo-import`. A change that makes no difference (a `schedule` of a project already scheduled, `select-layout` of the selected layout, a `save-report ... replace` with an identical report) says nothing changed and that no revision was saved. A Preview with no code to approve says so. `submission-pack settings --no-window-analysis` clears a saved Window Analysis choice. Every Preview prints its code as `approval_code` (older scripts may read `preview_sha256` or `approval_sha256`, which print beside it). A word that is not a code SAM printed (64 lowercase letters and digits) is refused in the same words by every command, and a refusal says "Nothing was saved". A command that only writes a new file (the exports other than `export-xer`, `backup`) writes it at once and never overwrites an existing file; only `export-xer` previews its file first.

Restoring a revision whose contents already match the project leaves revision history unchanged. If your User Preferences already match, there is nothing to approve. To see just one command's syntax, use `sam-scheduler workspace list --help` or replace `list` with the command you need. For Schedule, include the time in the data date, for example `sam-scheduler workspace schedule plans.db JOB 2 "2027-03-15 08:00"`.

After an upgrade or a backup restore, check the project list for repaired IDs. A folder step such as `..` becomes `_..`, or `_..-2` if the first ID is taken. Use the listed ID. For a new copy, use the Project ID length set in Admin Preferences. A code such as `U+200B` in an error identifies a hidden character. Retype the ID or path without it.

## Two rules every change follows

1. A change is two steps. A preview shows the exact lines that would change and writes nothing. A commit repeats the preview's approval code (its fingerprint) and saves only if the project is still at the revision you read and the change is still exactly the one previewed. If anything moved, the commit refuses and writes nothing: preview again.
2. A command never overwrites a file. Every file it writes, such as an export, must be new.

## The command line

`sam-scheduler help` prints an overview, `sam-scheduler help all` prints every command with its arguments, and `sam-scheduler help --json` prints every agent operation with its input format and an example. `sam-scheduler version` (or `--version`) prints the program's version. A command with a wrong or missing argument prints only that command's own usage and says that `help all` shows every command; a word that is no command is named as such.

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
        (prints the exact file it would write and an approval code; nothing is written)
    sam-scheduler workspace export-xer plans.db PROJECT_ID 2026-11-28 USD out.xer calculated APPROVAL_CODE
        (writes out.xer, a new file; add `version=22.12` or another XER version before the approval code to choose the version; 22.12, 23.12, 24.12 and 25.12 all name the default "22.12 and later" file)

`context.json` holds the four import choices, for example `{"admin_use_assigned_calendar_conversions": false, "automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false}`. The encoding is `utf8` or `windows1252`; see [Letters of an XER](#letters-of-an-xer) for other letters.

`calculated` exports the dates of the last Schedule; `inputs` exports only what a planner entered. The export date is `YYYY-MM-DD` and the currency a three-letter code such as USD. For a project that came in from a file, the file keeps its own export date and currency: SAM still checks the two you give and says in the preview that they are not used.

Check the encoding in the XER export report before opening the new file. If an ID or name contains characters that Windows-1252 cannot represent, SAM writes the whole project file in UTF-8 and reports `utf8`.

An XER holding a project that is already in the workspace (a second update of it) is refused by `import-xer`, and the message names the command that lets you choose. `import-xer-actions` takes one more file, CHOICES.json, that says what to do with each stored project:

    sam-scheduler workspace import-xer-actions plans.db update2.xer windows1252 context.json CHOICES.json
        (prints the preview and an approval code; nothing is saved)
    sam-scheduler workspace import-xer-actions plans.db update2.xer windows1252 context.json CHOICES.json APPROVAL_CODE

CHOICES.json maps each project ID to `create_new` (adds a copy named ID-1, then ID-2), `replace` (saves a new revision; the old one stays in Revision History) or `exclude`, for example `{"MGCC": "replace"}`. A project with no choice is created, or refused when its ID is stored.

### What an incoming file must pass

Every way a schedule file comes in (the desktop, the command line, the agent and the shared server) runs the same checks, so a file that `inspect-xer` refuses is refused by an import too:

* The XER's release stamp must be one SAM recognises: 1.0, 5.0 through 23.12 (release numbers 0 to 12), and every month from 24.1 through 40.12. After a release from 5.0 onward, numeric patch and build numbers are allowed. SAM reads `22.12.1` as `22.12` and notes this during import. SAM refuses `22.13` and `99.9`.
* A file declared `utf8` that holds a byte that is not valid UTF-8 is refused, and the message names the line. Declare `windows1252` only for a file that really is in that encoding. A UTF-8 byte order mark tells the importer to use UTF-8, including for `workspace obs-from-xer`. For `inspect-xer`, choose `utf8` for a marked file.
* A file that stops before its last line is refused, and the message says it may be cut off and where it stops (the line and the table).
* Size: `inspect-xer` reads files up to 128 MiB; every import path accepts an XER up to 256 MiB and an XML (plain or in a .zip) up to 128 MiB.
* A file that does not exist, or a request file that is not valid JSON, is named in plain words.

Command families and what they do:

| Family | What it does |
| --- | --- |
| `workspace ...` | Everything on a local workspace file: projects, activities and relationships, calendars, resources, codes, baselines, schedule, leveling, reports, import and export, backup and restore. |
| `lan ...` | The same work on a shared SAM server, with the saved sign-in (`lan sign-in ORIGIN USERNAME`, once; for a script add `--password-file FILE` or `--password-stdin`, so the password is never on the command line). `lan import-file` puts a project file on the server (see "Putting a project on the shared server"). |
| `call OPERATION REQUEST.json` | One agent operation: JSON in, JSON out. The result is `{"ok": true, "data": ...}` or `{"ok": false, "error": {"code", "class", "message"}}`. Exit code 0 ok, 2 invalid, 3 not found, 4 conflict, 5 refused, 6 failed. |
| `batch CONFIG.json LOG.json` | A list of XER imports and exports run unattended, with a log of every job. |
| `access`, `offline`, `merge`, `planner`, `project-copy`, `reflection-project`, `connection-settings` | Project check-out, offline editing of a shared project, record merging, planner profiles, copying projects, reflections and connection settings. |
| `calculate`, `inspect-xer`, `copy-xer`, `compare`, `hash` | File tools that work on a file without a workspace. |

Exit codes: 0 success or match; 1 mismatch; 2 invalid input, file error or refused change; 3 blocked; 4 a report holds errors.

### Letters of an XER

An XER does not say in which letters it is written. SAM reads UTF-8 when the file is that, and otherwise recognizes the letters by the names in it: a file with Persian, Cyrillic, Turkish or Chinese names comes in with its own names, also when `windows1252` was given. The import notes say what was read. SAM keeps the project as Unicode from then on.

With only a few names in the file the letters can be taken for others. Then name them. `bring`, `convert` and `lan bring` take `--encoding NAME`, `lan import-file` takes `encoding=NAME`, and the program asks for it under **File encoding** in **File > Import**:

| Name | Letters |
|---|---|
| `western` | Western European (Windows-1252), without recognizing anything |
| `windows1250`, `windows1257` | Central European, Baltic |
| `windows1251` | Cyrillic |
| `windows1253`, `windows1254`, `windows1255` | Greek, Turkish, Hebrew |
| `windows1256` | Arabic and Persian |
| `windows874` | Thai |
| `gb18030`, `big5` | Simplified Chinese, Traditional Chinese |
| `shift_jis`, `euc_kr` | Japanese, Korean |

### Importing safely: automatic backups and Undo Last Import

Every import into a workspace (a new project, a replace, an update from a workbook) first writes a checked copy of the whole workspace to `backups\automatic\` beside the workspace file, named with the workspace's ID, the time and what it was before (for example `plans-1a2b3c4d-20261129-221500-before-an-import.sambackup`), and keeps the newest ten of that workspace (judged by the ID inside each file, so two workspaces with the same file name in one folder never remove each other's copies; older copies named without an ID are listed and never removed). A change to the workspace-wide dictionaries makes the same copy first. An import also writes `last-import-` and the first eight characters of the workspace's ID, then `.json`, there: the file, the time (on this PC's clock) and each project it added or replaced. Each workspace has its own record, so two workspaces in one folder never share one, and Undo Last Import never reads another workspace's record.

**Files and names.** Every file SAM writes (an export, a backup, a report, a saved analysis, a pack) is first written under a temporary name beside it and given its own name only when it is complete, so a program stopped half way leaves no partial file under the final name (a leftover `.partial` file can be deleted). An existing file is never replaced. SAM refuses a name Windows reserves for a device (`CON`, `PRN`, `AUX`, `NUL`, `COM1` to `COM9`, `LPT1` to `LPT9`, with or without an extension), a colon anywhere but right after the drive letter (it would write into a hidden part of an existing file), a name that ends with a dot or a space, and right-to-left override or other hidden text-direction characters; a saved name may use letters, digits, spaces, dashes, underscores, dots and round brackets. A backup is one file (no `-wal` or `-shm` file beside it). Every JSON or text file SAM reads (a request, a review, a context, a password file, a settings file) may be plain UTF-8, UTF-8 with a byte-order mark or UTF-16 with a byte-order mark, so a file saved by Windows PowerShell (`>`, `Set-Content`, `Out-File`) reads the same.

**Times.** A time SAM stores in a saved record (a mark, a saved analysis, a pack's packed time, a shared record) is UTC and says so (`2026-12-19 07:02 UTC`); the time in a backup's file name is UTC too. A time shown in words for the person (the Undo Last Import question) is this PC's own clock and says so.

    sam-scheduler last-import plans.db
        (the most recent import Undo Last Import can take back, or null)
    sam-scheduler undo-import plans.db
        (a preview: what would be removed or put back, and an approval code; exit code 2 with the reason when it is refused)
    sam-scheduler undo-import plans.db APPROVAL_CODE
        (does exactly that preview; one new revision per restored project, after a fresh automatic backup)

A project the import added is removed. A project it replaced gets its revision from before the import back, saved as a new revision on top, so the undo is itself in Revision History. The undo is refused, in plain words, once anything has changed one of those projects since the import, and it is done once. The responsible-manager (OBS) elements an import added stay. The desktop app has the same thing as File > Undo Last Import, which asks first.

An XER read with the wrong encoding is not garbled: a file that is valid UTF-8 and holds accented letters is read as UTF-8 even when `windows1252` is given, and a file declared `utf8` that is not valid UTF-8 is refused; the import notes say which. A line that starts no record (a line break inside a note) is read as the rest of the value before it, joined with a line break, and counted in the notes.

### Backups

`sam-scheduler workspace backup plans.db plans-backup.db` writes a checked copy of the whole workspace (its projects and every saved analysis, mark, submission record and setting) to a new file. `sam-scheduler workspace backup-rotate plans.db FOLDER 2` writes a new backup into FOLDER and removes this workspace's older ones, keeping the newest two (FOLDER must already exist; it can be written with a relative or a full path). Each backup carries its workspace's ID in its name, so two workspaces named plans.db can share a folder and never remove each other's backups. Backups made by an older SAM Scheduler, which have no ID in the name, are left in place and the output says how many.

## Convert many files at once

To turn many files into another format at once, name the files or a folder. No workspace is needed, and the files you name are not changed:

    sam-scheduler convert FOLDER --to xer --folder NEW_FOLDER --log log.json
    sam-scheduler convert plan.xer --to mpp

`convert` reads `.mpp`, `.mpx`, `.xml`, `.xer` and `.schd` files and writes `mpp`, `xml` or `xer`. SAM calculates each project first. The log says for each file what was left out and which activities have other dates than in the file. A file that is there already is never written over; one that cannot be converted is named, and the others go on.

## The agent call

    sam-scheduler call activities.list request.json --workspace plans.db
    sam-scheduler call activities.add.preview add.json --workspace plans.db
    sam-scheduler call activities.add.commit commit.json --workspace plans.db

With `--workspace`, `--server`, `--out-dir`, `--in-dir`, `--host` the call can reach only what they name; `--read-only` refuses every commit. A commit request is `{"fingerprint": ..., "lines": ..., "request": the preview's request}`.

## The MCP server

    sam-scheduler mcp --workspace plans.db --out-dir exports --in-dir incoming

The agent reaches only the workspaces and servers it is started with. Exports go only into `--out-dir` folders, imports read only from `--in-dir` folders, and `--read-only` allows no commit.

The quickest way to set it up is in the desktop app: Tools > Connect an AI Agent... shows the entry below filled in for the open workspace, with the program's full path, and Copy puts it on the clipboard and creates the export and import folders.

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

Where each AI app takes the entry (checked against each maker's setup pages on 4 Dec 2026; Tools > Connect an AI Agent... gives the entry in the chosen app's form):

| AI app | Where the entry goes | Form | Afterwards |
|---|---|---|---|
| Claude (desktop app) | Settings > Developer > Edit Config: `%APPDATA%\Claude\claude_desktop_config.json` (Windows), `~/Library/Application Support/Claude/claude_desktop_config.json` (Mac) | JSON `mcpServers` | Quit Claude completely and start it again |
| Claude Code | `claude mcp add --transport stdio --scope user sam-scheduler -- PROGRAM mcp ...` in a command prompt | command | New session; `/mcp` shows SAM |
| ChatGPT desktop app, Codex app, CLI and editor extension | Settings > MCP servers > Add server > STDIO, or `~/.codex/config.toml` (`%USERPROFILE%\.codex\config.toml` on Windows), shared by all of them | TOML `[mcp_servers.sam-scheduler]`; `startup_timeout_sec = 30` | Save and restart |
| VS Code with GitHub Copilot | `~/.copilot/mcp-config.json`, or Customizations > MCP Servers | JSON `mcpServers` with `"type": "stdio"` | Accept the trust question |
| Grok Build (formerly Cursor) | `~/.cursor/mcp.json` | JSON `mcpServers` with `"type": "stdio"` | Turn SAM on under Customize |
| Devin Desktop (formerly Windsurf) | Customize > MCPs > This computer | JSON `mcpServers` | Turn SAM on in the same list |
| Gemini CLI | `~/.gemini/settings.json` | JSON `mcpServers` | Trust the folder (`gemini trust`) |
| Antigravity | `~/.gemini/config/mcp_config.json` | JSON `mcpServers` | Restart in the `/mcp` panel |



What the server offers:

* One tool for every read and every preview in `help --json`, named `sam_` and the operation with dots as underscores, for example `sam_activities_list`, `sam_activities_add_preview`, `sam_schedule_preview`. Each has a plain description and an input schema. Reads and previews write nothing.
* `sam_commit` saves exactly a preview: send the preview's fingerprint and its lines, with the same request. A person approves every `sam_commit` (the tool asks the client to confirm every call).
* In this version the list holds 182 tools by default: 181 reads and previews, and `sam_commit`. `sam_commit_without_asking` is a 183rd only while an administrator has named projects for it.
* `sam_commit_without_asking` is off by default. It is listed only while an administrator has named projects in SAM's Admin Preferences (Options, Agents), and it saves a preview without a person's approval only on those named projects; on every other project it refuses and writes nothing (use `sam_commit` there). With nothing named, the tool does not exist, and `--read-only` removes both commit tools.
* Resources: `sam://registry`, `sam://local/projects`, `sam://local/projects/ID` and `sam://local/projects/ID/activities` (a page at a time; `offset`, `limit` and `wbs` narrow it).

Results are `{"ok": true, "data": ...}`. Errors are tool errors carrying `{"ok": false, "error": {"code", "class", "message"}}` with stable codes such as `revision_conflict`, `preview_mismatch`, `invalid_request`, `invalid_edit`, `not_found`, `not_allowed` and `no_change`.

### Operations on the workspace as a whole

Each of these is a preview and a commit like the others (the commit is approved by a person), and each says in its description what it replaces or removes. The names below are the operations; the MCP tool for a change is `sam_` + the name + `_preview` (for example `sam_eps_change_preview`), followed by `sam_commit`:

* `eps_change`, `portfolios_change`, `obs_change`: edit the project structure, the portfolios and the OBS (read them with `projects_eps`, `projects_portfolios`, `projects_obs`). The preview rehearses the change on a scratch copy of the workspace and lists every node and setting that changes.
* `projects_copy`: copy a project into a new one (the lines say what the copy carries and what stays with the source). `projects_delete`: remove a project, all its stored revisions, its EPS placement and its calendar bindings; it cannot be undone and is refused while the project is locked or other projects link to it.
* `projects_restore`: put a project back to an earlier revision, saved as a new revision on top (the history keeps what it replaces). `projects_restore_from_backup`: replace a project with the one in a backup file (from an `--in-dir` folder), or add it as a new project. `workspace_backup`: write a verified backup of the whole workspace to a new file in an `--out-dir` folder; nothing in the workspace changes.
* `imports_last` (read) and `imports_undo_last` (preview and commit): the most recent import into the workspace, and taking it back as File > Undo Last Import does (see Importing safely above). It is refused, with the reason, when a project it saved has changed since.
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

Every tool that takes a list of changes names, in its description, each change with its fields: `copy_calendar {source_id: text, new_id: text}`. A `?` after a name means the field may be left out. A change that is refused says the same beside the reason, so the next try can be right.

Always give `expected_revision` as the project's revision from `sam_projects_list`, and after a `revision_conflict` or `preview_mismatch` read again and preview again.

## Window Analysis

Window Analysis shows, for every period between two schedule updates, how far the forecast finish moved, which activities on the longest path moved it, and how much of the move came from progress and how much from the planner's own revisions (the half-step split). It reads the updates and never changes them.

    sam-scheduler window-analysis --update UPDATE-01.xer --update UPDATE-02.xer --update UPDATE-03.xer --milestone A2900 --out WINDOWS-1.html

Options: `--update FILE` (repeat; MPP, XER or XML, or a ZIP of one), `--workspace DB --project ID` with `--current`, `--revision N` and `--baseline ID` for a workspace project's saved states, `--milestone ID` (also measure this finish), `--calendar-days` or `--calendar ID` (movement is counted in working days of each window's project default calendar unless one of these is given), `--no-half-step`, `--use-file-dates` (use each file's own dates as they are: no recalculation and no split), `--near DAYS` (default 15), `--name NAME`, `--window-end-date YYYY-MM-DD` and `--window-end-milestone ID` (windows run from the first update to each chosen end instead of between each pair of updates), `--import-context CONTEXT.json` (the four import choices an XER cannot carry; all off if left out) and `--out NEW_FILE`. The new file ends in `.json` (the report), `.html` (one page with the window table, the step chart and each window's detail) or `.xlsx` (one sheet per section). A file that exists is never overwritten. The PDF report is made by the desktop.

Each update is recalculated by SAM at its own data date with its own saved schedule options, and the file's own dates are kept beside SAM's: every difference is a row on that update's checks. Two updates at the same data date, or of different projects, are refused with the reason, naming the files.

The agent operation is `window_analysis.run` (area reports, local workspace, read only). Its request is `{"workspace": DB, "request": {"updates": [{"source": {"kind": "file", "path": ...}}, ...], "settings": {...}}}`; a source is a file, a workspace revision (`{"kind": "revision", "project_id", "revision"}`) or a baseline. It returns the same report JSON as `--out FILE.json`. A restricted agent reads update files only from its `--in-dir` folders.

## Time Impact Analysis

Time Impact Analysis shows what one event does to the finish. The event's new activities and the ties that put them into the schedule (the fragment) are inserted into a copy of the last update before the event. SAM calculates the copy at the update's data date with the update's own saved options, without and then with the fragment. The result is the finish without and with, the delay in working days, the float the fragment used, the milestones moved and the driving path through the event. The update is only read: a file is never written, and a workspace project is copied in memory.

    sam-scheduler time-impact --update NYPS-U04.xer --event "Revised pump specification (RFI 118)" --notice 2027-05-12 --fragment fragment.json --out NYPS-TIA1.html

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

Options: `--update FILE` (MPP, XER or XML, or a ZIP of one) or `--workspace DB --project ID` with `--revision N` or `--baseline ID` (no choice reads the project's current state), `--event NAME`, `--notice YYYY-MM-DD`, `--fragment FILE.json`, `--milestone ID` (repeat; none measures every milestone), `--calendar ID` (the calendar working days are counted on; default the update's), `--name NAME`, `--import-context FILE.json`, `--out NEW_FILE` (`.json`, `.html`, `.xlsx` or `.pdf`; it must not exist), `--save NAME` with `--workspace DB` and optional `--note TEXT` (repeat) and `--replace`. A name that is already saved is refused ("... so nothing was saved") unless `--replace` is given. `--save` (new or `--replace`) and `--delete` show what would be saved or lost and an approval code and change nothing, and the same command with `--approve CODE` does it. `sam-scheduler time-impact --list --workspace DB`, `--open NAME --workspace DB [--out NEW_FILE]` and `--delete NAME --workspace DB [--approve CODE]` work on the saved analyses, which are kept inside the workspace file (a backup carries them). Opening one names a source that has changed since it was saved.

Delay is the working days from the finish without to the finish with (positive is later). Added is the length in working days of the longest chain through the fragment's own activities. Float used is added minus delay, never below 0 nor above added. A fragment that cannot be calculated is refused with every reason in plain words: an ID already in the update, a tie to an unknown activity, a loop, an empty fragment, a bad tie type or duration. The command exits 2 and writes nothing. A `.pdf` file given to `--out` is the printed report, written by the command line as well as by the desktop.

The agent operations are `time_impact.run` (area reports, local workspace, read only), `time_impact.list_saved` and `time_impact.open_saved`. The request of `time_impact.run` is `{"workspace": DB, "request": {"update": {"kind": "file", "path": ...}, "event": ..., "notice_date": ..., "fragment": {...}}}`, with the same fields as the command line, and it returns the same JSON as `--out FILE.json`. `time_impact.save` and `time_impact.delete` are reviewed changes of the saved analyses (Preview, then Commit with the Preview's fingerprint and lines), as `--save NAME [--note TEXT]` and `--delete NAME` make them: `time_impact.save` takes `{"name": NAME, "request": {...the run's request...}, "notes"?: [TEXT]}`, calculates the analysis and lists what it keeps (and the saved analysis of that name it would replace); `time_impact.delete` takes `{"name": NAME}` and lists the analysis it removes. The Commit writes or deletes only if the result and the saved file are still what the Preview showed; nothing is saved when the fragment cannot be calculated.

## SDEF export

Use `workspace export-sdef DB ID NEW_SDEF` or `lan export-sdef SERVER_ORIGIN PROJECT_ID NEW_SDEF` to write the current schedule to a new file: schedule the project first, because the file holds its early and late dates and its float, beside the costs and the standard's activity codes. The result names the codes the project lacks and counts what SDEF has no place for. Baselines stay in SAM. The result counts them in `baselines_left_out`. Accepted leveling and unsupported schedule data still stop the export.

## Excel progress sheet

The progress sheet is an Excel workbook the field fills in with actual dates, remaining days and notes, and SAM reads back. Export writes a new file, preview reads a sheet and changes nothing, apply stages the sheet's changes through the same Preview and Commit every reviewed edit uses.

    sam-scheduler progress-sheet export DB PROJECT_ID NEW_FILE.xlsx [--by YYYY-MM-DD | --all | --activities ID,ID,...] [--one-sheet] [--percent] [--no-actuals] [--no-notes]
    sam-scheduler progress-sheet preview DB PROJECT_ID SHEET.xlsx [--data-date DATE] [NEW_PREVIEW.json]
    sam-scheduler progress-sheet apply DB PROJECT_ID SHEET.xlsx [--data-date DATE] [PREVIEW_SHA256] [--full-json]

Export: the unfinished work starting within three weeks of the data date (or by the date given, all of it, or the IDs named), one sheet per WBS element for each foreman (`--one-sheet` for one), with Activity, Activity Name, Planned Start and Planned Finish, then the shaded, unlocked cells to fill: Actual Start, Actual Finish and Remaining (days), and `% Complete` and Notes when chosen. The sheets are protected without a password so the rest stays as it is. A heading says what to fill, the last row names the project and a hidden sheet `SAM` holds the fingerprint (project ID and name, data date, revision, export time, column map). Cells SAM already knows are filled in, so a sheet handed back untouched changes nothing. The file is never written over an existing one.

Preview: refuses a workbook without the fingerprint or from another project, in plain words. A different data date is a "needs you" note and the rows are still read. Each filled cell is unchanged, changes (an actual finish makes Remaining 0 and the status Completed; an actual start makes it In Progress), needs you (a value that cannot be read, an actual finish without a start, a finish before the start, remaining below 0, a date after the data date, a milestone with resource assignments, whose progress is entered with its assignment hours) or not read (an activity that is not in the project). Starting or finishing before a predecessor allows is still a change, flagged out of sequence. Blank cells are never read. A resource-loaded activity that the sheet starts or finishes takes its assignments along: each assignment without its own actual start takes the activity's, a finished activity's assignments take its actual finish and have no remaining units, and one set back to Not Started loses its assignments' actual dates and has its planned units again; a new Remaining Duration moves each assignment's remaining units by the activity's duration type (Fixed Units/Time and Fixed Duration and Units/Time keep the units per hour and the units follow; Fixed Units and Fixed Duration and Units keep the units and the units per hour follow); the preview says so in one line per activity (`assignment_dates`: "BA-P1-10: 1 resource assignment takes the activity's actual start, 07-May-12."). The same rule applies to every activity progress edit (`activity_progress`, `assigned_activity_progress`, Apply Actuals, Update Progress). Exit 2 for a refused sheet.

Data date: when the sheet holds actual dates after the project's data date, the preview names the data date it suggests (`suggested_data_date`: the sheet's own "progress to" date when it covers every actual, else the day after the latest actual). `--data-date DATE` (preview and apply; the MCP `data_date` field) reads the sheet against that new data date, so those rows become ordinary changes (dates after the new data date still need you), and apply moves the project's data date there first, in the same change, before the actuals.

Apply: without `PREVIEW_SHA256` it prints a short summary and the approval code and writes nothing; with the code it saves exactly that and says which revision the project is now at. `--full-json` also prints the whole project as JSON (long). The activities take the sheet's actual dates, remaining duration and status through the ordinary progress edit, % Complete as the Physical % Complete, and each note goes into the activity's Notebook under the topic Progress (added under an existing Progress note). Run Schedule (F9) afterwards.

Agent operations (area exchange): `progress_sheet.export.preview` and `.commit` write the new file (the request is `{"file", "activities"?: {"kind": "starting_by", "date"} | {"kind": "all_unfinished"} | {"kind": "given", "ids": [...]}, "one_sheet_per_wbs"?, "columns"?: {"actuals", "percent_complete", "notes"}}`); `progress_sheet.preview` (a read, `{"file"}`) returns the same preview JSON as the command line; `progress_sheet.import.preview` and `.commit` (`{"file"}`) stage and save the changes (the operation names are `progress_sheet.import.preview` and `progress_sheet.import.commit`; the older `progress_sheet.apply.*` names are not used). A restricted agent reads sheets only from its read folders and writes only to its export folders.
## Schedule Reports

Six reports a scheduler prints for a progress update or a submission, from the project as saved with its last Schedule (the same reports the desktop's Tools > Schedule Reports window runs): Look-Ahead, Progress This Period, Critical Activities, Milestones, Baseline Variance, and Open Ends and Constraints. Nothing is written into the project.

    sam-scheduler schedule-report look-ahead --workspace NYPS.db --project NYPS-U04 --weeks 3 --paper "A3 landscape" --out NYPS-lookahead.pdf
    sam-scheduler schedule-report variance --workspace NYPS.db --project NYPS-U04 --out NYPS-variance.json

Options: the report (`look-ahead`, `progress`, `critical`, `milestones`, `variance`, `open-ends`), `--workspace DB --project ID`, `--out NEW_FILE` (.pdf, .html, .xlsx or .json; the file must not exist), `--weeks 3|6` or `--from DATE --to DATE` (YYYY-MM-DD), `--no-wbs-groups`, `--no-bars`, `--all-work`, `--baseline-bars`, `--float-days N` (Critical Activities, default 10) and `--paper` (A3, A4, Letter or Tabloid, landscape or portrait; default A3 landscape). Variance is counted in working days of the project's default calendar and is negative when the activity is later than its baseline. Baseline Variance and Milestones read the project baseline; without one, Baseline Variance says so and stops. Progress This Period starts after the data date of the last recorded submission (the project's submission records in the workspace file; that day was already reported) unless `--from` is given, and a `--from` date counts: a start or finish on that day is in the period. Open Ends and Constraints shows the reasons marked deliberate in Schedule Health (kept inside the workspace file).

The agent operation is `schedule_report.run` (area reports, read only). Its request is `{"workspace": DB, "project": ID, "kind": "baseline_variance", "period": {...}?, "group_by_wbs"?, "bars"?, "only_unfinished"?, "baseline_bars"?, "critical_float_days"?}` and it returns the same JSON as the command line's .json output.

## What an agent cannot do

* Change the shared server's accounts, passwords or other administration.
* Use passwords or tokens in any argument.
* Reach any database other than SAM's own workspace database or a shared SAM server.
* Apply an unreviewed change: there is no agent form of `workspace apply`; every change is a preview and a commit.

Window features such as print setup, columns, filters and the Visualizer have no command at all.


## Schedule Health

Schedule Health runs the 14 standard schedule checks on a project: what passes, what fails, which activities or relationships cause each failure, how to fix it, the critical path test, the critical path length index, review items (dangling ends, start-to-finish links, level of effort with a side open, out-of-sequence progress) and the planner's deliberate marks. It reads the project and changes nothing in it. The command line, the agent and the desktop's Export give the same JSON.

* `sam-scheduler health (--workspace DB | --server ORIGIN) --project ID [--settings SETTINGS.json] [--out NEW_FILE] [--no-items] [--no-fix] [--no-review]` prints the report as JSON, or writes a new .json, .html, .xlsx or .pdf file (never overwrites). `--settings` is a Check Schedule settings file; left out, the project's saved Check Schedule settings are used. A target left at Check Schedule's default means the limit of the published 14-point standard (docs/SCHEDULE-HEALTH.md).
* `sam-scheduler health marks --workspace DB --project ID` lists the deliberate marks and whether each marked item still fails.
* `sam-scheduler health mark --workspace DB --project ID --check N (--activity ID | --predecessor ID --successor ID --type FS) --reason TEXT` marks an item that the check lists as failing; the reason is required. `health unmark` with the same item (no reason) takes it back. Both show what would change and an approval code first and save nothing; repeat the command with `--approve CODE` to save exactly that. Marks are kept inside the workspace file, never in the project; a marked item is still counted and every output shows it as deliberate with the reason.
* Agent: `schedule_health.run` and `schedule_health.marks` are reads (local or shared). `schedule_health.mark` and `schedule_health.unmark` are reviewed (Preview, then Commit) with the file effect: they write only the marks, which are kept inside the workspace file.

A check that cannot be counted (it needs a baseline, the project has not been scheduled, there is no finish target) says why and is neither a pass nor a fail.

## Submission Pack

The Submission Pack builds the month's package from one update into a folder: the schedule file (XER, in the version chosen), the Schedule Health report (PDF), the changes since the last submission (PDF and Excel: every added, deleted and changed activity, relationship, duration, constraint, calendar and progress value), the layouts printed to PDF, the chosen Schedule Reports in one PDF, a narrative draft (Word) with the facts filled in (finish movement, the longest path's first activities, the health summary and fails, the milestones) and "[Write here: ...]" lines where the planner writes, a saved Window Analysis when chosen, `<short name> contents.txt` (each file, its size and SHA-256, and a line for the .zip) and, when chosen, one .zip holding the files and contents.txt. A failing Schedule Health check warns and never blocks. The project is never changed. The pack never overwrites: when a file it would write exists in the folder, the build is refused and the file is named.

The pack records itself as the submission the next one compares against: as a record inside the workspace file (name, data date, packed time, folder, every file with its SHA-256) with a copy of the pack's XER. The project's choices are kept in the workspace too (Schedule Reports' "Add to Submission Pack" writes the chosen reports there). A backup or copy of the workspace carries both.

* `sam-scheduler submission-pack build --workspace DB --project ID [--folder DIR] [--name NAME] [--compared-with SUBMISSION | --first] [--no-xer] [--xer-version V] [--no-health] [--no-changes] [--no-layouts] [--layout NAME ...] [--no-reports] [--reports milestones,variance,critical] [--no-narrative] [--window-analysis NAME] [--no-zip] [--preview]` builds the pack (or, with `--preview`, lists the files it would write and writes nothing). The name defaults to the next number and the data date's month ("UP04, May 2027"), the comparison to the last recorded submission, the folder to `Submission Packs/<project id>/UP04` beside the workspace.
* `sam-scheduler submission-pack list --workspace DB --project ID` lists the recorded submissions as JSON.
* `sam-scheduler submission-pack settings --workspace DB --project ID [pack choices]` shows the project's pack settings, or saves the choices given.
* Agent: `submission_pack.list` is a read. `submission_pack.build` is reviewed (Preview, then Commit) with the file effect: the Preview lists the folder and every file, the Commit writes them and records the pack. It takes the same choices as the command line (`name`, `folder`, `compared_with`, `first`, `xer`, `xer_version`, `health`, `changes`, `layouts`, `reports`, `report_kinds`, `narrative`, `window_analysis`, `zip`). A restricted agent writes only inside its export folders. The command line and the agent give the same file list. The layouts are printed to PDF by the desktop; a pack built from the command line or by an agent lists them as "printed by the desktop" in contents.txt.

Several layouts: the desktop's Submission Pack lists the project's saved layouts with a tick each and prints every ticked layout to its own PDF, "<project ID> - <layout name>.pdf" (the whole project, with the layout's own page setup); with none ticked it prints the layout the Activities view shows, as before. The ticked layouts are kept in the pack settings (`layout_names`) so next month's pack ticks the same ones; a kept layout the project no longer has is left out, with a note. The command line and MCP cannot print: `--layout NAME` (repeat it) and the MCP field `layout_names` choose the layouts to remember, refuse a name the project does not have, and list each one in contents.txt and the pack's notes as printed by the desktop.

## Shared records (a project on SAM's shared server)

The 0.4 features keep their records inside the local workspace file, in its own database: Schedule Health's deliberate marks, saved Time Impact Analyses, saved Window Analyses, and the Submission Pack's records, with the copy of the submitted schedule, and pack settings. Because the records are in the workspace file, `workspace backup`, `workspace backup-rotate`, the desktop's Back Up Workspace, the agent's `workspace.backup`, a restore from a backup and a copy of the file all carry them, and two workspace files in one folder never share them. A workspace made by an earlier SAM Scheduler kept these as JSON files in folders beside it (`schedule-health`, `time-impact`, `submissions`, `window-analyses`): the first time this SAM Scheduler uses such a workspace it copies them into the workspace file once (only for a project that has no record of that kind yet), says so in plain words (the command line prints it on its error output, the workspace keeps the note), and leaves the old folders untouched so an older SAM Scheduler still reads them. Two workspace files that shared one folder each receive the same old records once; from then on they are separate. The kinds of record are the same in the local and shared stores (a Window Analysis is local only). A local workspace keeps a body up to 256 MB and a schedule copy up to 512 MB; the shared server keeps 2 MB and 10 MB. On a project on the shared server those records live on the server instead, so the whole team sees them: one scheduler marks an item deliberate, records UP04 or saves an analysis, and the next person sees it. The JSON in both places is the same, so a project can move between them. Everyone who can read the project reads them (a person who cannot see all of the project cannot read them, because a record names activities and a submission holds the schedule); a person who can edit the project's activities writes and deletes them. Each write names the revision it was made from, and one made from an older read is refused: "Someone else changed this since you opened it: ...". Marks are merged instead of refused when two people mark different items. A submission's schedule copy is kept with its record up to 10 MB. Every write and delete is logged on the server (who, what, which revision). The routes are `GET /api/v1/projects/{id}/shared-records[?kind=]`, `GET .../shared-record?kind=&name=`, `POST .../shared-record-write` and `POST .../shared-record-delete`; the client is `sam-lan-client`'s `Client::project_records`.

A shared baseline restore checks for a check-out or another person's exclusive access before offering an approval code. Release the lock or check in the project and request a fresh preview.

## Putting a project on the shared server

An administrator puts a project on the server from a file with one command, in two steps like every other change:

    sam-scheduler lan sign-in https://sam.example NAME --password-file password.txt
    sam-scheduler lan import-file https://sam.example plan.xer context.json encoding=windows1252
        (the preview: nothing is saved, and one approval code, preview_sha256, is printed)
    sam-scheduler lan import-file https://sam.example plan.xer context.json encoding=windows1252 APPROVAL_CODE
        (saves the project; the person who imported it becomes its Editor)

`context.json` holds the four local calculation choices, for example `{"automatic_scheduling": false, "level_during_scheduling": false, "recalculate_assignment_costs": false, "admin_use_assigned_calendar_conversions": true}`. An XER needs `encoding=windows1252` or `encoding=utf8`, or another name of [Letters of an XER](#letters-of-an-xer); a SAM XML file is recognised by its `.xml` name. When the server already holds a project with the same ID, say what to do with it: `replace=ID` saves a new revision of the stored project, `copy=ID` adds the file's project under the next free ID (`ID,ID,...` or `all`). `policy=keep_existing|do_not_import|update_existing` chooses what happens to responsible managers; without it the server's own setting is used. Only an administrator may import. `lan import-source ORIGIN REQUEST.json` is the same import for a request you write yourself. The full steps, with accounts and access, are in docs/SERVER-SETUP.md section 4.

A merge of a project (`merge commit`) saves a calculated project only when the project is set to schedule automatically; otherwise the command prints that the merged project has no calculated dates yet and says to run Schedule.
