<p align="center">
  <img src="docs/assets/banner.png" alt="SAM Scheduler. The free, open-source scheduler for MPP and XER files." width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="docs/assets/badges/license.svg"></a>
  <a href="https://github.com/SamandSain/sam-scheduler/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/SamandSain/sam-scheduler?include_prereleases&style=flat-square&color=237AA8"></a>
  <img alt="Platform: Windows and macOS" src="docs/assets/badges/platform.svg">
  <img alt="Built with Rust" src="docs/assets/badges/rust.svg">
</p>

<p align="center">
  <a href="https://discord.gg/kwKbaWAy7T"><img alt="Join us on Discord" src="docs/assets/badges/discord.svg"></a>
  <a href="https://www.reddit.com/user/SamandSain"><img alt="Follow us on Reddit" src="docs/assets/badges/reddit.svg"></a>
  <a href="https://x.com/SamandSain"><img alt="Follow us on X" src="docs/assets/badges/x.svg"></a>
  <a href="https://github.com/SamandSain/sam-scheduler/discussions"><img alt="GitHub Discussions" src="docs/assets/badges/discussions.svg"></a>
</p>

<p align="center">
  <b><a href="https://cloud.samandsain.com/">Get SAM Cloud</a></b>
  &nbsp;·&nbsp; <b><a href="https://cloud.samandsain.com/try/">Try it in your browser</a></b>
  &nbsp;·&nbsp; <b><a href="https://github.com/SamandSain/sam-scheduler/releases/latest">Download for Windows</a></b>
  &nbsp;·&nbsp; <b><a href="https://github.com/SamandSain/sam-scheduler/releases/latest">Download for macOS</a></b>
  &nbsp;·&nbsp; <a href="#build-from-source">Build from source</a>
  &nbsp;·&nbsp; <a href="docs/known-differences.md">Known differences</a>
  &nbsp;·&nbsp; <a href="CONTRIBUTING.md">Contribute</a>
  &nbsp;·&nbsp; <a href="https://samandsain.com/software">samandsain.com</a>
</p>

# SAM Scheduler

**SAM Scheduler is free, open-source CPM (critical path method) scheduling software for construction. It opens, edits and saves MPP and XER files.** Open an MPP, XER or XML schedule, see its Gantt chart and critical path, change it, calculate it and save it as MPP or XER. To only look at a file, use it as a viewer: nothing in the file changes.

