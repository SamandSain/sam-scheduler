# Working together on a shared project

A scheduling team can keep its projects in one SAM database on the company's SAM server, so several planners open the same projects, see each other's saved changes and keep one set of records. IT installs and looks after the server (docs/SERVER-SETUP.md); this page is for the planners.

## Connect an AI app to your cloud or shared server

1. Sign in to SAM in your browser or open a shared project in the desktop app. Choose **Tools > Connect an AI Agent** and copy the address. It is your server address followed by `/mcp`, for example `https://team.example/mcp`.
2. In Claude or ChatGPT, add a connector. In Cursor, VS Code or Codex, add an HTTP MCP server. Paste the address, sign in and check the app, return address and account before you allow access.
3. Keep **Read only** for questions and previews. To allow saves, clear it and set the AI app to ask before every save. The app must show the preview first. SAM checks the changes and revision again. Only projects listed under **Admin Preferences > Options > Agents** allow the automatic save tool.

The agent sees the same saved projects as you, within your permissions. Refresh an open project to see a new revision. The agent cannot manage accounts, read files on the server or switch to another server.

For a script or an app that accepts a header, make a named personal token in the same window. Choose its access and an expiry of 1 to 365 days, copy it once and keep it private. Use `Authorization: Bearer <token>` in the app’s protected header settings. Never paste a token into a chat or command. The window shows the prefix, last use and expiry. Choose **Revoke** to disconnect. After a password reset, connect again. Administrators can also select a person in **SAM Accounts** and open **Connected apps**.

## Signing in and opening a project

1. Choose **File > Open Shared Project...** and check the server address. If it is blank, enter the address from IT, for example `https://sam.yourcompany.local:8443`.
2. Check the line at the top. A green dot means you are signed in. SAM shows the server and, when available, your account name in bold. If you see **Not signed in**, choose **Sign In...** and use the sign-in method your server offers. For a directory account, tick **Use my company directory password**. SAM sends the password over an encrypted connection and does not keep it on this computer.
3. The list shows the projects you may open, in the server's project structure, with each project's status, data date and your access (Editor or Viewer). Select one and Open, or double-click it. Tick "Open projects together" to open several at once.

**Sign In...** is disabled while you are signed in. To switch accounts, close your shared projects, return to **File > Open Shared Project...** and choose **Sign Out**. When the line changes to **Not signed in**, choose **Sign In...** with the other account. **Sign Out** is disabled while you are signed out.

On Windows, SAM can use your saved sign-in until it expires or you sign out. On a Mac, closing SAM also clears it. If SAM says the server's certificate is not trusted, ask IT to install the server's certificate or the company's certificate authority on your computer.

## Getting a project onto the server

A project gets onto the server when an administrator imports it: File > Import while you are connected to the shared server (the desktop's import then goes to the server and shows its preview first), or from the command line `sam-scheduler lan import-file ORIGIN FILE CONTEXT.json encoding=windows1252`, which shows a preview and one approval code, then the same command with the code at the end saves it. The administrator becomes the project's Editor; give everyone else Viewer or Editor in Admin > SAM Accounts... > Project Roles. The steps from an empty server are in docs/SERVER-SETUP.md section 4.

## Editing and saving

- Your changes go through Review Changes as on your own computer, and Save (Commit Changes, F10) sends them to the server. Refresh Data (F5) reads what others saved.
- If someone saved the project after you opened it, SAM refuses your save in plain words and writes nothing, so nobody's work is overwritten: Refresh Data (F5) reads theirs, then make your change again.
- A Viewer reads and prints but cannot save, and the project list labels a Viewer as a Viewer. An administrator gives roles in Admin > SAM Accounts... > Project Roles.
- When two people changed the same project, a merge keeps both sets of changes where they touch different records. A merged project is calculated only when the project is set to schedule automatically; otherwise SAM says the merged project has no calculated dates yet, so press F9. Reconnecting after working offline says plainly when your offline copy added nothing.
- Admin > Project Access... shows who holds a project and lets you take exclusive access (only you save while others read) and release it; an administrator can end someone else's.

## What the team shares

On a shared project these live on the server with the project, so the whole team sees the same:

- Schedule Health's items marked deliberate, with their reasons;
- the recorded submissions (UP01, UP02, ...) the Submission Pack compares against, with the copy of each submitted schedule, and the pack settings;
- saved Time Impact Analyses.

The files you make (sheets, PDFs, the pack's folder, exports) are written where you choose on your computer, as before.

## The history

**History**, beside Share at the right end of the menu bar, lists who changed what, newest first. What one person saves within 15 minutes is one line; an AI app is named with the person it worked for. Pick a line to see each change with the value before and after, how far the project finish moved and how many activities have new dates. Click an activity to go to it. The **Changes** tab of the Activity Details is the same list for one activity.

**Restore This Version** brings an earlier version back. SAM shows what would change first, then saves it as a new version. The versions after it stay in the history, so you can go back the same way.

- It needs the right to edit every part of the project and to see its costs and resources.
- Codes and fields of the project, the WBS and the resources, thresholds and reflections stay as they are today; the window names them.
- The dates come back with the next Schedule.

Somebody who may not see costs or resources sees the changes without them. Somebody who only opened the project's link sees no history.

## Your company in Open Project

If your company uses Sam&Sain Cloud, install **SAM Cloud**, a small program of its own, and sign in once in your browser. **File > Open Project** then shows the places at the left: On This Computer, your companies, and Shared with me. A company's list says who changed a project last and who has it open now.

- **Copy to Cloud** puts a copy of a project from your computer on your company's server, with its baselines, layouts and dates.
- **Copy to This Computer** brings a copy the other way.
- The two copies are separate from then on, and neither ever replaces a project. If the ID is taken, SAM asks for another one or finds one.

SAM never sees your password. Sign out in SAM Cloud, or on your account page, and the cloud projects are gone from SAM. The projects on your computer stay.

## Accounts and passwords

- Change your own password: Edit > User Preferences > Password > Change Password... (the current one, the new one twice, then Confirm). Changing it keeps the sign-in you changed it from open and signs the account out of every other password sign-in (another computer, another window or a script that signed in with the password); a script's account token is not a password sign-in and keeps working. An administrator who sets someone's password with Set Password... ends all of that account's password sign-ins.
- Administrators: Admin > SAM Accounts... lists every account (how it signs in, administrator, active or disabled, project roles). Add..., Set Password..., Disable, End Sessions (signs the account out everywhere), Make Administrator, Project Roles..., and tokens for scripts (New Token shows it once). Every change shows the server's preview first. Profiles... lists the named sets of project privileges (Viewer and Editor are built in).

## Signing out

File > Open Shared Project... > Sign Out, after closing the shared projects.
