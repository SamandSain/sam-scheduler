# SAM Scheduler in the browser (viewer)

A person signs in to the company's SAM server from the page's own address, picks a project, and reads its activity table
and Gantt chart. Stage 3 is read-only: nothing here edits a project. The drawing code is the desktop application's own
(`crates/ui-kit`).

## What is here

- `src/lib.rs` starts SAM on the page's canvas and says so on the page if the browser cannot draw it (no WebGL).
- `src/app.rs` is the window: connecting, sign-in, the project list, one open project, and notices (a refused request,
  an ended sign-in).
- `src/viewer.rs` is one open project: the layout choice, the data date, the table and the chart.
- `src/api.rs` is the only file that names the server client (`sam_lan_client::web::WebClient`).
- `index.html`, `sam.css`, `Trunk.toml` are the page and its build settings.

The crate is empty on any target but `wasm32-unknown-unknown`, so a workspace check on Windows, macOS or Linux is unchanged.

## Build

One time:

    rustup target add wasm32-unknown-unknown
    cargo install trunk

Each time, from this folder:

    trunk build --release

That writes `apps/web/dist`. Copy that folder to the server and point `SAM_WEB_DIR` at it; the server then serves the page
at its own address, with no extra cross-site settings.

Without Trunk, the same result in three steps (the wasm-bindgen command line tool must match the `wasm-bindgen` version in
`Cargo.lock`):

    cargo build --release --target wasm32-unknown-unknown -p sam-web --bin sam-web
    wasm-bindgen --target web --no-typescript --out-dir dist --out-name sam_web target/wasm32-unknown-unknown/release/sam-web.wasm
    copy index.html and sam.css into dist, then replace the Trunk lines in dist/index.html with
    <script type="module">import init from "./sam_web.js"; init();</script>

## Checks the maintainer runs

    cargo check -p sam-ui-kit
    cargo check -p sam-desktop --tests
    cargo check -p sam-ui-kit --target wasm32-unknown-unknown
    cargo check -p sam-web --target wasm32-unknown-unknown
