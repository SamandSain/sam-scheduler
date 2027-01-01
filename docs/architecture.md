# Architecture overview

SAM Scheduler is a Cargo workspace of eight library crates and three applications.

```
apps/desktop   native desktop application (egui)
apps/cli       command-line tool, MCP tool server
apps/server    optional shared server (Axum, PostgreSQL)
        |
crates/commands   shared project commands used by every front end
crates/agent      the operation registry: one list of operations for the CLI and for agents
crates/lan-client transport shared by the desktop and the CLI when they talk to a server
        |
crates/engine     scheduling calculation
crates/exchange   XER, XML, MSP XML, MPX and XLSX reading and writing, MPP reading
crates/storage    SQLite workspaces and the PostgreSQL store, revisions, backup
crates/compare    exact comparison of calculated results
crates/domain     the data model: projects, WBS, activities, relationships, calendars, resources, costs, layouts
```

## Principles

- **The domain has no I/O.** `sam-domain` holds data and rules with no UI, storage or clock state.
- **The engine is independent.** `sam-engine` takes explicit inputs and settings and returns results. It never reads a result date from an imported file and never reads the machine's clock: the data date is an input.
- **One command layer.** The desktop app, the command line and the server all go through `sam-commands`, so a change behaves the same everywhere.
- **Preview, then Commit.** Writes are reviewed before they are committed. A commit is a checked revision; a stale save is refused, not merged silently.
- **Originals are retained.** An imported file's original bytes stay attached to the project. Exports are new files.
- **Unknown data is reported.** Tables, columns and records SAM does not model are listed on import and preserved where a round trip allows; they are not dropped quietly.

## The scheduling engine

`crates/engine` implements the forward and backward pass over activities, relationships (FS, SS, FF, SF with lag), constraints, calendars and resource calendars, Level of Effort and WBS summary activities, progress handling (retained logic, progress override, actual dates), total and free float, the longest path and multiple float paths, resource-dependent durations, and resource leveling. Each scheduling rule is documented next to the code that implements it.

## Exchange

`crates/exchange` reads and writes the XER text format and the matching XML format, plus Microsoft Project XML, MPX and XLSX. XER reading is lossless: every table and column is inspected; the ones SAM models become project data, the rest are reported. See [XER and XML compatibility](xer-xml-compatibility.md).

## Storage

`crates/storage` keeps each workspace in a SQLite file with transactions and checked revisions, and can back up and restore. The shared server uses PostgreSQL and the same revision rules.

## Agents

`sam-scheduler mcp` runs SAM as a Model Context Protocol tool server over standard input and output, built on the same operation registry as the command line. A person approves every commit.

## Layout of the repository

| Path | What |
|---|---|
| `crates/`, `apps/` | the code above |
| `vendor/tiberius` | a vendored SQL Server client (MIT or Apache-2.0) |
| `packaging/`, `tools/` | the Windows installer sources and build scripts |
| `tests/`, `test-support/` | shared test helpers and fixtures; each crate also has its own `tests/` |
| `docs/` | these documents |
| `notices/` | licence texts of dependencies |