It is a critical-path scheduler for planners. It runs on your own machine with a local database and needs no account. It is written in Rust, runs natively on Windows and on Apple Silicon Macs, and is released under GPL-3.0. Built by [Sam&Sain Software](https://samandsain.com/software).

<p align="center">
  <img src="docs/assets/screenshot-gantt.png" alt="SAM Scheduler: activities and Gantt chart for a footbridge project, with logic lines and the data date line" width="92%">
</p>
<p align="center"><sub>Activities and Gantt chart, Riverside Footbridge sample project.</sub></p>

## Questions planners ask

### Is there free CPM scheduling software for construction?

Yes. SAM Scheduler is free, open-source CPM (critical path method) scheduling software for construction. It works out the critical path, total float and free float, and it handles calendars, baselines, progress, resources and costs. It runs on Windows, on Mac and in the browser.

### What free software can open, edit and save MPP and XER files?

SAM Scheduler can. It opens an MPP or XER file, lets you change activities, dates and links, calculates the schedule again and saves it as MPP or XER. Your original file stays as it was, and you don't need Microsoft Project.

### Is there a free MPP and XER editor for Mac?

Yes. SAM Scheduler has an app for Macs with an Apple chip. It edits MPP and XER files, recalculates the critical path and saves them again, offline and with no account. On any other Mac it works in the browser.

### Can AI check or change a construction schedule?

Yes. SAM Scheduler has a built-in MCP server, so an AI app can read the schedule, check it and propose changes. Nothing is saved until a person approves it.

## Try it

Install SAM (below), then open the two example updates in [examples](examples): a made-up community centre, one month apart. **File > Import** the 1 March update, then **Tools > Window Analysis** with both updates. SAM shows that the finish moved 10 working days, from 21 June to 5 July 2027, and that the steel shop drawings review drove it.

Nothing to install yet? [Try SAM in your browser](https://cloud.samandsain.com/try/): the same community centre sample opens there, ready to schedule.

## SAM Cloud

Your schedules on any computer, backed up every night and kept in Canada, alone or with your whole team in one schedule. You get a SAM server of your own, and we look after it.

**[Get SAM Cloud](https://cloud.samandsain.com/)** · [Plans and prices](https://cloud.samandsain.com/plans)

The app in this repository stays free and open source, and you can run the same server yourself.

## Why SAM

- **Your file, untouched.** SAM keeps the original bytes of every file it imports. Every export is a new file.
- **Math you can check.** The scheduling engine is open code you can read and run yourself.
- **On your machine.** Projects live in a local SQLite workspace. A shared server is optional.
- **Nothing sent in the background.** No telemetry; SAM connects only to addresses you give it. See [PRIVACY.md](PRIVACY.md).
- **Open about what's left.** Every known difference is listed with its cause in [docs/known-differences.md](docs/known-differences.md).

## What it does

| | |
|---|---|
| **Schedule** | Forward and backward pass, all four relationship types with signed lag, constraints and mandatory dates, calendars and exceptions, resource calendars, Level of Effort and WBS summary activities, progress with retained logic or progress override, total and free float, longest path and multiple float paths |
| **Resources and cost** | Resources and roles, assignments and spreads, rates and dated prices, expenses, cost accounts, baselines and planned value, earned value, resource leveling |
| **Screens** | Projects, Activities with Gantt, WBS, Resource Assignments, Resources, Tracking, Reports, Trace Logic, network view, usage profile and spreadsheet, layouts, grouping and filters, Activity details tabs |
| **Exchange** | Import and export MPP, XER and XML, MSPDI XML, MPX, XLSX, and SDEF. Keep a whole project in one .schd file ([details](docs/SCHD-FILE.md)). Convert a whole folder at once with `sam-scheduler convert`. Bring all your projects in at once, from a folder or a database ([how](docs/BRING-PROJECTS.md)). Add your company's own reports to your build ([how](docs/OWN-REPORTS.md)). Unknown tables and columns are reported, not dropped silently. A file SAM writes as MSPDI XML or MPX comes back with its Activity IDs, links, calendars and dates; MPX has no field for an activity's calendar, so SAM keeps it in a text field its own reader understands ([details](docs/xer-xml-compatibility.md)) |
| **Output** | Print preview, page setup, PDF and report output |
| **Languages** | English, Chinese (Simplified), Dutch, French, German, Indonesian, Italian, Japanese, Korean, Persian, Polish, Portuguese (Brazil), Russian, Spanish and Turkish, in the windows and in the reports ([details](docs/LANGUAGES.md)) |
| **Working together** | Several people in one schedule at the same time, on a shared server: see who is there and what they change, share a project with a link, look back through its history and bring an earlier version back ([details](docs/SHARED-PROJECTS.md)) |
| **Data** | Local SQLite workspaces with backup and restore, checked revisions so a save never silently overwrites another person's edit, optional shared server (PostgreSQL) |
| **Agents** | `sam-scheduler mcp` exposes SAM as an MCP tool server; 182 tools, every Commit is approved by a person |

<table>
  <tr>
    <td width="50%"><img src="docs/assets/screenshot-wbs.png" alt="WBS view: one bar per phase"></td>
    <td width="50%"><img src="docs/assets/screenshot-trace-logic.png" alt="Trace Logic from a selected activity"></td>
  </tr>
  <tr>
    <td align="center"><sub>WBS</sub></td>
    <td align="center"><sub>Trace Logic</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/assets/screenshot-resources.png" alt="Resources window with 13 crews and machines"></td>
    <td width="50%"><img src="docs/assets/screenshot-projects.png" alt="Projects window"></td>
  </tr>
  <tr>
    <td align="center"><sub>Resources</sub></td>
    <td align="center"><sub>Projects</sub></td>
  </tr>
</table>

## Good to know

- SAM runs on 64-bit Windows 10 and 11 and on Apple Silicon Macs. There is no Intel Mac download yet. For Linux there is the shared server (`sam-server-0.5.10-linux-x86_64.tar.zst`), and people there use SAM in the browser from it.
- The installers aren't code-signed yet, so Windows and macOS ask you to confirm the first time you open SAM.
- MPX has no place for an activity's own calendar, so other planners may see every activity on the project calendar.
- A few results can still differ on uncommon setups. They're listed, by cause, in [known differences](docs/known-differences.md).

## Install

1. Open the [Releases page](https://github.com/SamandSain/sam-scheduler/releases/latest).
2. Download `SAM-Scheduler-0.5.10-x64.msi`.
3. Check the SHA-256 against `SHA256SUMS.txt` on the same page.
4. Run the installer. SAM Scheduler appears in the Start menu.

Requirements: 64-bit Windows 10 or 11, and a graphics driver with OpenGL 2.0 or later. The Visual C++ runtime SAM needs is included. The installer is not yet code-signed, so Windows SmartScreen may ask you to confirm.

### macOS (Apple Silicon)

1. Download `SAM-Scheduler-0.5.10-macos-arm64.dmg` from the [Releases page](https://github.com/SamandSain/sam-scheduler/releases/latest) and check its SHA-256 against `SHA256SUMS.txt`.
2. Open the disk image and drag **SAM Scheduler** onto **Applications**.
3. The app is not yet signed or notarized, so the first time you open it macOS will refuse. Open **System Settings > Privacy & Security**, scroll to the message about SAM Scheduler, and choose **Open Anyway**.

Requirements: a Mac with Apple Silicon (M1 or later). Intel Macs are not supported by this download. Shortcuts use the Command key (Cmd+N, Cmd+O and so on).

### SAM Cloud, for companies on Sam&Sain Cloud

Download `SAM-Cloud-0.5.10-x64.exe` (Windows, no installer) or `SAM-Cloud-0.5.10-macos-arm64.dmg` (Mac), open it and sign in once in your browser. Your company's projects are then in **File > Open Project**. Without it, SAM shows nothing about the cloud.

Your first session: **File > Import** an MPP or XER file, review it, press **F9** to schedule, press **F10** to commit, then **File > Export** it as MPP or XER. More in [docs/getting-started.md](docs/getting-started.md).

## Build from source

Prerequisites: Rust 1.99.1 (pinned in `rust-toolchain.toml`; rustup picks it up) and, on Windows, the MSVC build tools.

```powershell
git clone https://github.com/SamandSain/sam-scheduler.git
cd sam-scheduler
cargo build --locked --release -p sam-scheduler -p sam-desktop
```

The desktop app is `target\release\sam-desktop.exe` and the command-line tool is `target\release\sam-scheduler.exe`. `tools\cargo.ps1` is an optional wrapper that keeps all caches and build output under `.local\` in the repository.

The workspace is portable Rust; it builds on Windows and macOS on Apple Silicon. Check that everything compiles with `cargo check --workspace --all-targets --locked`. The shared server (`sam-server`) needs PostgreSQL 17 only if you run it.

Command-line examples:

```powershell
sam-scheduler version
sam-scheduler inspect-xer FILE.xer utf8
sam-scheduler workspace export-xer DB PROJECT_ID 2026-11-26 USD NEW.xer calculated
sam-scheduler workspace export-xer DB PROJECT_ID 2026-11-26 USD NEW.xer calculated APPROVAL_CODE
```

The first export command only shows what it would write and prints an approval code; the second, with that code at the end, writes the new file. Use `inputs` instead of `calculated` to export only what a planner entered.

### Command line and MCP server

`sam-scheduler` works without the desktop window in three ways, all on the same workspace file: the command line (`sam-scheduler help` for a short overview, `help all` for every command, `sam-scheduler version` for the version; a wrong command prints only its own usage), the agent call (`sam-scheduler call OPERATION REQUEST.json`: one JSON request in, one JSON result out) and an MCP server for AI agents (`sam-scheduler mcp --workspace plans.db --out-dir exports --in-dir incoming`).

Every change to a workspace, a project or a saved record is two steps: a preview shows the exact lines that would change and writes nothing, then a commit repeats the preview's approval code and saves only if the project is still at the revision you read. A command never overwrites a file; every file it writes must be new. The MCP server reaches only the workspaces and folders it is started with, offers a tool for every read and every preview (181 tools, each with a plain description), and one commit tool (182 in all) that a person approves every time. An agent can import, schedule, edit through a reviewed preview, report, compare, level, back up and export.

The full guide, with an example agent session, the tool list and the error codes, is [docs/COMMAND-LINE-AND-MCP.md](docs/COMMAND-LINE-AND-MCP.md).

Run `sam-scheduler help` for the full list. Code layout: crates `domain`, `engine`, `exchange`, `storage`, `commands`, `compare`, `agent`, `lan-client`; apps `desktop`, `cli`, `server`, `web`, `cloud`, `check`.

## Documentation

| | |
|---|---|
| [Getting started](docs/getting-started.md) | install, first import, schedule and export |
| [Window Analysis](docs/WINDOW-ANALYSIS.md) | compare a project's schedule updates one period at a time: where the forecast finish moved and why |
| [Schedule Health](docs/SCHEDULE-HEALTH.md) | the 14 standard schedule checks, what to fix first, the critical path test |
| [Schedule Reports](docs/SCHEDULE-REPORTS.md) | look-ahead, progress this period, critical activities, milestones, baseline variance, open ends and constraints |
| [Submission Pack](docs/SUBMISSION-PACK.md) | the month's submission in one zip: file, health report, changes since the last one, reports, narrative draft |
| [Excel progress sheet](docs/PROGRESS-SHEET.md) | send progress to the field in Excel and bring it back through Review Changes |
| [Progress by phone](docs/PROGRESS-BY-PHONE.md) | ask the site with a link that opens on a phone, no app and no account |
| [Time Impact Analysis](docs/TIME-IMPACT-ANALYSIS.md) | what one event does to the finish, and what drives it |
| [The .schd file](docs/SCHD-FILE.md) | a whole project in one file, and what is inside |
| [Working together](docs/SHARED-PROJECTS.md) | several planners in one shared project: sign in, history, who may edit, exclusive access, saves that never overwrite |
| [Exercises for a class](docs/CLASS-EXERCISES.md) | give out an exercise, see who handed in and what differs from your answer |
| [Server setup](docs/SERVER-SETUP.md) | for IT: set up, run and back up the SAM shared server |
| [Languages](docs/LANGUAGES.md) | choose one, correct a translation, add a language |
| [Command line and MCP server](docs/COMMAND-LINE-AND-MCP.md) | the command line, the agent call and the MCP tool server for AI agents |
| [Building from source](docs/building.md) | toolchain, build, check, installer |
| [Architecture](docs/architecture.md) | crates, principles, the engine |
| [XER and XML compatibility](docs/xer-xml-compatibility.md) | formats, what import and export do |
| [Known differences](docs/known-differences.md) | where results still differ, by cause |

## Roadmap

- Close the largest remaining float-path and resource-date differences, in the order [docs/known-differences.md](docs/known-differences.md) lists them.
- A signed installer.
- Ship the test fixtures so every test runs from a clean clone.
- Large-project performance.
- Linux builds.

Ideas are welcome in Discussions.

## Community

<p>
  <a href="https://discord.gg/kwKbaWAy7T"><img alt="Join us on Discord" src="docs/assets/badges/discord.svg"></a>
  <a href="https://www.reddit.com/user/SamandSain"><img alt="Follow us on Reddit" src="docs/assets/badges/reddit.svg"></a>
  <a href="https://x.com/SamandSain"><img alt="Follow us on X" src="docs/assets/badges/x.svg"></a>
  <a href="https://github.com/SamandSain/sam-scheduler/discussions"><img alt="GitHub Discussions" src="docs/assets/badges/discussions.svg"></a>
</p>

- **Discord:** [help, ideas and show-and-tell](https://discord.gg/kwKbaWAy7T).
- **Reddit:** [u/SamandSain](https://www.reddit.com/user/SamandSain)
- **X:** [@SamandSain](https://x.com/SamandSain) for updates.
- **Discussions:** [questions and ideas](https://github.com/SamandSain/sam-scheduler/discussions).
- **Security:** see [SECURITY.md](SECURITY.md).

## Contributing

Bug reports, calculation difference reports and pull requests are welcome. The most useful report is a small input file, the result you expected and the result SAM gave. A schedule that SAM reads or calculates wrongly helps most: send it privately to hello@samandsain.com with anything confidential removed. We never post it. Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

## License

SAM Scheduler is free software under the [GNU General Public License, version 3](LICENSE). Dependencies keep their own licenses; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and the `notices/` folder.

---

<p align="center"><a href="https://www.opensourcealternatives.to"><img src="https://www.opensourcealternatives.to/badge-osa.svg" alt="As seen on Open Source Alternatives"></a></p>

<p align="center"><sub>Made in Toronto by <a href="https://samandsain.com/software">Sam&Sain Software</a>. Open-source everything.</sub></p>
