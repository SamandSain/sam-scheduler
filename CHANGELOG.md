# Changelog

All notable changes to SAM Scheduler. Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.5.11]

- **MPP beside XER.** The schedule check page, Window Analysis and Time Impact Analysis open `.mpp` and `.mpx` files too. An `.mpp` gets the same 14 checks as an `.xer`.
- **Window Analysis with hours worked.** It separates progress from revisions also when the people on a started activity have hours of their own.
- **See the names before you import.** The last step of File > Import shows the first names of a file in other letters, with the choice of letters beside them.
- **Open your own file with one press.** In the browser version the button opens your computer's or phone's file chooser at once.
- **More messages in your language.** 95 messages that were still in English are now in all 14 other languages.
- **Dates in Japanese, Chinese and Korean** have the year first: 2027/03/01 in a table and 2027年3月 over the chart. User Preferences > Dates has the other orders. In the Windows app, Japanese letters now stand level with the numbers beside them.
- **AI apps** see which details each change needs, before they make it.
- **On a phone** the Additional Activities View stands under the first one, where all of it can be seen.

## [0.5.10]

- **Names in other letters.** An `.xer` with Persian, Arabic, Cyrillic, Turkish, Greek, Hebrew, Chinese, Japanese or Korean names comes in as it was written. SAM recognizes the letters by itself and says which it read.
- **See the names before you import.** File > Import shows the first names of such a file as they will come in. If they don't look right, choose the letters yourself under File encoding.
- **Messages in your language to the end.** Some began in your language and ended in English. That is put right in all 14 other languages.
- **On the command line,** `--encoding` names the letters for `bring`, `convert` and `lan bring`.
- **The browser version** shows SAM's icon in the tab.

## [0.5.9]

- **Say what a spreadsheet's columns hold.** Import a sheet on SAM Cloud whose headings SAM doesn't know, and SAM shows its first rows and asks. It remembers your answer for the whole company, so next month's sheet comes in by itself.
- **Dates like 03/04.** When every date in a sheet could be read both ways, SAM takes the reading that fits the durations and the links.
- **SAM's windows fit a phone.** Lists that stood beside each other, as in Columns and Bars, stand under each other. Turn the phone sideways and they are beside each other again.
- **Schedule, Check Schedule, Submission Pack, Maintain Baselines and Group and Sort** no longer have to be pushed sideways on a phone.
- **The browser version's messages are in your language.** Many were in English whatever language you chose, and a few read badly in English too.
- **All 14 other languages** have the help page about .mpp files now, and the messages about files you import.

## [0.5.8]

- **Import all your projects at once, on SAM Cloud.** Choose a folder, or drag it onto the page. SAM opens every schedule in it, subfolders and ZIP files too, and lists the projects. Tick the ones you want and choose who may open them. When they are in, each project's finish in the file stands beside SAM's.
- **The same folder again, any time.** SAM knows which files it has. A newer file becomes the next version of its project, and what somebody changed in SAM is never written over.
- **Import from a database.** File > Import from a Database lists every project of a scheduling database on SQL Server or in a database file. Send the ones you tick to SAM Cloud, or save them as files. SAM only reads the database.
- **A newer .mpp replaces the project.** File > Import offers Replace Project beside Add as copy for .mpp and .mpx files, on a server too. Your layouts and SAM's baselines stay, and Revision History keeps the version before.
- **Excel and CSV files too.** The import reads a spreadsheet by its headings: activity names and IDs, durations, predecessors, start and finish. Up to 2,000 rows a file.
- **Let people in afterwards.** Give access to all the projects you imported in one step, then or on a later day.
- **Open SAM from SAM Cloud and you are in.** Whoever is signed in on cloud.samandsain.com no longer signs in a second time in the browser version.
- **A link can open a schedule.** The browser version opens the templates and lessons of samandsain.com straight from a link, on a phone too. They open calculated. On a phone, "Tap here to schedule" takes the place of F9.
- **On a phone, a window's buttons stand at the foot of the screen.** They stood beside the window's fields before, out of sight: "Sign In" among them.
- **The browser version opens faster the first time.** It fetches 10 MB instead of 20, and shows how far it is. After that it is there in about a second.
- **Every task with other dates, by name.** The preview of an .mpp file named the first five tasks SAM dates differently. It lists all of them now, with the dates in the file and in SAM.
- **Baselines come along** from schedule XML files and from a database, as they did from .mpp files, and the project's own baseline is in its place.
- **A resource calendar SAM cannot use no longer stops a file.** The file opens, the resource works in the project's calendar, and SAM says so.
- **More schedule XML files open.** Files that name their release only in the schema line were refused.
- **Command line:** `sam-scheduler bring FOLDER` shows what SAM makes of a folder of schedules and changes nothing. `lan bring SERVER FOLDER --go` puts them on your own server.
- **Two administrators at once no longer block each other** when one imports a file while the other changes the groups.

## [0.5.7]

