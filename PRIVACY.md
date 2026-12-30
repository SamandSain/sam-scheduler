# Privacy

SAM Scheduler is a desktop app that works on your schedules, on your computer. This page lists everything SAM connects to over the network, and how you can check it yourself.

## No telemetry

The desktop app sends no usage statistics, identifiers or crash reports in the background. It does not check for updates on its own. Logs and crash reports stay on your computer unless you send them yourself.

## What SAM connects to

The desktop app connects when you use these features.

- **A shared SAM server.** When you open or share a project on a server, SAM connects to the address you typed: your company's own SAM server, or your company's server on Sam&Sain Cloud.
- **Sign in with Sam&Sain.** Only when you choose it: SAM asks your server which sign-in page to use and opens it in your browser.
- **Sam&Sain Cloud.** Only on a computer where you signed in with SAM Cloud, a separate program. When you open **File > Open Project**, SAM asks cloud.samandsain.com which companies and shared projects are yours, and your company's server for its projects. The sign-in sends this computer's name, so that you recognise it on your account page, and is kept by Windows Credential Manager or the Mac's keychain. Before you sign in with SAM Cloud, and after you sign out, SAM does not contact cloud.samandsain.com.
- **A SQL Server database.** Only when you connect to one yourself to read projects from it.
- **Links.** Help and other links open in your web browser.

The local AI agent connection (`sam-scheduler mcp`) talks only to the program on your computer that started it, through standard input and output. It opens no network port.

## The SAM server

The SAM server connects to the PostgreSQL database and, when your administrator turns on directory sign-in, to your directory (LDAP) server. It sends no email.

When an AI app starts OAuth sign-in with an HTTPS address as its client ID, the SAM server uses `reqwest` to fetch the app's public client metadata document at that address. SAM checks the client ID, app name and allowed return addresses before it asks you to approve access. The request sends no project data, cookies or SAM tokens.

SAM connects directly to a public IPv4 address for that host. It blocks private, loopback and link-local addresses and follows no redirects. The request has a five-second timeout. SAM waits up to eight seconds including the address lookup and rejects documents larger than 32 KiB.

## Links that open without an account

On a SAM server, people who may edit a project can make links that need no account. Whoever has a link sees what it shows, and none of them shows costs or resources.

- **Progress by phone** shows the project's name and, for the activities it asks about, their names, WBS and dates. The server keeps the name you wrote for the person, and their answers and notes. The link ends after 14 days, or with Stop Link.
- **The owner's page** shows the project's name, its dates, its milestones and how far the work is. It works until somebody stops it.
- **Tables for Excel** list the activities, milestones, dates, progress, float and checks of the projects their maker may open, and who last saved each one. They work until their maker stops them.

The two pages load nothing from any other address and set no cookies.

## Check it yourself

- The code that makes network connections is in `crates/lan-client` (the shared server, the sign-in and SAM Cloud), `crates/storage` (SQL Server reading) and `apps/server`.
- `apps/cli/tests/privacy_contract.rs` fails the build if a network library is added anywhere else.

Questions: hello@samandsain.com.
