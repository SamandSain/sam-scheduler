# Working together on a shared project

A scheduling team can keep its projects in one SAM database on the company's SAM server, so several planners open the same projects, see each other's saved changes and keep one set of records. IT installs and looks after the server (docs/SERVER-SETUP.md); this page is for the planners.

## Signing in and opening a project

1. File > Open Shared Project... Type the server's address the first time (IT gives it, for example `https://sam.yourcompany.local:8443`); SAM remembers it.
2. Sign In... with your SAM account name and password. If your server is set up for it, tick "Use my company directory password" and use your usual company password. The password goes to the server over its encrypted connection and is not kept on this computer; on Windows the sign-in is remembered for your Windows account until you sign out, on a Mac until you close SAM.
3. The list shows the projects you may open, in the server's project structure, with each project's status, data date and your access (Editor or Viewer). Select one and Open, or double-click it. Tick "Open projects together" to open several at once.

If the list says you are not signed in, choose Sign In. If SAM says the server's certificate is not trusted, IT has not yet installed the server's certificate (or the company's certificate authority) on your computer.

## Editing and saving

- Your changes go through Review Changes as on your own computer, and Save (Commit Changes, F10) sends them to the server. Refresh Data (F5) reads what others saved.
- If someone saved the project after you opened it, SAM refuses your save in plain words and writes nothing, so nobody's work is overwritten: Refresh Data (F5) reads theirs, then make your change again.
- A Viewer reads and prints but cannot save. An administrator gives roles in Admin > SAM Accounts... > Project Roles.
- Admin > Project Access... shows who holds a project and lets you take exclusive access (only you save while others read) and release it; an administrator can end someone else's.

## What the team shares

On a shared project these live on the server with the project, so the whole team sees the same:

- Schedule Health's items marked deliberate, with their reasons;
- the recorded submissions (UP01, UP02, ...) the Submission Pack compares against, with the copy of each submitted schedule, and the pack settings;
- saved Time Impact Analyses.

The files you make (sheets, PDFs, the pack's folder, exports) are written where you choose on your computer, as before.

## Accounts and passwords

- Change your own password: Edit > User Preferences > Password > Change Password... (the current one, the new one twice, then Confirm). Changing it signs that account out everywhere else.
- Administrators: Admin > SAM Accounts... lists every account (how it signs in, administrator, active or disabled, project roles). Add..., Set Password..., Disable, End Sessions (signs the account out everywhere), Make Administrator, Project Roles..., and tokens for scripts (New Token shows it once). Every change shows the server's preview first. Profiles... lists the named sets of project privileges (Viewer and Editor are built in).

## Signing out

File > Open Shared Project... > Sign Out, after closing the shared projects.
