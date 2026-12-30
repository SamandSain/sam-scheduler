# Your own reports and files in SAM

A company can add its own reports to its own build of SAM, and files for its other programs. They stand in **Tools > Schedule Reports** under SAM's own, with the company's name. The command line, the browser version and AI apps offer them too.

Everything goes into one folder, `crates/own`. SAM's own copy of it is empty. No other file of SAM has to be changed, so the same folder goes into the next version of SAM.

## One report

`crates/own/src/lib.rs`:

```rust
use sam_commands::own::{Given, Makes, Own, Piece};
use sam_commands::report_page::{Align, Cell, Column, Page, Row};

pub const OWN: Own = Own {
    company: "Maple Ridge Homes",
    pieces: &[Piece { id: "maple-monthly", name: "Monthly Report", about: "Finish dates for the board", makes: Makes::Report(monthly) }],
};

fn monthly(given: &Given) -> Result<Vec<Page>, String> {
    let mut page = Page::new("Monthly Report", &given.state.document.name, &given.printed);
    page.table.columns = ["Activity", "Finish"].map(|title| Column { title: title.into(), share: 1., align: Align::Left, ticks: vec![] }).to_vec();
    for activity in given.activities()? {
        page.table.rows.push(Row::Cells { cells: vec![Cell::Text(activity.name), Cell::Date(activity.finish)] });
    }
    Ok(vec![page])
}
```

SAM makes the preview, the PDF, the web page and the Excel workbook from these pages.

## One file for another program

Use `Makes::File { extension: "csv", make: ledger }`. `ledger` gets the same `&Given` and returns the bytes of the file. SAM asks where to save it.

## What a piece can read

- `given.activities()`: the activities and milestones with their dates, progress and total float. It refuses a project that is not scheduled as it stands.
- `given.state`: the whole project, as SAM keeps it.
- `sam_commands::schedule_reports::build`: SAM's own reports as data, for example the milestones against the baseline.

A piece cannot change the project.

## Using it

- In SAM: Tools > Schedule Reports.
- On the command line: `sam-scheduler schedule-report maple-monthly --workspace DB --project ID --out report.pdf`
- In an AI app: the operation `own_report.run` with `{"id": "maple-monthly"}`.

`cargo test -p sam-own` checks the list: every piece has an id of small letters, digits and hyphens, no id is there twice, and none is the name of one of SAM's own reports.

SAM is licensed under the GPL, version 3. If you give your build to somebody outside your company, they have the right to its source code.