- **Projects planned in hours open in hours.** A shutdown whose jobs take 4 or 12 hours showed durations of "0" and "1" day, and a chart in weeks. It opens with "4h" and "12h" now, and the chart fills its width in days. Choose another format in Edit > User Preferences and it stays.
- **A large class works at full speed.** With 300 people working at once, each in a schedule of their own, half of the changes took more than 9 seconds. Now it is half a second, on the same computer. Upgrade the server to get this.
- **The Activity Network can be made larger.** It was always squeezed into its pane, and the magnifiers did nothing to it. Now they do, and so do Ctrl with the mouse wheel, two fingers on a touchpad and the buttons under the chart. Drag it to move around.
- **SAM on a phone.** In a phone's browser the bars took the screen and left a corner for the schedule. Now the schedule has the screen, with one row of buttons large enough for a finger, and everything else is in the menus. Swiping scrolls and never moves work.
- **The server in Docker.** An image to build and a compose file with its own database ([details](docs/SERVER-SETUP.md)).
- **The server waits for its database.** When a computer started both together, SAM could give up before PostgreSQL was ready. It waits up to a minute now.
- **Send Project says how to open the file without SAM.** The email has a line for people who don't have SAM, in your language. A box leaves it out.
- **Your own reports in your own build.** A company can add its reports, and files for its other programs, in one folder of the source. They stand in Tools > Schedule Reports under SAM's own ([how to write one](docs/OWN-REPORTS.md)). On Windows such a build has its own installer, and the general SAM does not replace it.
- **The preview of a report shows the page whole.** It had two thick scroll bars for the last few points of the page, and in the boxes at the top the small line touched the edge.
- **Hand In, in the browser version.** A course page that opens an exercise in SAM gets the finished schedule back with one press.
- **The filter's name stands above the table** when it belongs to the layout. It said "All Activities".
- **No "Nothing was saved" after saving.** Commands given their approval code, such as `lan import-file`, saved and then said so in the answer's text.

## [0.5.6]

- **.mpp files look the way you know them.** An .mpp opens with the columns, blue bars, links and resource names of the program it was made with, on the screen and in print. View > Layout > Open changes between that look and SAM's own at any time, for any project.
- **Every report on the list runs.** 84 built-in reports now have their pages: schedules and float, logic, costs and earned value, resources by day, week and month, risks, issues, and who may open what on a shared server.
- **Costs so far, as in your file.** After an XER import, the actual cost and the cost at completion of resources stayed empty, and with them the cost and earned value columns. They show now, also for projects you imported earlier. The files SAM exported had them all along. Earned value no longer waits until you type a percentage for every activity: it goes by the activity's percent complete, or by the technique you chose for its WBS element.
- **Every assignment of your file shows.** After an XER import, SAM left out the resources on Level of Effort activities and on activities whose duration type is Fixed Units or Fixed Units/Time. They stand in Resource Assignments now, and their hours and costs count. The files SAM exported had them all along.
- **Convert a whole folder.** `sam-scheduler convert FOLDER --to xer` turns .mpp, .mpx, .xml and .schd files into XER. `--to mpp` and `--to xml` go the other way. A log says what was left out and which dates differ from the file.
- **Classes work in groups.** A class works on an exercise alone, in groups with one schedule each, or everybody in one. One person hands in for the group, and the teacher sees who changed what. Upgrade the server to get this.
- **A server for one class.** The teacher also says who may send links, and whether students make projects of their own ([details](docs/CLASS-EXERCISES.md)).
- **More people at once on a shared server.** The server uses all the cores of its computer. Upgrade the server to get this.
- **Persian reads from the right everywhere.** This includes sentences that begin with a Latin word, the reports' pages, and the words for the two sides of a column or a bar.
- **Trace Logic's page speaks your language.** So does the Projects chart. Both had English words in every language.
- **The window keeps its size** when the text size isn't the standard one.
- **The first print has the right time.** The first print after SAM started could carry another hour, and in the evening another day.
- **Commands side by side.** When several `sam-scheduler` commands wrote into one folder at the same moment, one of them could lose its file and fail. That no longer happens.

## [0.5.5]

