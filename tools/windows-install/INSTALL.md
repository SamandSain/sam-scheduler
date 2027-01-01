# Install SAM Scheduler

1. Download `SAM-Scheduler-0.5.11-x64.msi` from the Releases page and check its SHA-256 against `SHA256SUMS.txt`.
2. Run the installer. SAM Scheduler appears in the Start menu. Close SAM before upgrading.
3. Open SAM, then File > Import to bring in an XER, XML or .mpp file, F9 to schedule, F10 to commit.

Requirements: 64-bit Windows 10 or 11 and a graphics driver with OpenGL 2.0 or later. The Microsoft Visual C++ runtime SAM needs is included.

Your projects live in a local SQLite workspace. Use File > Workspace > Backup before upgrading or moving to another machine. Uninstalling removes the program; your workspaces are kept.

SAM keeps its own database. To bring projects in, use File > Import with an XER, XML or .mpp file.

Read `known-differences.md` (installed beside this file) for where SAM's results still differ, by cause.
