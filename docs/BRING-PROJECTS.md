# Bring your projects

How projects of other scheduling programs come into SAM, many at once. SAM only reads what they come from.

## In SAM Cloud

The import page takes files or a whole folder, with its subfolders and ZIP files. SAM reads every file, lists the projects with their finish, and asks who may open them. When they are in, the finish in the file stands beside the finish SAM calculates.

| What it reads | What comes along |
|---|---|
| `.mpp`, `.mpx`, Microsoft Project XML | Tasks, links, calendars, resources and assignments, baselines, notes, codes and fields |
| `.xer`, schedule XML | The same, with activity codes, steps, expenses and risks. An `.xer` usually holds no baselines; the XML may |
| `.schd` | SAM's own project file, whole |
| `.xlsx`, `.csv` | A sheet whose headings name the activity and either its start and finish, or its duration with predecessors or a date. A row that only has a name is the title of the rows under it. Up to 2,000 rows |

- A sheet with other headings, or none, is not left out: the page shows its first rows, and you say what each column holds. SAM remembers that for every sheet with the same headings.
- A file is known by what is in it, not by its name.
- An `.xer` holds its names in the letters of the computer it was saved on: Persian, Arabic, Cyrillic, Turkish, Greek, Hebrew, Chinese, Japanese or Korean ones, among others. SAM recognizes them by the names in the file and says which letters it read. A file with hardly any names in it can be read wrongly: choose the letters yourself under File encoding, in **File > Import**. It shows the first names of the file as they will come in.
- Projects that relationships tie together in one file go in together, or not at all. A relationship to a project that is not in the file is kept as a date.
- The same folder can be chosen again. A file that has not changed is left out. A newer one becomes the next version of its project, as long as nobody has worked on that project in SAM. When both have changed, the file's project comes beside SAM's as a copy.
- The server keeps the files only until the projects are in.

## From a database

**File > Import from a Database** in the installed program lists every project of a scheduling database on SQL Server or in a database file, with its activities, finish and last change. The ticked ones go to the import page of a company in SAM Cloud, or are saved as files. Baselines go with their project. The password is not kept.

## On your own server

The command line looks at a folder first, and changes nothing:

    sam-scheduler bring FOLDER

Then it puts the projects on a server (sign in first, see [SERVER-SETUP](SERVER-SETUP.md)):

    sam-scheduler lan bring SERVER FOLDER           shows what would happen
    sam-scheduler lan bring SERVER FOLDER --go      does it

`--same newest|versions|copies` says what to do with several files of one project, and `--again newer|skip|replace|copy` with a project the server has already. `--log FILE.json` writes down every project with both finishes. `--encoding NAME` names the letters of the `.xer` files when SAM reads their names wrongly ([the names](COMMAND-LINE-AND-MCP.md#letters-of-an-xer)).
