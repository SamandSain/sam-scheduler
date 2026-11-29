# Changelog

All notable changes to SAM Scheduler. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.3.0]

### Added
- Window Analysis (Tools > Window Analysis...): compares a project's schedule updates one period at a time. For every window it shows how far the forecast finish moved, which activity on the driving path moved it, and how much of the move came from progress and how much from changes to the schedule, using the half-step split, which adds up exactly. Driving path, progress and revisions are listed per window; update checks are included. SAM recalculates every update and lists any difference from the file's own dates; the updates are never changed.
- Your own note and cause code per window; saved analyses; export to HTML, Excel and JSON.
- The same from the command line (`window-analysis`) and for an AI agent through MCP (`window_analysis.run`).
- Monthly updates saved as separate projects are recognised as one series.
- Connect an AI Agent (Tools > Connect an AI Agent...): sets up an AI tool that supports MCP. It shows the entry the AI tool needs, filled in for the open workspace or shared server, with the program's full path; Copy puts it on the clipboard and creates the export and import folders. Read only, the one-time sign-in for a shared server, and who approves saves are in the same window.
- New guide: the project documentation.

### Changed
- The project changes report (`project-changes`) handles two relationship types between the same two activities.
- The desktop keeps every fix of 0.2.11.

## [0.2.11]

### Changed
- The command line tool and its MCP tool server are complete for planning work: 162 MCP tools, each described and callable. Every command-line operation an agent needs for planning is also on MCP: planning edits, EPS, portfolios and OBS, copy and delete, backup and restore, reports, the checker, schedule comparison, group scheduling and leveling, and resource copy.
- The command line's help is rewritten in plain words (`help` is a short overview, `help all` lists every command).
- A file that is missing a table a step needs now says so in plain words; refusals say what to do next.
- New guide: the project documentation.
- Enterprise-database tools are no longer offered on MCP.
- The desktop keeps every fix of 0.2.10.

## [0.2.10]

### Changed
- Every test of the program was run and the failures fixed; every window was opened and every button in it pressed by an automatic walk.
- Fill Down (Ctrl+E) and range copy / paste (Shift+Ctrl+C / V) now work in the tables.
- A plain Schedule after Apply Actuals keeps the prices Apply Actuals gave; a second Apply Actuals at the same date says there is nothing to apply.
- Restoring one project keeps its responsible managers.
- The Projects table no longer keeps redrawing while a cell is edited.
- The small window's side column and Details tabs fit (the tabs scroll by arrows); tab pages are framed under their tabs; the Details pane can be dragged taller.
- Check Schedule's Overwrite Existing works.
- Clearer messages in the Import windows.
- Many smaller fixes.

## [0.2.9]

### Changed
- Windows laid out to one set of rules: sized to their contents, fields lined up, grouped in boxes, compact tables.
- Bars, Timescale, Page Setup, Check Schedule, Find, Export, Filters, Columns and the code windows rebuilt.
- Print Setup opens the computer's own printer box.
- The Longest Path filter works after Schedule.
- Many smaller fixes.

## [0.2.8]

### Changed
- Windows rebuilt to one shared layout: sections, bands and forms line up the same way in every window.
- Icons beside commands, stronger grid lines and clearer band colours.
- Group and Sort options in layouts: group levels, alphabetical bands, group totals and grand totals in the layouts report.
- Mac file picker and per-user folders (introduced in the 0.2.7 rebuild) carried forward.

## [0.2.7] - first public release

First release of the open-source project.

### Added
- Native desktop application for Windows and Apple Silicon Macs (`sam-desktop`) with Projects, Activities and Gantt, WBS, Resource Assignments, Resources, Tracking, Reports, Trace Logic, network view and usage views.
- Scheduling engine: forward and backward pass, FS, SS, FF and SF relationships with lag, constraints, calendars, resource-dependent activities, Level of Effort, WBS summaries, progress, float and multiple float paths, resource leveling.
- File exchange: XER and XML import and export with the original source retained, Microsoft Project XML, MPX and XLSX.
- Local SQLite workspaces with backup, restore and checked revisions; optional shared server.
- Command-line tool (`sam-scheduler`) including an MCP tool server for agents.
- Windows installer (`SAM-Scheduler-0.2.7-x64.msi`) and macOS disk image for Apple Silicon (`SAM-Scheduler-0.2.7-macos-arm64.dmg`).

### Known limits
- See [docs/known-differences.md](docs/known-differences.md) for every known difference, with its cause.