- **.mpp files, both ways.** SAM opens .mpp files, from 1998 to today's: choose one in File > Import, or drop it on the window. It also saves them, in File > Export. SAM does both itself, on your own computer. When it opens a file, the report compares SAM's dates with the file's and names every task where they differ. The activities stand in the order of the file, with dates at once, and from then on the dates move by themselves after each change. A file with a password has to be saved without it first. Files planned backwards from the finish date open too, with their dates.
- **SAM in Persian.** Choose فارسی in View > Language. Menus, windows, messages and reports are in Persian, the program starts at the right edge, and dates are Shamsi, such as 1406/03/31, with weeks that begin on Saturday. Your files keep their usual dates, so they open everywhere. A new project on your computer starts with Iran's 44-hour week and its fixed public holidays; add the religious holidays yourself. User Preferences > Dates changes the calendar in any language.
- **MSPDI XML files open in the other program and keep their dates.** Before, it refused the whole file when a calendar's name was longer than 51 characters. Calendars from some XER files arrived without working hours. Progress didn't arrive, open work began before the data date, and short tasks became a day long. If you sent somebody such a file, export it again.
- **Links and resources, typed.** Write 3FS+2d into the Predecessors or Successors column, by Activity ID or line number, with commas between several. Write Crew[50%], Crane into the Resources column; a new name makes a new resource, and SAM shows it before it is saved. The cells show the kind of link and the lag, in prints too.
- **Summaries from the table.** Alt+Shift+Right puts the selected activities under the one above them, and Alt+Shift+Left takes them out. The links of the new summary go to the activities under it.
- **Constraints and deadlines, typed.** Constraints and their dates can be changed in the table, with a column for each date. A deadline is Finish On or Before.
- **More keys.** Ctrl+F2 links, Ctrl+Shift+F2 unlinks, Ctrl+D fills down, Ctrl+/ and Ctrl+* zoom the time scale. A duration of 0 makes a milestone, and a length of time makes it a task again. Help has a page for people who used another program before; it says what has another name here.
- **Large live projects stay quick.** When somebody saves, the others get the change alone, not the whole project again. Upgrade the server to get this.
- **Look at an older version.** In a shared project, History > Open This Version shows the project as it was then, to look at, print or export. Nothing in it can be changed, and one button leads back to today. Upgrade the server to get this.
- **More works in a shared project.** Columns, Filters, Collapse To, Link Activities, Delete, Window Analysis and adding a WBS element were in the menu, but SAM answered that they were unavailable. Settings, Defaults, Funding, Codes, Notebook and Budget were missing on the project's own page. They are all there now. Fill Down over several activities is one review and one saved change. Must Finish By, the numbering of new activities, what counts as critical and summaries from the table need the new server.
- **A second copy of a project keeps everything.** When a file's Project ID was already in SAM, or you changed a Project ID, the notes, codes, expenses, risks and thresholds from the file no longer showed, and an exported XER could give numbered WBS elements a new code. Both are right now, also for copies you made earlier. If you sent somebody an XER of such a copy, export it again. Schedule Health marks and recorded submissions stay with the project too; SAM brings back those left behind earlier.
- **One file for a whole project.** Export a project as .schd and it holds everything: the schedule, its baselines and layouts and, if you want, its analyses, submissions and marks. Double-click it on Windows, or drop it on SAM, to open it ([details](docs/SCHD-FILE.md)).
- **Prints the way contracts ask for them.** New columns for predecessors and successors, a row for the years on the time scale, arrowheads, the critical path's links in red, a coloured heading, and codes such as tender items beside the activity's name. Dates and numbers are no longer cut off, and a milestone shows only the date it has.
- **The activity table follows your WBS.** Elements stand in the order of the WBS window: 1, 2, 10. They used to go by the text of their codes: 1, 10, 2. Prints too. WBS paths read as you numbered them, such as S27-01.1.1.
- **Wizards are shorter and hold still.** The buttons stay in one place from page to page. New Project, Import and Export are done when you press Finish, and a line on each page of New Project says what is still missing. The preview of an import says what concerns your file; the rest is one click away.
- **No more buttons that do nothing.** Menu entries and buttons that were always grey are gone. The Reports window lists the reports SAM can run. Online Help opens SAM's guide on the web, or your company's own help pages if you enter their address in Admin Preferences.
- **Alt+F4 closes the window in front.** With New Project or any other window open, it used to close SAM.
- **The setup starts SAM.** After an update it used to end in the list of databases.
- **Finished work stays finished.** After Schedule, Review Changes no longer says that finished work ends later.
- **Safer inside.** Libraries with known faults are updated, among them one that could let a crafted message stop a shared server. Upgrade the server to get this.

## [0.5.3]

- **Excel files you can read right away.** Columns are as wide as what they hold, and the bars of a look-ahead are coloured day columns. A stray control character in a name no longer stops an export: SAM leaves it out and tells you where the first one was.
- **You see what moved.** A bar whose dates changed glides to its new place, whether you changed it or somebody else in a live project. Other people's pointers glide too.
- **Comments show at once.** When somebody comments on an activity in a live project, everybody on the team sees it right away, and the message line says who wrote it and where. The Discussion tab is now there from the start in a shared project; before, you had to turn it on. Upgrade the server to get this.
- **Everybody keeps their colour.** Somebody who loses the connection for a moment comes back to a live project in the same colour.
- **The server's setup no longer shows your password.** `sam-server setup` and `sam-server set-password` show nothing while you type and ask twice. The command line now asks for passwords on Mac and Linux too, where it used to refuse.
- **SAM's own server, step by step.** The [server guide](docs/SERVER-SETUP.md) starts with a short way for Debian and Ubuntu now, followed word for word on clean systems. On a new server, the empty list of projects tells you how to start your first one.
- **SAM Cloud is easier to find.** If you don't use it yet, the Welcome window and Open Shared Project have a button that opens its web page. SAM itself still connects to nothing on its own.

## [0.5.2]

- **Teams no longer wait for each other.** With several people at work on one SAM server, every change waited for everybody else's. Five people in schedules of 3,000 activities, all changing something at once with a full recalculation: about 8 seconds a change before, less than half a second now. The server also needs less memory. Upgrade the server to get this.
- **Live projects run smoother.** When somebody saved, SAM worked out the whole schedule again on everybody's computer to check the server's dates. It takes them as they are now, in the browser too.
- **Several projects open at once.** Each change is faster when you have more than one imported project open.
- **Schedule Health follows the published 14-point standard.** Its limits are now the standard's own: none allowed for leads, negative float, invalid dates and missing resources, 5% or less for hard constraints and high float. Start On or Before and Finish On or Before count as hard constraints. Missed activities are those that were due by the data date. Your project may pass more or fewer checks than before. Targets you set yourself stay ([details](docs/SCHEDULE-HEALTH.md)).
- **SDEF files are complete enough for U.S. federal construction contracts.** They carry costs, early and late dates, float and the standard activity codes. Projects with resources, level of effort activities and Start On constraints go out too. We could not try such a file in a government system yet; SAM says so after each export.
- **Windows fit the screen.** SAM opens in the middle of the screen and never larger than the room there. A large window whose content just fitted flickered; it stands still now.
- **SAM's shared server for Linux, ready to run.** The download page has it now, with SAM for the browser in it: people on Linux can use SAM from your own server. It starts on 64-bit Linux systems from about 2019 on, such as Ubuntu 20.04, Debian 12 and Rocky Linux 8. The [server guide](docs/SERVER-SETUP.md) works step by step there now; followed to the letter, the old one stopped at the first setup.

