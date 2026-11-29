# Getting started

## Install

1. Download `SAM-Scheduler-0.2.10-x64.msi` (Windows) or `SAM-Scheduler-0.2.10-macos-arm64.dmg` (Apple Silicon Mac) from the [latest release](https://github.com/SamandSain/sam-scheduler/releases/latest).
2. Check its SHA-256 against `SHA256SUMS.txt` on the same page (`Get-FileHash .\SAM-Scheduler-0.2.10-x64.msi -Algorithm SHA256` in PowerShell).
3. On Windows, run the installer; SAM Scheduler appears in the Start menu. On a Mac, open the disk image and drag SAM Scheduler onto Applications; the app is not yet signed or notarized by Apple, so the first time open System Settings > Privacy & Security and choose Open Anyway.

Requirements: 64-bit Windows 10 or 11 (or a Mac with Apple Silicon) and a graphics driver with OpenGL 2.0 or later. The Microsoft Visual C++ runtime SAM needs is included. The installer is not yet code-signed, so Windows SmartScreen may ask you to confirm.

## Your first session

1. **File > Import** and choose an XER or XML file. SAM shows a preview of what it will read and what it will leave alone. Review it and import.
2. Open the project. **Activities** shows the table and the Gantt chart; **WBS**, **Resource Assignments**, **Resources**, **Tracking** and **Reports** are in the left bar.
3. Change something: a duration, a relationship, a calendar.
4. Press **F9** to schedule. SAM recalculates dates, float and the critical path.
5. Press **F10** to commit the change as a new revision.
6. **File > Export > XER** writes a new file. Your original file is never changed or overwritten.

## Where your data lives

SAM keeps projects in a local SQLite workspace. Every committed revision stays recoverable. **File > Workspace > Backup** writes a copy; **File > Workspace > Open** opens another workspace. Nothing leaves your machine unless you export it.

## The command line

`sam-scheduler` is the command-line tool installed beside the desktop app. A few commands:

```powershell
sam-scheduler inspect-xer FILE.xer utf8          # list what an XER holds, including tables SAM does not use
sam-scheduler workspace export-xer DB PROJECT_ID 2026-11-26 USD NEW.xer
sam-scheduler help                                # every command
```

Use `windows1252` instead of `utf8` only when that is the real encoding of the file. Export file names are create-only: an existing file is never overwritten.

## Shared use

`sam-server` is an optional shared server (it needs PostgreSQL 17). Several people can edit the same data; every save is a checked revision, so one person's save never silently overwrites another's. Single-user work needs no server.

## Next

- [Known differences](known-differences.md)
- [XER and XML compatibility](xer-xml-compatibility.md)
- [Building from source](building.md)
- [Contributing](../CONTRIBUTING.md)
