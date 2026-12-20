# SAM Scheduler shared server

`sam-server` serves the shared version of the existing activity edit and Schedule workflow. An editor can change an existing activity's Original Duration and save the resulting schedule in one revision. scheduling rules accept decimal hours at minute precision. SAM's native scheduling rules accept whole hours. Viewers can open the same saved project. The standalone commands validate the edit, calculate the schedule and reopen the stored state.

## Run on Windows

Use a dedicated SAM database on the same machine as the Axum server. PostgreSQL listens on loopback and requires SCRAM authentication. SAM clients connect to the Axum HTTPS port.

From the repository root, build the server and the SAM CLI:

```powershell
.\tools\cargo.ps1 build --release --locked -p sam-server -p sam-scheduler
```

Supply the bin directory from a verified PostgreSQL archive and a new runtime directory. The setup script starts a dedicated cluster without registering a Windows service. It prints the process ID, log path and DPAPI-protected database connection file. [PostgreSQL Windows binaries](https://www.postgresql.org/download/windows/)

```powershell
$runtime = 'C:\SamServer'
.\apps\server\scripts\start-postgres.ps1 -BinDirectory $postgresBin -RuntimeDirectory "$runtime\postgres" -Port 55482

$protectedConnection = Import-Clixml -LiteralPath "$runtime\postgres\sam-database-session.clixml"
$env:SAM_DATABASE_URL = [Net.NetworkCredential]::new('', $protectedConnection).Password
$server = (Resolve-Path '.local\target\release\sam-server.exe').Path
& $server migrate
& $server seed $projectStateJson
```

`seed` accepts an admitted SAM `ProjectState` JSON, which includes the project document and its saved calculation state. It creates revision 1 and refuses to replace an existing project.

## Apply a reviewed project migration batch

Run `sam-server migrate` before using this command. Back up the shared database before upgrading an existing schema. SAM can write that backup for you on a schedule and restore it into an empty database. The migration preserves project data, revision history and memberships. To roll back to an earlier server version, restore its matching backup in a separate database first and verify the restored service.

Use `sam-server apply-migration <reviewed-batch.json>` on the server machine. The request contains `source_namespace`, `batch_id` and a `projects` array. Give each project the stable `source_id` from the frozen source. A `create` action supplies an admitted `state` and a `grants` array. Each grant consists of a provisioned `account_id` and `role`, either `editor` or `viewer`. An `edit` action supplies the mapped `project_id`, its `expected_revision` and an `edits` array of ordinary SAM commands. A batch edit preserves existing memberships. For example, this request updates a previously mapped project:

```json
{
  "source_namespace": "professional-test-alias",
  "batch_id": "reviewed-activity-duration-02",
  "projects": [{
    "action": "edit", "source_id": "435", "project_id": "DDPA", "expected_revision": 1,
    "edits": [{
      "command": "upsert_activity", "previous_id": "C1020", "id": "C1020",
      "name": "External successor release", "wbs": "L1B", "duration_hours": 24
    }]
  }]
}
```

The transaction saves all accepted project changes, grants for new projects, source mappings and a receipt together. A stale revision, source conflict, missing account, or mismatched retained peer rejects the batch. Retrying the exact reviewed file returns its receipt after checking the destination heads and grants. Reusing a batch ID with different bytes or retrying after destination drift requires a new review.

Include an optional `eps` object when the reviewed batch supplies EPS nodes or project placements. Run `sam-server migrate` first to install schema version 4. The EPS directory revision is separate from project schedule revisions. Use `sam-server show-migration-eps SOURCE_NAMESPACE` to read the current directory and its mapped placements on the server machine.

```json
{
  "source_namespace": "professional-test-alias",
  "batch_id": "reviewed-eps-01",
  "eps": {
    "expected_revision": 0,
    "nodes": [
      {"source_id": "EPS-01", "name": "Company", "parent_source_id": null},
      {"source_id": "EPS-02", "name": "Utilities", "parent_source_id": "EPS-01"}
    ],
    "placements": [{"project_source_id": "435", "eps_source_id": "EPS-02"}]
  }
}
```

The project source ID must already be mapped in this namespace or be created in the same batch. The request adds or changes the listed nodes and placements. It checks parent references and rejects cycles. EPS changes commit with any project writes in the batch. The receipt includes the saved directory. An exact retry verifies both the project receipts and the directory, and an identical update leaves the EPS revision intact.

Use `remove_nodes` for EPS node source IDs and `remove_placements` for project source IDs inside the `eps` object. Removing a placement leaves the saved project available as unplaced. To remove an occupied node, explicitly move or remove every affected placement and reparent or remove every child in the same reviewed batch. Moving, renaming and removing structure advance the EPS directory revision independently of project schedule revisions.

Use `sam-scheduler lan projects SERVER_ORIGIN` with an account token to list its granted projects. The catalog includes each project's saved revision, access role and placement. It includes the EPS ancestors needed to show those placements. Unplaced projects have a null placement. EPS node IDs are scoped to their source namespace.

For shared EPS management, run `sam-server migrate` to install schema version 6. The server operator can run `sam-server eps-manager SOURCE_NAMESPACE ACCOUNT grant` for an existing EPS directory and account, or use `revoke` to remove the grant. EPS managers can see that directory and its mapped project IDs and change node structure or placement. Project Open and Schedule still use the account's project grants.

Use `sam-scheduler lan eps-namespaces SERVER_ORIGIN` to list managed namespaces, `lan eps SERVER_ORIGIN SOURCE_NAMESPACE` to read one directory, `lan preview-eps SERVER_ORIGIN SOURCE_NAMESPACE REQUEST.json` to review a change and `lan commit-eps SERVER_ORIGIN SOURCE_NAMESPACE REQUEST.json PREVIEW_SHA256` to commit exactly that Preview. The request shape and refusals are in [the project documentation](../../the project documentation), with saved SAM destination project IDs for placements. A stale directory returns an EPS revision conflict. Reopen it before retrying.

A shared project state can include the original linked XER or saved details from peers. Reading that complete state requires membership on every included project. Retained raw peer rows also require matching original packet provenance. A user with an individual project grant can open its read-only project view in the desktop or with `lan open`. The view shows the saved Data Date, activities and their saved dates and float.

### Preserve SQLite baseline capture history

For a baseline owned by a migrated SQLite project, export the source revision named in the baseline and the following revision using `sam-scheduler workspace export-revision`. The command writes the exact stored payload and prints its revision and SHA-256. The following revision must be the capture that added the same capsule.

Put a `baseline_history` array on the project's `create` action to admit history with the project. For an existing mapping, use `action: "admit_baseline_history"` with its `source_id`, `project_id`, current shared `expected_revision` and the same array. Each entry supplies `baseline_id`, `before` and `captured`. Both revisions are objects containing `revision`, `sha256` and `payload`. Set `payload` to the exported file's complete text as a JSON string, preserving the bytes covered by its checksum.

Apply the reviewed batch with `sam-server apply-migration`. Admission to an existing mapping keeps its current revision and access grants. The shared Restore command uses the admitted capture history to recover the state that produced the baseline, including its capture-time Project baseline assignment. Existing snapshots can still be viewed when the SQLite capture history is unavailable.

## Manage a native SAM WBS

The standalone and shared CLI use the same WBS commands. Save the complete review request in a JSON file:

```json
{
  "expected_revision": 1,
  "changes": [
    {"command": "add_wbs", "id": "FIELD", "name": "Fieldwork", "parent": "ROOT"},
    {"command": "add_wbs", "id": "SURVEY", "name": "Survey", "parent": "FIELD"}
  ],
  "schedule": true
}
```

Run `workspace preview-wbs DB ID REQUEST.json` or `lan preview-wbs SERVER_ORIGIN ID REQUEST.json`. Review the returned project and `preview_sha256`. Commit with the same file and identity using `workspace commit-wbs DB ID REQUEST.json PREVIEW_SHA256` or `lan commit-wbs SERVER_ORIGIN ID REQUEST.json PREVIEW_SHA256`.

The complete batch is atomic. `edit_wbs` takes `id`, `name` and `parent` (explicit null only for the project root); IDs remain fixed. `delete_wbs` takes `id` and permits only empty non-root nodes. Descendants and activity assignments follow a reparented node without changing their identities. Invalid intermediate trees, cycles, missing parents, referenced deletions and non-WBS commands refuse the whole batch. The root's label is also the project name.

Omit `schedule` or set it false to save hierarchy edits with derived results invalidated where required. Set it true to include a fresh supported schedule in the same preview and save. Preview writes nothing. Commit requires the exact approved result and input revision, rechecks editor authority inside the save, and saves at most one revision. No-op changes still check the revision and permissions but add no history. Refresh and preview again after a stale or mismatched approval. Viewer access remains read-only. The API routes are POST `/api/v1/projects/{id}/wbs-preview` and `/wbs`; Commit wraps the request as `{ "request": REQUEST, "preview_sha256": SHA }`.

This profile accepts native SAM documents through CLI/API. Retained-XER hierarchy editing and native shared WBS controls have separate qualification. Existing standalone WBS controls continue to use the same Session commands.

## Schedule a shared project group

In the desktop, choose File > Open Shared Project, select Open projects together, and enter one project ID per line. The server returns every full project and its access from a single saved snapshot. All members and their retained peer scope must be readable. Switch members through Open Projects. F9 previews Schedule using the selected project's options and Data Date controls. F10 commits the preview when every member grants editor access. After a stale revision, use F5 to reopen the group and run Schedule again to review the updated result.

Run `sam-scheduler lan schedule-group SERVER_ORIGIN REQUEST.json` with the editor's client credentials. The request uses the same fields as standalone group scheduling:

```json
{
  "projects": [{"id": "DDPA", "revision": 1}, {"id": "DDPB", "revision": 1}],
  "options_from": "DDPA",
  "data_date": "2025-01-21 08:00"
}
```

Include every linked endpoint project and the saved revision of each member. The options source must be a member. Omit the Data Date to use each project's saved Data Date. The account needs editor access to every member and read access to every project included in the retained state. PostgreSQL commits the changed members together and checks the revisions of unchanged members too. A 409 identifies the conflicting project and its current revision. Reopen the group before retrying.

Shared Schedule commits for one project and for a group require the identity of the complete preview and its saved input revisions. The server recomputes the result and compares the identity before any revision write. A 409 with `preview_mismatch` means the preview inputs or result changed. Refresh and preview again. Update both client and server before using shared Schedule writes.

### Schedule one shared project with a closed peer

Open the project in the desktop, run Schedule (F9), review the returned calculation, then press F10 to commit. From the CLI, run `lan preview-schedule SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION` and review the returned project state. Pass its `preview_sha256` to `lan commit-schedule SERVER_ORIGIN PROJECT_ID EXPECTED_REVISION PREVIEW_SHA256`.

Schedule opens with the current Data Date. Change it before previewing to use another date. In the CLI, add the same quoted `"YYYY-MM-DD HH:MM"` argument to both Preview and Commit. Commit saves the approved date and schedule together.

An Editor needs read access to any peer whose saved dates will be used. The preview captures those peer revisions. If one changes, run the preview again. Commit writes the scheduled project and leaves the closed peers' saved revisions available for later scheduling and audit.

The single-project API accepts an optional `options` object containing the complete existing `ScheduleSettings`. The CLI exposes it with `--options SETTINGS.json` after the optional Data Date on both `preview-schedule` and `commit-schedule`. Supply the same settings at Commit. Omission uses saved settings and preserves older clients and the edit-schedule route. Preview validates and calculates without saving; Commit saves the approved options, Data Date, optional duration edit and result as one revision. Unsupported options refuse before any write.

Ignore External Relationships excludes closed-peer dates and revisions from calculation. Explicit Honor loads current peer inputs even when the saved option is Ignore. Changing effective options changes the preview identity, including when dates happen to match. Existing full-state and retained-archive read permissions still apply under Ignore.

In the shared desktop, open Schedule (F9), then Options for the existing General and Advanced controls. OK returns the draft to Schedule; Options Cancel restores its incoming draft, and Schedule Cancel saves nothing. Schedule previews the selected options, Data Date and any duration edit together. F10 saves that exact approved result. Invalid replacement previews revoke earlier approval. A full-state Viewer can inspect read-only Schedule Options from Projects General; its Schedule and Commit remain disabled. Single-project Save Options without calculation is still an open profile, because the retained Close/Default evidence concerns groups of projects.

## Adopt or update a company calendar or resource

Reviewed calendar editing is available through `/api/v1/projects/{id}/calendars-preview` and `/calendars`, with the matching `lan preview-calendars/commit-calendars` commands. The standalone workspace uses the same strict batch and Session commands. Full-state readers can use `/calendar-conversion` (`lan convert-calendar`) for explicit saved-calendar duration/lag/unit conversions. Combined calendar calculation refuses linked inputs; use standard Schedule after saving those edits so current peer revisions and permissions are captured.

Owner provisioning also exposes `company-calendars SOURCE_NAMESPACE`, `preview-company-calendar REVIEW.json` and `commit-company-calendar REVIEW.json PREVIEW_SHA256`. Preview rolls back; Commit binds the exact reviewed request, canonical revision and all resulting project receipts. Existing company binding/namespace/database constraints remain authoritative. Unrelated activity edits are refused by this calendar review route. See [CALENDARS.md](../../the project documentation) for request fields, schema-2 standalone catalog compatibility and the supported profiles. These additions provide no new native desktop catalog controls or personal/shared calendar classification.

After migrating the database and mapping the projects with `apply-migration`, run `sam-server apply-company-object <reviewed-object.json>` locally. The request contains `source_namespace`, `batch_id`, `expected_revision`, `object`, and `projects`. Set `object.kind` to `calendar` or `resource`. Set `object.definition` to the complete SAM calendar or resource object, with `id` set to the stable company source ID. A resource's optional `calendar_id` uses the stable company calendar ID in the same namespace. Adopt that calendar for the affected projects first.

Each `projects` entry supplies `project_id`, `local_id` and its expected saved `expected_revision`. For adoption, set the company object's `expected_revision` to `0` and supply the exact definition already saved in its projects. Adoption keeps their current revisions. For an update, pin the current object revision and every existing project projection. A new binding can be included if its saved local definition matches the request. Changing a definition uses the calendar or resource edit commands on each bound project. Project-local IDs and assignments stay in place. A changed input clears the affected current schedule so it can be recalculated. Saved history, baselines, and memberships are retained.

The object definition, project projections and repeat receipt commit together. A stale object or project, missing calendar binding, or invalid projection rejects the whole request. The database also guards bound definitions when ordinary shared changes commit. The complete project payload still contains its own calendar and resource inputs for scheduling and historical replay.

## Migrate company activity codes and UDFs

Run `sam-server migrate` to install schema version 5. The same `apply-company-object` command accepts `activity_code` and `activity_udf` as additional object kinds. A code definition supplies the SAM code shape, including `kind: "sam_project_activity_code_v1"`, its stable source ID, name, maximum length and ordered values with stable IDs. An activity UDF supplies `kind: "sam_activity_udf_definition_v1"`, its stable source ID, name and `data_type` (text, indicator, integer or number).

Each reviewed project identifies a destination project, local definition ID and saved revision. The transaction creates missing local definitions or adopts exact matches. Existing bound definitions can be updated under their saved company revision. Optional `activity_edits` on a projection accept the existing assign, set or clear commands for that local definition, with the reviewed destination Activity IDs and explicit replacement flags. The definitions, project activity data and receipt commit together. The project commands validate the references and protect existing assignments. Retained source projects follow the existing code and UDF editing safeguards.

Use the owner-local command `sam-server apply-company-fields <reviewed-fields.json>` to apply multiple activity code or UDF changes together. The request contains `source_namespace`, `batch_id` and an `objects` array. Each entry contains the same `expected_revision`, `object` and `projects` fields as the single-object request. Every occurrence of a project must pin its same pre-batch saved revision. The server stages the reviewed changes in array order, then saves at most one revision per project. Changes to company definitions, bindings, project states and the batch receipt commit together. The receipt contains the resulting company object revisions and one final project receipt per target. An exact repeat requires the same object revisions, project revisions, saved state hashes and grants.

For a batch prepared from a reviewed source mapping, include `expected_target` on each project projection with `source_project_id` and lowercase `state_sha256`. Run `sam-server check-company-fields <reviewed-fields.json>` to compare these pins and the company object revisions with one read-only PostgreSQL snapshot. Apply rechecks the pins under project locks before staging changes. Existing single-object and field requests can omit the additional pins.

Schema 7 supports EPS-scoped activity codes in reviewed field batches. Add `"eps_scope":{"owner_source_id":"EPS-01","expected_revision":3}` to the object entry and pin every target's source identity and saved state. Each target must be placed at the owning node or a descendant in the batch's source namespace. Check and Apply both require the reviewed directory revision. After an EPS change, review the current placements and prepare a new batch. The saved owner must be supplied on future changes to the definition, and a node that owns a company code cannot be deleted.

Create two accounts using separate 32-byte cryptographic random tokens encoded as 64 lowercase hex characters. Pass each token through the provisioning variable and remove it after provisioning. Run the following commands locally with access to the database connection.

```powershell
$env:SAM_PROVISION_TOKEN = $editorToken
& $server account pilot-editor
$env:SAM_PROVISION_TOKEN = $viewerToken
& $server account pilot-viewer
Remove-Item Env:SAM_PROVISION_TOKEN
& $server role $projectId pilot-editor editor
& $server role $projectId pilot-viewer viewer
```

Supply an HTTPS certificate whose SAN covers the listener address. For a self-contained pilot, the certificate script generates a private CA and a certificate valid for the chosen LAN IP and loopback. Each SAM client uses the CA file in its own process. Keep the keys in the dedicated runtime directory.

```powershell
.\apps\server\scripts\new-pilot-certificate.ps1 -OpenSsl $opensslExe -RuntimeDirectory "$runtime\tls" -LanAddress $lanIp
$env:SAM_TLS_CERT_PEM = "$runtime\tls\server.pem"
$env:SAM_TLS_KEY_PEM = "$runtime\tls\server-key.pem"
$env:SAM_LISTEN = "${lanIp}:54483"
& $server serve
```

`SAM_LISTEN` defaults to `127.0.0.1:8080`. Loopback permits HTTP for local tests when both TLS variables are absent. Any LAN bind requires both TLS files.

The server keeps each account's E-Mail SMTP password encrypted with its own key, a file outside the database, like the TLS key. Create it once in the runtime directory with `& $server new-secret-key "$runtime\keys\server-secret.key"` (it refuses to replace an existing file), then set `$env:SAM_SECRET_KEY_FILE` to that file for every `sam-server` command (`migrate`, `serve`, `restore-backup`). Keep it out of SAM_BACKUP_DIR and SAM_BACKUP_COPY_DIR and keep a copy somewhere safe; without it the stored E-Mail passwords cannot be opened. A server without the key runs, but refuses to store an E-Mail password, and `migrate` or `restore-backup` refuses (changing nothing) while a plain-text password from an earlier build is waiting to be encrypted. See [EMAIL.md](../../the project documentation).

In each client shell, set `SAM_LAN_TOKEN` to that account's token and `SAM_LAN_CA` to the private `ca.pem`. Use `sam-scheduler lan --help` to see the open and edit commands. To run a concurrent-editor check using those two accounts, verify the viewer denial first, temporarily give the viewer editor access with the local `role` command, then restore viewer access.

In the Windows desktop, use **File → Open Shared Project…**, then enter the HTTPS server origin and Project ID. The window shows the authenticated role and saved revision. An editor can change one activity's **Original Duration**, press **F9** to preview Schedule on the saved Data Date, and press **F10** to commit the edit and schedule together. A viewer can use **F5** to refresh the saved result.

After a rejected or uncertain commit, use **F5** to check the current server revision. SAM keeps the staged duration available for review. Choose whether to reapply it to the current revision or discard it and open the saved state. Reapplication requires a new preview and commit.

To stop the dedicated PostgreSQL cluster after use, run the `pg_ctl.exe` from the same archive with `-D "$runtime\postgres\data" -m fast -w stop`. To reopen it later, run the same executable with `-D "$runtime\postgres\data" -l "$runtime\postgres\postgres.log" -o "-h 127.0.0.1 -p 55482" -w start`.

## API

Both routes take an `Authorization: Bearer <token>` header. Successful replies contain `revision` and `state`.

- `GET /api/v1/projects/{id}` opens the current revision. Clients that send `Accept: application/vnd.sam.project-view+json` can receive `revision` and `project_view` when the account has an individual grant without complete packet access. The scoped response contains explicit project and activity fields. Complete state responses retain their existing `revision` and `state` fields. The complete state and write routes require the existing peer authorization.
- `POST /api/v1/projects/{id}/edit-schedule` takes `expected_revision`, `activity_id` and numeric `duration_hours`, such as `19.25` for 19 hours and 15 minutes. The server rechecks editor membership and token validity inside the transaction, advances the head only if the expected revision still matches, and inserts a new history row under the saving account.

Errors contain `error` and `message`. A successful authentication with viewer access returns `403 read_only` for an edit. A stale save returns `409 revision_conflict` with `current_revision`. After a conflict, reopen and decide whether to reapply the edit at the new revision. Invalid edits return `422 invalid_edit`. A valid account sees `404 project_not_found` for projects it cannot access.

## Shared encoded request bound

Shared encoded-request bound: all server routes and LAN clients use one 16 MiB (16,777,216 byte) setting, matching the existing strict-JSON ceiling. Preview allows 16,777,120 bytes, reserving 96 bytes for the compact Commit envelope and 64-character approval hash. Counts include UTF-8 JSON escaping and every batch entry. Oversized Preview refuses before approval with SAM request_too_large (HTTP413), with zero writes; the client checks before network I/O and the server independently enforces it. An accepted compact request has room for its Commit envelope. Extra raw whitespace or a proxy/older server may impose a smaller effective bound; split changes and Preview again. SQLite retains its 16 MiB JSON-file bound without an envelope reserve. A single valid4096-row availability table and a65,536-byte description fit; domain validation still refuses4097 rows and invalid values. No arbitrary-size batch parity is claimed.

## Authentication and bounded body reading

MF-A follow-up: SAM authenticates the account token from headers before reading or buffering an application request body. For requests reaching the server, missing, malformed or unknown tokens generate401 without body collection, including over-limit declarations. After token authentication, Content-Length above the route byte limit returns SAM JSON413 before reading; project/role checks still follow, so a valid token can receive413 before403/404. Streaming/chunked bodies are limited while reading. At most two nonempty request bodies are admitted per server Router; the third receives503 request_body_busy ("SAM is already processing two request bodies. Retry Preview after an upload finishes.") without queuing a body. A body must finish within10 seconds or SAM generates408 request_body_timeout ("SAM request body did not finish within 10 seconds. Retry the upload and Preview again."). The slot remains held through handler response construction; known-empty requests bypass upload slots but still authenticate. Handler token authentication runs again after upload, so mid-upload revocation is not bypassed. These controls bound application upload buffering, not total server/decoder/response memory or the number of TLS/TCP connections. An early refusal (503 busy, 401) first reads a small declared body (up to 64 KiB, at most two seconds) so the client receives the answer instead of a reset connection; a larger or undeclared upload is not drained, and HTTP/1 responses close the connection. A client continuing after any early refusal can see connection/TLS closure before reading the JSON; this includes far-oversized and chunked uploads. No response-body delivery guarantee is made in that case. These refusal paths write no project/history rows.

Local request files above16,777,216 bytes refuse "JSON exceeds 16 MiB". An in-bound request can still refuse if the resulting document exceeds16MiB ("Project exceeds 16 MiB document limit"; shared422 invalid_edit), with zero writes. verify-20 items1-4 accepted the4096 table,65536-byte text, exactMAX-96/MAX transport boundaries and84180 distribution grid; MF-A subsequently passed verify-22; verify-25 closed docs M1/N2, and coordinator accepted the bounded profiles.