## [0.5.1]

- **Progress by phone.** Ask somebody on the site how the work is going with a link: File > Progress by Phone. It opens on any phone, with no app and no account, in 14 languages. They tap Started or Finished, set the day, say how many working days are left and add a note. The schedule stays as it is until you have looked the answers over. For projects on a SAM server ([details](docs/PROGRESS-BY-PHONE.md)).
- **Exercises for a class.** A teacher gives out a project, every student works in a copy of their own and hands it in. Results shows who handed in, when their project finishes and what differs from the answer, and goes to Excel. For SAM servers where people open only their own projects ([details](docs/CLASS-EXERCISES.md)).
- **Your company on Sam&Sain Cloud.** The company's page now shows every project with its finish, how that moved and which checks newly fail; who is in which project; updates to approve; the hours each person and machine is needed; calendars that differ between projects; and the organization. An owner can follow a project on a page that needs no account, and Excel can read tables that stay up to date.
- **The longest path of any project,** on the command line and for AI apps, also when the project finds its critical activities by total float. Before, you had to change that setting and schedule again.
- **A window analysis and a time impact analysis name their files without the folders,** so a report you send says nothing about your computer.
- **Chinese, Japanese and Korean in the browser.** SAM offers them there too, on a shared server and in the try-out, and shows names in these languages whatever language SAM speaks. Reports saved as PDF have the letters as well.
- **MSPDI XML, MPX and SDEF files on a shared server.** Import there takes them, in the browser too. Before, only the desktop app opened them, into a workspace on the computer.
- **Excel files on a shared server.** SAM refused to send a workbook to the server, and a shared Excel template too. Both work now, on the desktop and in the browser, and no project has to be open first.
- **Carry on where you left off.** The Welcome window offers the project you had open last, by its name, also one on a server.
- **A printed schedule speaks one language.** The legend, the page number and the filter line of a print are in SAM's language too. Names you gave to bars stay as they are.

## [0.5.0]

- **Paste a table from Excel.** Copy rows in Excel, press Ctrl+V in the Activities window, and they are activities: names, durations and what comes before what, scheduled at once. SAM works out what each column holds and shows it first; row numbers, 3SS+2d and headings in 14 languages are understood. One Undo takes them all back. Activities copied in SAM go to Excel the same way.
- **History of a shared project.** The new History button, beside Share, shows who changed what and when, with the value before and after, how far the project finish moved and how many activities have new dates. Changes one person makes close together are one line. An AI app is named with the person it worked for. The Changes tab of the Activity Details is the same list for one activity.
- **Bring an earlier version back.** Pick a version and choose Restore This Version. SAM first shows what would change, then saves it as a new version, so nothing is lost. The dates come with the next Schedule.
- **Your company's projects in Open Project.** Sign in once with SAM Cloud, a small program of its own, and Open Project shows your company's projects beside the ones on your computer: who changed them last, and who has them open now. SAM never sees your password. Without SAM Cloud, nothing about the cloud shows in SAM.
- **Copy a project both ways.** Copy to Cloud puts a project from your computer on your company's server, with its baselines, layouts and dates. Copy to This Computer brings one the other way. Neither ever replaces a project.
- **Shared server: the list of projects opens faster,** above all with many large projects. The server reads each project once and remembers what the list needs.
- **Schedule says what it does.** F9 now says first when the project finishes and how far that moved, how many activities finish later or earlier, and lists them, the largest move first. Every single value is one click away. Before, it was only the list of values.
- **Every window can be closed on a small screen.** In a low browser window the Close button of Help and nine other windows was out of sight. It is always in view now. Buttons are not cut off at the side any more either, also in languages with long words.
- **More of the schedule on a laptop, in the browser.** The toolbars keep to one row, and the details open when you choose an activity.
- **Printing from the browser has every letter.** In Polish, Russian, Turkish and other languages, a print or PDF of the Activities window made in the browser had question marks in place of some letters.
- **Times on your own clock.** Comments, notes on issues, notices, timesheets and jobs show the time where you are. Before, they showed the server's time (UTC): a comment written in the evening in Toronto carried the next day's date.
- **In the browser on a shared server,** SAM now starts in your language too. Before, only the try-out page and the desktop app did.

## [0.4.12]

- **SAM in your language.** French, Spanish, Portuguese (Brazil), German, Italian, Dutch, Polish, Russian, Turkish, Indonesian, Chinese (simplified), Japanese and Korean. SAM starts in your computer's language if it has it; View > Language changes it at any time. Your project names, activities, codes and notes stay as you typed them. They use the terms planners use, but no native planner has checked them yet: each language is one text file, and corrections are welcome.
- **Reports and printed pages in your language too:** look-ahead, progress, critical activities, milestones, baseline variance, Schedule Health, Time Impact, Window Analysis, Schedule Comparison, the submission pack and its narrative. Data files (CSV, JSON, XER) stay in English, because other programs read them.
- **Printed reports show long text whole.** The advice on how to fix a failed check runs over as many lines as it needs. Before, it was cut off at the edge of the page.
- **Plainer reports.** The changes since a submission, the Time Impact and the Window Analysis files no longer show SAM's internal names for constraints and schedule options.
- **Easier to see what is selected.** Blue means selected or ready to click; everything else is grey. A selected row carries a marker in every list.
- **A grey button says why.** Open Projects, Schedule, relationships, WBS, step templates, calendars and others name what they still wait for.
- **Resource leveling:** a crew on a calendar that belongs to the project is leveled. Before, SAM left out all resources of such a file without saying so.
- **Large schedules open and change faster.** A saved schedule whose dates SAM has checked is not calculated again.
- **Shared server:** when very many people work at once, it says that it is busy instead of reporting a server error. The Linux server gives memory back after a large project was open.

