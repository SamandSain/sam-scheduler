# Privacy

SAM Scheduler is a desktop app that works on your schedules, on your computer. This page lists everything SAM connects to over the network, and how you can check it yourself.

## No telemetry

The desktop app sends no usage statistics, identifiers or crash reports in the background. It does not check for updates on its own. Logs and crash reports stay on your computer unless you send them yourself.

## What SAM connects to

The desktop app connects when you use these features.

- **A shared SAM server.** When you open or share a project on a server, SAM connects to the address you typed: your company's own SAM server, or your company's server on Sam&Sain Cloud.
- **Sign in with Sam&Sain.** Only when you choose it: SAM asks your server which sign-in page to use and opens it in your browser.
- **A SQL Server database.** Only when you connect to one yourself to read projects from it.
- **Links.** Help and other links open in your web browser.

The local AI agent connection (`sam-scheduler mcp`) talks only to the program on your computer that started it, through standard input and output. It opens no network port.

## The SAM server

The SAM server connects to the PostgreSQL database, email (SMTP) server and directory (LDAP) server your administrator sets.

When an AI app starts OAuth sign-in with an HTTPS address as its client ID, the SAM server uses `reqwest` to fetch the app's public client metadata document at that address. SAM checks the client ID, app name and allowed return addresses before it asks you to approve access. The request sends no project data, cookies or SAM tokens.

SAM connects directly to a public IPv4 address for that host. It blocks private, loopback and link-local addresses and follows no redirects. The request has a five-second timeout. SAM waits up to eight seconds including the address lookup and rejects documents larger than 32 KiB.

## Check it yourself

- The code that makes network connections is in `crates/lan-client` (the shared server and the sign-in), `crates/storage` (SQL Server reading) and `apps/server`.
- `apps/cli/tests/privacy_contract.rs` fails the build if a network library is added anywhere else.

Questions: hello@samandsain.com.
