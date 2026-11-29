# Write-safety fixtures

One JSON file per durable reviewed family. The shared helper `test-support/write_safety.rs` reads a file, and the
two table-driven test files run the four H5 cases on each store the file names:

- SQLite (standalone): `apps/cli/tests/write_safety_matrix.rs`, through the real `sam-scheduler workspace` binary.
- PostgreSQL (shared): `apps/server/src/write_safety_tests.rs`, through the real Axum router (`api::router`) on a
  disposable schema (needs `SAM_TEST_DATABASE_URL`).

Cases (PLAN.md section 5, H5): `preview-commit-reopen` (Preview writes nothing; Commit saves exactly the Preview;
a fresh read equals both), `result-mismatch` (Commit with a different approval: refused, zero writes),
`stale-revision` (the project head moves after Preview: Commit refused, zero writes), `lost-permission`
(after Preview the writer loses the right: Commit refused, zero writes). Zero writes is checked on the whole store:
SQLite file bytes (main file plus any -wal), PostgreSQL `backup::table_digests` over every table.

## File format

    {
      "family": "activity-network",            // file stem; also the H5 operation name
      "source": "where the request was taken from (test name or code path)",
      "projects": ["H5"],                      // project ids to create (two or more for group families)
      "setup": [ { ...Session command... } ],  // replayed on each project with reviewed_seed::run before it is stored
      "request": { "expected_revision": "$REVISION", ... },
      "sqlite": {                              // or null when the family has no standalone command
        "preview": ["preview-network", "$DB", "$ID", "$REQUEST_FILE"],
        "commit":  ["commit-network",  "$DB", "$ID", "$REQUEST_FILE", "$SHA"],
        "sha": "/preview_sha256",              // JSON pointer into the Preview's printed JSON
        "state": "/project/state"              // JSON pointer to the previewed project state, or null
      },
      "postgresql": {                          // or null when the server has no route
        "preview": "/api/v1/projects/$ID/activity-network-preview",
        "preview_body": "$REQUEST",
        "commit": "/api/v1/projects/$ID/activity-network",
        "commit_body": { "request": "$REQUEST", "preview_sha256": "$SHA" },
        "sha": "/preview_sha256",
        "state": "/project/state"
      }
    }

Placeholders (whole JSON strings or argv items): `$REVISION` (the head revision of the first project, as a number),
`$REVISION:<n>` (head of project n, 0-based), `$ID` (first project id), `$ID:<n>`, `$REQUEST` (the request object),
`$SHA` (the Preview's approval), `$DB` (SQLite path), `$REQUEST_FILE` (the request written to a file). Inside
strings that are not whole placeholders, `$ID` is replaced as text (routes).

More placeholders: `$PREVIEW:<pointer>` (a value from the Preview's response, e.g. a server-added
`credential_ref`), `$REPO` (the repository root, for input files under tests/fixtures), `$TEMP` (the test's own
temporary folder).

### Optional fields (both stores unless named)

    "scope": "project" | "global"   // global: workspace- or server-level data, no project head to compare
    "projects": []                   // allowed for global families that need no project
    "revision": {"path": "/api/v1/currencies", "pointer": "/revision"}         // PostgreSQL: GET giving $REVISION
    "revision": {"argv": ["user-preferences", "$DB"], "pointer": "/revision"}  // SQLite: workspace read for it
    "reopen": {"path": "/api/v1/projects/$ID/layouts", "pointer": "/layouts", "preview": "/receipt/layouts",
               "status": 200}        // PostgreSQL read after Commit; `argv` instead of `path` on SQLite.
                                     // With `preview`, the read value must equal the Preview's value there;
                                     // without it, the read value must differ from the value before Commit.
                                     // `status` (default 200) lets a delete expect 404 (then no pointer).
    "project_unchanged": true        // the Commit writes outside project state (layouts, reports, copy, locks):
                                     // skip the "first project moved by exactly one revision" check
    "retired_by_commit": ["H5S"]     // later projects the Commit retires by design (a baseline conversion's
                                     // source); after the Commit each must answer 404 (SQLite: no longer load) and only the
                                     // other projects' heads are compared. Never the first project.
    "stale": "move-head" | "commit-twice"
                                     // move-head (default for project scope): another writer saves the project
                                     // after Preview. commit-twice (default for global scope): the approved Commit
                                     // lands once, then the same approval is sent again and must be refused.
    "lost_permission": "viewer" | "admin" | "disable" | "lock"
                                     // PostgreSQL: viewer (default: project profile becomes Viewer), admin (the
                                     // writer leaves sam_admins), disable (the writer's account is marked deleted,
                                     // so its token stops working). SQLite: lock (the only choice: another actor
                                     // takes each project's exclusive lock).
    "files": {"name.xer": "$REPO/tests/fixtures/x.xer"}   // SQLite: copied into $TEMP before the test
    "not_applicable": {"lost-permission": "why"}           // cases the harness list leaves out, with the reason
    "blocked": "why"                                       // the fixture cannot run yet (needs input that JSON
                                                           // cannot hold, or a feature SAM lacks); kept out of
                                                           // the harness lists and reported missing with this

A case with no meaning on a store (for example lost-permission on standalone workspace-level data, which has no
write right to lose) is left out of that family's case list in the harness (`[...]` after the file name), and
h5_write_safety.py reports the cell as missing with the fixture's `not_applicable` reason.

Every project is created with `sam_commands::new_document(id, "H5 write safety", "2027-01-04 08:00")`, then the
setup commands, then stored at revision 1. Keep requests minimal: one change that really changes the state.