## [0.4.11]

- **One button to start.** On a computer that is new to SAM, the first window has a Start button. It makes the file your projects are kept in, adds two sample projects if you want them, and opens SAM. You no longer have to make up a login name and a password. The full database set-up is still one press away.
- **No password, no sign-in window.** If your only database has no password, SAM opens it straight away. A database with a password still asks for it.
- **Type right away.** New Project and New Activity put the cursor in the first box, and Enter presses Next or Finish. Before, a name you typed could go nowhere.
- **Ctrl+S saves,** the same as F10. Before, it did nothing in the desktop app.
- **Windows stay open.** A click beside a window no longer closes it and loses what you typed. Esc still closes it.
- **New EPS rows are kept** when you press Close, choose another row or press Add again.
- **Report a problem.** SAM keeps a log on your computer. When SAM closes because of an error, a window opens and helps you email us the log as a file. After a freeze SAM offers the same, and Help > Report a Problem does it at any time. The log leaves out your schedule and the names of projects, activities and files, you can read all of it first, and nothing is sent unless you send it.

## [0.4.10]

- **New Project works in a new workspace.** A new workspace had no project folder (EPS), so Finish stayed grey and the window did not say why. SAM now makes the first folder, "Projects", when you open New Project, also in a workspace you already have.
- **The window says what is missing.** While Finish is grey, a line names what it still needs, such as a Project ID.

## [0.4.9]

- **Work in one project together.** On a shared server you see who else has the project open, where they are, and their changes as they make them. Click somebody's circle to follow them. Changes save by themselves, and Undo takes back only your own.
- **Share a project.** The new Share button gives one project to somebody by email or with a link, as Viewer, Commenter or Editor. People outside your team see only what you shared. They see no costs or rates unless you turn that on. Projects others share with you are in Open Project under Shared with me. On your own server, sharing outside your team is off until you turn it on.
- **Hidden costs on a shared server: update if you use this.** An account whose security profile hides costs could still receive them inside the kept copy of an imported file, inside baselines, and in a few saved records. The server now takes them out everywhere. These accounts can also open a project that has been scheduled, which failed before.
- **Circular relationships.** When relationships run in a loop, a new window shows every loop, suggests which relationship to delete, and says why. Schedule opens it when it finds one.
- **Trace Driving Path** has a window of its own.
- **Schedule Comparison setup** starts with quick choices and lists the submissions you recorded.
- **Earned schedule in the Baseline Variance report:** SPI(t) and the finish at the current pace.
- **Gantt:** the shaded days are the project calendar's own days off and holidays, not always Saturday and Sunday.
- **Small screens:** windows fit the smallest screen SAM supports.
- **Server:** when many people save at once, requests wait their turn instead of being refused.

## [0.4.8]

- **Schedule Comparison shows its results.** A new Results tab says how many days the project finish moved, then gives you a chart with dates on it, every milestone that moved and by how much, and every change in one list. Before, the changes were only in the report file.
- **A report you can print.** The comparison's HTML report now starts with the project finish, the milestones and the dated chart. Open Report opens it in your browser.
- **Leveling priorities from your file.** An imported schedule's own list of leveling priorities is now read, in its order. You can also level by Late Start, Late Finish, Free Float and Remaining Duration.
- **Hand over a whole project in one file.** A SAM project file (.sam.json) now keeps the baselines, layouts, leveled result and scheduled dates. If the workspace already has a project with the same ID, the file comes in as a copy, with everything in it.
- **Leveled results stay after an update.** Updating SAM used to set a saved leveled result aside. It now stays when the new version levels the project the same way.
- **More MSPDI XML and MPX files open.** Durations with seconds, inactive tasks, links on summary tasks, lags in elapsed time or percent, and work weeks of their own used to stop the whole file. They now come in, and the import report names anything that was changed or left out. Durations in elapsed time and tasks on a crew's own shift now get the right dates.
- **Dragging a bar across a holiday** no longer makes the task a day too long.
- **Window Analysis chart.** The dates along the chart no longer run into each other on long projects.
- **More accurate dates and costs.** Fixes to assignments that start later than their activity, late dates of assignments, driving paths, free float, the planned duration of finished work, and the rounding of costs.
- Schedules saved by earlier versions open with the dates you saved. If one of these fixes changes a project, it says Not scheduled until you schedule it again.

## [0.4.7]

- **Teams on a shared or cloud server.** A server can now open every project to the whole team: editors can change them and viewers can only look, including projects added later. A role you give one person on purpose still wins. Set `SAM_TEAM_ACCESS=on`.
- **Editors can add projects.** A server can now let every editor make a new project or bring one in from a file, not only administrators. Replacing and deleting a project stay with administrators. Set `SAM_EDITORS_ADD_PROJECTS=on`.
- **Lost passwords.** `sam-server set-password ACCOUNT` gives an account a new password from the server computer. Use it when an administrator forgets theirs, or after you restore a backup on another server.
- **Security.** Other websites can no longer show SAM's browser app inside their own pages.

## [0.4.6]

- **Resource leveling.** Level Resources now works on projects made in SAM that use Start-to-Start, Finish-to-Finish or Start-to-Finish relationships, leads and lags, or activity constraints. Before, SAM refused to level them. Activities are delayed only where a resource would be overallocated, and every relationship and constraint still holds on the leveled dates.

