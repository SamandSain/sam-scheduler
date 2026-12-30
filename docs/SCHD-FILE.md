# The .schd file

`.schd` is SAM Scheduler's own project file: one project with everything SAM keeps for it, in one file. Anyone may read or write the format; this page is its description.

## Using it

* **Save one:** File > Export, SAM project (.schd). A tick decides whether the project's saved analyses, submission records and the items marked in Schedule Health go along. Leave them out when the file goes to someone who should not see them, such as the other side of a claim.
* **Open one:** double-click it (Windows, with SAM Scheduler installed), drop it on the window, or File > Import. SAM shows what the file holds first and adds the project when you say so.
* A project that is already on the computer is never replaced. If it is the same as in the file, SAM opens it. If it has changed, the file can be added beside it as a new project.
* The file is only read. Work goes on in SAM's workspace; save a new `.schd` to pass it on.
* Command line: `sam-scheduler workspace export DB PROJECT project FILE.schd` and `sam-scheduler workspace import DB FILE.schd`.
* Files with the older ending `.sam.json` still open. They hold the project without its analyses, submissions and marks.

Other programs use the ending `.schd` too. SAM looks inside the file and says so when it is not one of its own.

## What is inside

A ZIP archive (DEFLATE), as .docx and .xlsx are:

| Part | What it holds |
|---|---|
| `contents.json` | `format` ("sam-schedule"), `version` (1), `made_by`, `made_at` (UTC), `project_id`, `project_name`, and `parts`: the name, size in bytes and SHA-256 of every other part |
| `project.json` | The project: inputs, baselines, layouts, leveled result, scheduled dates, and the original XER of an imported project |
| `records.json` | Optional. The saved Time Impact and Window Analyses, submission records, Schedule Health marks and Submission Pack settings, each with its kind, name, who saved it and when |
| `attachments/N.xer` | Optional. The schedule file of each submission, named by its record |

A reader refuses a file whose `version` is higher than it knows, whose parts do not match their size and SHA-256, or that holds a part `contents.json` does not name. Nothing is left out without a word. All parts together are at most 1 GiB unpacked.

Not in the file: the project's earlier revisions, and settings that belong to the workspace or to a person. Workspace > Backup keeps those.