## [0.4.5]

- **Projects on a shared or cloud server.** Commands that used to be unavailable in a server project now work there: activity, project, resource and role codes, calendars, reports, tracking layouts, layouts, Global Change, Replace, Spell Check, Top Down Estimation, Resources by Role, project expenses, resource curves and shifts, and Revision History. Each change is checked and saved on the server as one step. The few commands that still can't run in a server project are greyed out and say why.
- **SAM in the browser.** The menus only show what works in a browser. File has Open Project, Save Changes and Sign Out. Reloading the page keeps you signed in and reopens your project, and SAM asks before you leave with unsaved changes. Export downloads the file to your browser's download folder.
- **Preferences.** Your display settings now apply as soon as a server project opens.
- **Security.** The secure connection used for SQL Server and the Windows sign-in to SQL Server now use current library versions.

## [0.4.4]

- **Signing in to a shared or cloud server.** Every window with sign-in controls now shows clearly who you are signed in as and on which server, with a green mark and your account name. While you are signed in, Sign In is unavailable: sign out first to use another account. While you are signed out, Sign Out is unavailable.
- **Importing XER files.** When a row in the middle of an XER file has more fields than its table, SAM now names that row's problem. Before, it could say the file might be cut off.

## [0.4.3]

### Fixed
- MSPDI XML and MPX keep Activity IDs, the project's ID, relationships, calendars, activity types and assignment rates through a round trip, and the re-imported project schedules. MPX keeps them in text fields of SAM's own files (it has no field for an activity's calendar). Other readers may show them as plain text. Start On and Finish On constraints are written as Must Start On and Must Finish On in MSPDI XML.
- A finished activity keeps its original duration in calculated XER, XML and Excel exports. XML physical percent complete is read as a percent.
- Every import path runs the same checks as inspect-xer: an unknown release stamp (such as 99.9), text that is not valid UTF-8 in a file declared utf8, and a file cut off before its end are refused with plain messages; XER import accepts up to 256 MiB (inspect-xer 128 MiB). Export date and currency are checked for every project. `version=22.12` is accepted.
- Backup rotation removes the workspace's own older backups when the folder is a relative path. `time-impact --save` refuses an existing name unless `--replace` is given.
- Progress This Period counts starts and finishes on the `--from` date.
- Shared server: one approval code for an import; `lan import-file` puts a project file on the server; passwords from a file or standard input; a Viewer is not listed as an Editor; a merge of a project set to schedule automatically is calculated; reconnecting offline says when nothing was added; clearer lock and broken-pipe messages.
- Command line: `version`, short usage for a wrong command, `import-xer-actions` named when a second update is refused, `Written: FILE` after reports, plain messages for missing files, non-JSON files and unknown projects, a short `progress-sheet apply`, contents.txt lists the zip.
- Guides refreshed: saved records are inside the workspace file, agents can save and delete a Time Impact Analysis, the agent connection lists 180 tools, `progress_sheet.import.*` operation names, new notes on file-format limits and on putting a project on the server.

## [0.4.2]

0.4.2 fills in parts of features SAM already has.

### Added
- The Submission Pack prints every layout you tick, each to its own PDF named after the layout, and remembers your choice for the project. On the command line, `sam-scheduler submission-pack --layout NAME` picks a layout; repeat it for several.
- Group and Sort's Page Break works: File > Print, Print Preview and the PDF start a new page at each band of a ticked level, with the headings above it carried onto the page.
- Window Analysis: Add Revisions... lists the project's baselines too.
- Agents connected through the MCP tool server can save a Time Impact Analysis in the workspace and delete a saved one (`time_impact.save`, `time_impact.delete`); each is a Preview that a person approves before it is written.
- Assign Resources and Assign Roles have a working Replace button. It swaps the resource or role on the selected assignment and keeps its units, units per time, curve, cost account and other settings; it is refused on an activity that has started.
- Agents can bring in a returned progress sheet (`progress_sheet.import`).

### Changed
- On large projects the screen updates about 30% faster after each edit (100,000 activities: 1.5 seconds, before 2.2), and saving a 100,000-activity project takes 3.8 seconds instead of 4.7. Undo keeps one copy of an imported project's original file instead of one per step.
- Help and messages that still said SAM could not do something it now does are corrected: the import message for a project linked to other projects, the calendar and milestone help, and the command line's Time Impact Analysis help, which now names its PDF output.

### Fixed after an independent check of 0.4.1
- Your saved work is inside the workspace file: Schedule Health's deliberate marks, saved Time Impact and Window Analyses, submission records with their schedule copies, and pack settings used to be kept in folders beside the workspace. A backup now carries all of it and checks it before it says "Backup verified". The first time 0.4.2 opens a workspace it copies those folders into it once and leaves the old files as they were.
- Backups never remove another workspace's backup: each workspace has its own ID, backups carry it in their name, and keeping only the newest backups removes only that workspace's own. Backups made by an older version are never removed by rotation, and the output says how many were left in place.
- MPX export of a project that came from an XER file writes its resource assignments, and the export receipt counts them and says how many were left out and why.
- SAM opens its own XML and MPX exports of a project with progress; before, it refused them when an assignment of a started activity had no actual work yet.
- Progress This Period counts starts and finishes separately, so an activity that started and finished inside the period counts as both.
- The default XER version is named "22.12 and later", the header the file carries; "25.12 or later" is still accepted on the command line and by agents.
- An XER file that ends before its last line is refused at import instead of being imported without its relationships.
- The disk space needed is about 300 MB, not 150.

### Fixed while walking SAM's hands-on course
- Two updates of one project can sit side by side. Create New Project on a project whose ID is already in the workspace adds a copy named ID-1, then ID-2, and leaves the stored project as it is. This works for XER and MSPDI XML files, on the command line, for agents and on a shared server.
- The desktop's XML import and the shared-server import let you choose Replace Project or Add as copy for each project in the file that is already stored.
- XER export writes project IDs of up to 40 characters, as the file holds; it refused IDs longer than 20 before.
- Calendars show their names, for example "Standard 5 Day", instead of "Calendar 1001: Standard 5 Day". Files keep the calendar's ID as before, and layout filters saved on the Calendar column still match.
- The Calendars window says when the project also uses calendars of another type, and where they are listed. A calendar that came in from an XER file as a Global calendar is listed under Global.
- On a shared server, the open project shows its checked-in state as soon as you check it in, and a lock change updates the read-only mark and the Projects list.
- Automatic safety backups carry the workspace's ID in their name, as Back Up Now's do, and keeping only the newest removes only that workspace's own. Backups named the older way are still listed and are never removed.
- Admin's workspace window says when a new workspace needs nothing done; Upgrade there is optional.
- Schedule Health's Check Schedule Parameters... button opens its window; before, it did nothing.
- After Undo Last Import, its receipt stays in the status bar.

## [0.4.1]

### Fixed
- Marking an activity with resource assignments Finished in Activity Details works; an actual date after the data date is still refused, and the message says how to move the data date first.
- Report dates of started and finished activities carry the "A" (actual) mark in the PDF, HTML, Excel and Print Preview.
- After an edit, the Activities table, the Gantt bars and the details keep the last schedule's dates until you schedule again (F9); a new activity shows its dates at once; a project saved by an earlier version opens with its dates showing. These dates are for the screen only: the CSV export leaves them blank and the Submission Pack asks you to schedule first.
- The WBS window shows the project ID, its own column headings and each element's lowest total float; Maintain Baselines stays open after Add and lists the new baseline with a readable ID; a calendar added from the Global list is a Global calendar; the XER export of a project made in SAM starts with today's date and the base currency filled in; the WBS, calendar, predecessor and successor drop-downs show the chosen item's ID and name.
- Trace Logic and Activity Network boxes show total float, durations, start and finish. Schedule Health's logic check no longer counts the project's own first and last milestones as missing logic, and the critical path length index shows its working. Print Preview opens fitted to the page width. Window Analysis: the heading line stays clear of its labels and the forecast chart shows whole.
- A name too long for its column ends in an ellipsis and shows in full when you point at it; the Activity ID column widens under nested WBS bands. Clicking a bar on the Gantt chart selects its activity and right-clicking it opens the chart's menu. `sam-scheduler COMMAND --help` prints that command's help.

## [0.4.0]

### Added
- Schedule Health (Tools > Schedule Health...): the 14 standard schedule checks with targets, what to fix first, the critical path test, the critical path length index, review items a reviewer will ask about, and deliberate marks with the reason; HTML, Excel, PDF and JSON.
- Schedule Reports (Tools > Schedule Reports...): look-ahead, progress this period, critical activities, milestones, baseline variance, open ends and constraints; Print Preview, PDF, HTML and Excel.
- Submission Pack: the schedule file, health report, changes since the last submission, layouts, reports and a narrative draft with each file's SHA-256, in one zip; the next pack compares against it.
- Excel progress sheet: one sheet per WBS for the field; brought back through Review Changes with every change and problem listed in plain words.
- Time Impact Analysis: an event's new activities inserted into a copy of the update; the finish without and with it, the delay, the float used, the milestones moved and the driving path.
- Window Analysis can add a project's recorded submissions as updates and exports PDF.
- Every one of these from the command line (`health`, `schedule-report`, `submission-pack`, `progress-sheet`, `time-impact`) and for an AI agent through MCP.
- New guides: the project documentation, SCHEDULE-REPORTS.md, SUBMISSION-PACK.md, PROGRESS-SHEET.md, TIME-IMPACT-ANALYSIS.md.

- Working together: SAM's own shared server so several planners work in one SAM database (File > Open Shared Project..., Sign In, each project's Editors and Viewers, exclusive access, a save over someone else's newer one refused in plain words, Change Password). The team's Schedule Health marks, recorded submissions, pack settings and saved Time Impact Analyses are kept on the server, and the progress sheet works on a shared project.
- For IT: a settings file, `sam-server setup`, a Windows service, a nightly backup with `verify-backup` and `restore-backup`, a /health address for monitoring. New guides: the project documentation.
- A started activity's resource assignments take its actual start (a finished one's its finish), so the exported file carries them; the longest path is listed in its logical order in the reports and the narrative; the progress sheet shows planned dates for a project not yet scheduled in SAM, takes a milestone with one day in both cells and a finish written beside last week's remaining days; a Schedule that runs past the dates SAM can calculate names the activity to check.
- Each person changes their own password in Edit > User Preferences > Password; doing so signs that account out everywhere else. Sign In now waits for the server's answer. A Mac and a Windows PC worked on one shared project.
- The progress sheet prints for the site: each sheet on one landscape page with every column and the headings on every page.
- The exported file's remaining units per hour agree with the activity's remaining duration, so a program reading the file keeps the remaining duration.
- Schedule Health's critical path test works on resource-loaded schedules of every duration type; before, on a schedule whose assignments keep their units per hour, it said the copy could not be calculated.
- After a progress or duration change, each assignment's units and units per hour follow the activity's duration type, in SAM and in the exported file, for all four duration types; an activity set back to Not Started has its planned units again.
- On a project made in SAM, the progress sheet and a typed remaining duration now update activities with resource assignments, and the sheet's review lists the units that move.
- The server creates its private key and secret key readable only by administrators and the service (owner only on Linux and macOS), and `sam-server check-settings` warns about a key file other users can read.
- Tools > Connect an AI Agent... names the AI apps and gives each app's own entry and where it goes; on a Mac, an agent reaching a shared server uses a token from SAM Accounts.
- Safer imports: a workspace backup before every import, File > Undo Last Import, accented letters and notes with line breaks read as written, files dropped on the window.
- Gantt linking: drag between bars to add a relationship (through Review Changes), double-click a line to edit it, Ctrl + wheel zooms the timescale.
- A notice after an unexpected stop; a relationship loop names its activities.

### Changed
- Large schedules are much faster: at 100,000 activities, open 71 s to 11 s, apply a schedule 55 s to 2.5 s, save over 13 minutes to 5 s.
- The desktop keeps every fix of 0.3.0.

## [0.3.0]

### Added
- Window Analysis (Tools > Window Analysis...): compares a project's schedule updates one period at a time. For every window it shows how far the forecast finish moved, which activity on the driving path moved it, and how much of the move came from progress and how much from changes to the schedule, using the half-step split, which adds up exactly. Driving path, progress and revisions are listed per window; update checks are included. SAM recalculates every update and lists any difference from the file's own dates; the updates are never changed.
- Your own note and cause code per window; saved analyses; export to HTML, Excel and JSON.
- The same from the command line (`window-analysis`) and for an AI agent through MCP (`window_analysis.run`).
- Monthly updates saved as separate projects are recognised as one series.
- Connect an AI Agent (Tools > Connect an AI Agent...): sets up an AI tool that supports MCP. It shows the entry the AI tool needs, filled in for the open workspace or shared server, with the program's full path; Copy puts it on the clipboard and creates the export and import folders. Read only, the one-time sign-in for a shared server, and who approves saves are in the same window.
- New guide: the project documentation.

### Changed
- The project changes report (`project-changes`) handles two relationship types between the same two activities.
- The desktop keeps every fix of 0.2.11.

## [0.2.11]

### Changed
- The command line tool and its MCP tool server are complete for planning work: 162 MCP tools, each described and callable. Every command-line operation an agent needs for planning is also on MCP: planning edits, EPS, portfolios and OBS, copy and delete, backup and restore, reports, the checker, schedule comparison, group scheduling and leveling, and resource copy.
- The command line's help is rewritten in plain words (`help` is a short overview, `help all` lists every command).
- A file that is missing a table a step needs now says so in plain words; refusals say what to do next.
- New guide: the project documentation.
- Enterprise-database tools are no longer offered on MCP.
- The desktop keeps every fix of 0.2.10.

## [0.2.10]

### Changed
- Fill Down (Ctrl+E) and range copy / paste (Shift+Ctrl+C / V) now work in the tables.
- A plain Schedule after Apply Actuals keeps the prices Apply Actuals gave; a second Apply Actuals at the same date says there is nothing to apply.
- Restoring one project keeps its responsible managers.
- The Projects table no longer keeps redrawing while a cell is edited.
- The small window's side column and Details tabs fit (the tabs scroll by arrows); tab pages are framed under their tabs; the Details pane can be dragged taller.
- Check Schedule's Overwrite Existing works.
- Clearer messages in the Import windows.
- Many smaller fixes.

## [0.2.9]

### Changed
- Windows laid out to one set of rules: sized to their contents, fields lined up, grouped in boxes, compact tables.
- Bars, Timescale, Page Setup, Check Schedule, Find, Export, Filters, Columns and the code windows rebuilt.
- Print Setup opens the computer's own printer box.
- The Longest Path filter works after Schedule.
- Many smaller fixes.

## [0.2.8]

### Changed
- Windows rebuilt to one shared layout: sections, bands and forms line up the same way in every window.
- Icons beside commands, stronger grid lines and clearer band colours.
- Group and Sort options in layouts: group levels, alphabetical bands, group totals and grand totals in the layouts report.
- Mac file picker and per-user folders (introduced in the 0.2.7 rebuild) carried forward.

## [0.2.7] - first public release

First release of the open-source project.

### Added
- Native desktop application for Windows and Apple Silicon Macs (`sam-desktop`) with Projects, Activities and Gantt, WBS, Resource Assignments, Resources, Tracking, Reports, Trace Logic, network view and usage views.
- Scheduling engine: forward and backward pass, FS, SS, FF and SF relationships with lag, constraints, calendars, resource-dependent activities, Level of Effort, WBS summaries, progress, float and multiple float paths, resource leveling.
- File exchange: XER and XML import and export with the original source retained, MSPDI XML, MPX and XLSX.
- Local SQLite workspaces with backup, restore and checked revisions; optional shared server.
- Command-line tool (`sam-scheduler`) including an MCP tool server for agents.
- Windows installer (`SAM-Scheduler-0.2.7-x64.msi`) and macOS disk image for Apple Silicon (`SAM-Scheduler-0.2.7-macos-arm64.dmg`).

### Known limits
- See [docs/known-differences.md](docs/known-differences.md) for every known difference, with its cause.
