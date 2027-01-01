//! Help menu content and dialogs (INTERFACE-029): Local Help (F1), What's New, Online Help, Hint Help.
//!
//! The text is SAM's own wording and carries no the database manual text. Local Help works with no service.
//! Online Help opens the location an administrator keeps in Admin Preferences > Options; the desktop
//! learns it when those preferences have been read, and says so plainly until then.

use crate::lang::{told, tr, trs};
use eframe::egui;

pub struct Topic {
    pub id: &'static str,
    pub title: &'static str,
    pub keywords: &'static str,
    pub body: &'static str,
}

pub const TOPICS: &[Topic] = &[
    Topic { id: "start", title: "Getting started", keywords: "new open project workspace first",
        body: "Shortcuts: Ctrl+N New, Ctrl+O Open, F9 Schedule, F10 Commit, Ctrl+W Close, Insert Add, Delete Remove, Ctrl+Z Undo, Ctrl+Y Redo.\n\nA workspace is a folder that holds your projects. Use File > New to create a project and File > Open to reopen one. Projects, Activities, WBS and Resources are the four main views; the tabs along the top switch between them. Everything works on this computer." },
    Topic { id: "from-project", title: "Coming from Microsoft Project", keywords: "microsoft project ms msp mpp switch task summary subtask indent outdent predecessor link slack status date entry table row number milestone deadline constraint zoom copy paste new user",
        body: "Open your file with File > Import > Microsoft Project, or drop it on the window. File > Export writes .mpp again, so others can go on in Microsoft Project.\n\n\
            The same things have other names here. A task is an activity. A summary task is a WBS element, and its bar spans what is under it. Slack is float. The status date is the data date. The resource sheet is the Resources view, and what you see after a double-click on a task stands under the table.\n\n\
            Type in the table as you are used to: Enter goes down, Tab goes right, F2 edits, Insert adds and Delete removes. A duration of 0 makes a milestone. Ctrl+D fills down, and rows copied in Excel can be pasted. Tasks copied with Ctrl+C are pasted into the group of the task you select.\n\n\
            Links: type 3FS+2d into the Predecessors column, where the 3 is an Activity ID or a line number, and put a comma between several. In a file from Microsoft Project each task keeps its ID from there as its Activity ID. View > Columns > Customize shows that column, View > Line Numbers the numbers. Ctrl+F2 links the selected tasks one after the other, Ctrl+Shift+F2 takes the links away, and in the chart you draw a link from one bar to another.\n\n\
            Resources: type names into the Resources column, with a comma between several. Crew[50%] works half the time, Concrete[20] is an amount of a material, and a name nobody has yet is a new resource, which SAM shows you before it saves.\n\n\
            Summaries: select the tasks and press Alt+Shift+Right. The task above them becomes their summary, and its links go to the tasks under it. Alt+Shift+Left takes them out again. Alt+Shift+Minus folds a summary, Alt+Shift+Plus opens it.\n\n\
            Deadlines: a deadline is Finish On or Before in the Primary Constraint column, with its date in Primary Constraint Date. Late work then shows a negative float.\n\n\
            Dates: a project from Microsoft Project moves its dates by itself after each change. In a project made in SAM, press F9, or choose Schedule automatically when a change affects dates in Schedule Options. Ctrl+/ shows smaller units on the time scale, Ctrl+* larger ones.\n\n\
            Saving: Ctrl+S or F10 keeps the project in SAM. Your .mpp file stays as it was until you export." },
    Topic { id: "problem", title: "Reporting a problem", keywords: "crash error freeze stall not responding log report email support help bug",
        body: "Help > Report a Problem... writes SAM's log to a file and opens an email to us with it. Write what you were doing, look at the whole file if you like, and send the email; SAM sends nothing by itself.\n\nWhen SAM closes because of an error, a small window offers the same straight away. When SAM did not answer for a while, or did not close normally the last time, a line under the toolbars offers it.\n\nThe log holds the version, your type of computer, the commands you used and the errors. It leaves out your schedule and the names of projects, activities and files." },
    Topic { id: "projects", title: "Projects view", keywords: "projects list eps default",
        body: "The Projects view lists the projects in the workspace. Select a project and open it to work on its activities. Several projects can be open at once; Set Default Project chooses which one new work goes to." },
    Topic { id: "activities", title: "Activities view", keywords: "activities table gantt bars columns add delete drag link relationship handle zoom wheel",
        body: "The Activities view shows the activity table beside the Gantt chart. Press Insert to add an activity and Delete to remove the selected one. The detail panel under the table holds the General, Status, Relationships, Resources and other tabs of the selected activity. Columns and the bar layout come from View and Layout. On the Gantt chart, drag a bar to move it or its right end to change its duration; hover a bar and drag from the small handle at its start or finish onto another bar to link the two (the end of the other bar the pointer is over decides finish to start, start to start, finish to finish or start to finish); double-click a relationship line to edit it; hold Ctrl and turn the mouse wheel to zoom the timescale. Every change waits in Review Changes until you confirm it." },
    Topic { id: "schedule", title: "Scheduling (F9)", keywords: "schedule f9 dates float critical calculate commit f10",
        body: "Schedule (F9) calculates every activity's early and late dates, total float and free float from durations, relationships, calendars and constraints. Shift+F9 opens the Schedule options. Commit (F10) saves your changes. Dates are only as good as the options used, so check them before you rely on a result." },
    Topic { id: "relationships", title: "Relationships and lag", keywords: "predecessor successor lag fs ss ff sf link",
        body: "A relationship links two activities as Finish to Start, Start to Start, Finish to Finish or Start to Finish. Lag delays the successor and may be negative. Use Edit > Assign Predecessors or Assign Successors, or the Relationships tab of the details." },
    Topic { id: "wbs", title: "WBS view", keywords: "wbs work breakdown structure move copy branch",
        body: "The WBS view shows the work breakdown structure as a tree. Move a node up or down among its siblings, or copy a branch with or without its activities. Each activity belongs to exactly one WBS node." },
    Topic { id: "resources", title: "Resources and costs", keywords: "resources assignments units prices cost expenses roles",
        body: "The Resources view holds resources, their prices and calendars. Assign a resource to an activity from the Resources tab of the activity's details; its units and prices drive the cost. Expenses, cost accounts and roles are under Tools and Project." },
    Topic { id: "review", title: "Reviewing a change before it is saved", keywords: "review preview confirm cancel undo",
        body: "Some changes show a Review dialog first, listing what will be different. Confirm applies the change as one step you can undo with Ctrl+Z; Cancel leaves everything as it was." },
    Topic { id: "shortcuts", title: "Keyboard shortcuts", keywords: "keys keyboard shortcut ctrl f1 f5 f7 f9 f10",
        body: "Ctrl+N New, Ctrl+O Open, Ctrl+W Close, Ctrl+Z Undo, Ctrl+Y Redo, Ctrl+F Find, Insert Add, Delete Remove, F1 Help, F5 Refresh, F7 Spell Check, F9 Schedule, Shift+F9 Schedule options, F10 Commit. Menus show their own shortcuts beside each command." },
    Topic { id: "hints", title: "Hint Help", keywords: "hint hover tooltip explain",
        body: "Hint Help explains a control when you rest the pointer on it. Turn it on or off with View > Hint Help or the ? button on the toolbar. It affects every hint in the application at once." },
    Topic { id: "display", title: "Text size and high contrast", keywords: "accessibility zoom text size scale contrast large font display",
        body: "View > Text Size makes the whole interface larger or smaller in steps from 75% to 200%: Increase, Decrease and Standard Size. Ctrl+Plus, Ctrl+Minus and Ctrl+0 do the same from the keyboard. View > High Contrast darkens outlines and text; schedule colours keep their meaning. Both settings are saved with the workspace. This is separate from View > Zoom, which changes the Gantt time scale." },
    Topic { id: "exchange", title: "Importing and exporting", keywords: "import export xer xml source file",
        body: "File > Import brings in an MPP, XER or XML file after showing a summary of what it holds and what SAM cannot carry. Anything SAM does not support is listed, never dropped silently. File > Export writes a file back out." },
    Topic { id: "online", title: "Online Help", keywords: "online help url website f1 administrator",
        body: "Help > Online Help opens SAM's guide on the web. A company can keep help pages of its own: type their address in Admin Preferences, under Options. Online Help then opens those, and F1 does too while that option is on." },
    // The topics a dialog's own Help button shows. Every dialog carries one.
    Topic { id: "dlg-dictionaries", title: "Enterprise lists (EPS, OBS, codes, roles, accounts, curves, shifts)", keywords: "dialog eps obs portfolio codes roles cost accounts curves shifts udf user defined fields dictionary add delete",
        body: "These dialogs keep lists that the projects of the workspace share. Add makes a new entry and Delete removes the selected one; an entry that something still uses is refused with the reason, never removed silently. Edits stay in the dialog as a draft until you review them: the review lists every difference and nothing is written until you confirm it. If someone else saved the same list in the meantime, the save is refused and you review again. Close asks before it discards unreviewed edits." },
    Topic { id: "dlg-calendars", title: "Calendars dialogs", keywords: "dialog calendar calendars workweek work hours nonwork exceptions used by global company personal",
        body: "A calendar is a work week (the hours worked on each weekday) plus dated exceptions that make a day nonwork or change its hours. Global calendars are shared by every project; a project calendar belongs to one project and a personal calendar to one resource. Used by lists the projects and resources that use a calendar, so you know what a change affects. Changes are reviewed before they are saved, and schedules use them the next time you schedule.\n\nWith several calendars in one project, each activity's durations and float use its own calendar, and a relationship's lag uses the calendar chosen in Schedule Options (Calendar for scheduling Relationship Lag: the predecessor's, the successor's, the project default or a 24 hour calendar)." },
    Topic { id: "dlg-admin", title: "Administration dialogs", keywords: "dialog admin preferences categories currencies funding financial periods",
        body: "Administration dialogs keep settings and lists for the whole workspace: preferences, categories, currencies, funding sources and financial period calendars. They are saved in this workspace. Every change is listed in a review before it is saved, and a save made from an older copy is refused so nobody overwrites another change." },
    Topic { id: "dlg-preferences", title: "User Preferences", keywords: "dialog user preferences time units dates currency display mail",
        body: "User Preferences change how SAM shows things to you: time units, date and currency formats, and the start-up window. They change no project data and apply to you only. They are saved in this workspace.\n\nTime Units: the Units Format shows units, the Duration Format shows durations, lags and float, each in its unit with its decimals and label. A unit changes only how values are shown; stored durations and the schedule do not change. Preferences saved before the Duration Format existed keep one format for both until you change the Duration Format.\n\nDates are display settings, not a change to the dates the schedule uses. Currency amounts stay exact; only the display is rounded.\n\nFinancial Periods: leave a date blank for no limit. This only chooses which periods the Finance dialog lists; periods and stored performance outside the range stay in the project.\n\nApplication: the Welcome dialog opens when SAM starts with no project open and offers a new project or an existing project.\n\nAssistance: Use New Activity Wizard makes Edit > Add in the Activities window open the New Activity wizard instead of the single Add Activity dialog. It is on until you turn it off; the wizard's Do not show this wizard again turns it off too.\n\nCalculations: recalculation follows the activity Duration Type and never rounds; a result that is not an exact value is refused in plain words. Dissolving Activities > Retain Lag: Edit > Dissolve reconnects each predecessor to each successor; on, the new link carries the sum of the two lags it replaces, off, its lag is zero.\n\nStartup Filters: Large text data fields." },
    Topic { id: "dlg-layouts", title: "Layouts, bars, timescale and table look", keywords: "dialog layout bars gantt timescale time scale table font row columns filter group sort print page setup collapse",
        body: "A layout is how a window looks: its columns, grouping and sorting, filters, the Gantt chart's bars and timescale, and the table's row height and text size. Preview shows the layout in the window without saving it; Save new and Replace saved keep it, and a saved layout changes no project data. Printing uses the layout you see." },
    Topic { id: "dlg-exchange", title: "Import and export dialogs", keywords: "dialog import export xer xml file wizard send",
        body: "Import reads an MPP, XER or XML file and first shows what it holds and anything SAM cannot carry, which is listed, not dropped. Nothing is saved until you confirm the import. Export writes a new file and never replaces an existing one." },
    Topic { id: "dlg-open", title: "Opening projects", keywords: "dialog open project portfolio multiple",
        body: "Open Project lists the workspace's projects; choose a portfolio to list only its projects. Open Multiple Projects opens several together so their links and resources show at once. On a computer that is connected to Sam&Sain Cloud with the SAM Cloud program, the places are at the left: On This Computer, each of your companies, and Shared with me. A company's list says who changed a project last and who has it open now, and a project you open there saves as you work. Copy to Cloud puts a copy of a project from this computer on your company's server, with its baselines, layouts and dates; Copy to This Computer brings one the other way. The two copies are separate from then on, and neither ever replaces a project. Sign out in the SAM Cloud program, and the cloud places are gone from SAM." },
    Topic { id: "dlg-share", title: "Sharing a project", keywords: "dialog share link people viewer commenter editor access costs shared with me live",
        body: "Share (at the right end of the menu bar, or File > Share Project) chooses who can open the project you have open on your server, and each choice is saved at once. The project belongs to whoever made it; that person and administrators can share it, and editors too when Editors can share this project is on.\n\nA Viewer sees the schedule and everybody's changes as they are made. A Commenter also comments on activities. An Editor also changes the schedule. Restricted means only the people listed, and your team where the whole team opens every project, can open it. With the link open to anyone, whoever has it can look without signing in, and signs in to comment or edit. Closing the link ends it for good; the next one is new.\n\nPeople outside your team see no costs and rates unless you turn that on, and an editor who does not see them cannot change resources, costs or baselines. Remove takes the project away at once, also from somebody who has it open.\n\nCopy Link copies the project's address. Paste it into Open Shared Project, or open it in a browser. What others share with you is under Open Project, Display: Shared with me." },
    Topic { id: "dlg-progress-phone", title: "Progress by phone", keywords: "dialog progress phone link site superintendent foreman started finished left actual start finish remaining mobile",
        body: "File > Progress by Phone asks somebody on the site how the work is going. It needs a project on a SAM server.\n\nChoose New, write who it is for and which activities to ask about, and choose Make Link. The link is copied; paste it into a message. Whoever opens it on a phone needs no app and no account. They see the names and dates of those activities, grouped as in the WBS, and nothing else of the project: no costs, no resources, no other activities. They tap Started or Finished, change the day if it was not today, say how many working days are left, add a note, and send. Without a signal the taps stay on the phone until they can be sent.\n\nAn answer changes nothing by itself. Progress (1) appears at the right end of the menu bar, and Look Over shows each value beside what the project has, as Import Progress Sheet does: what changes, what is unchanged and what needs you. When an actual date is after the data date, SAM offers to move the data date first. While people work in the project together, Apply saves the changes; otherwise it sends them to Review Changes. Notes go into each activity's Notebook.\n\nThe same link can be used again until it ends after 14 days. It no longer asks about what is done. Stop Link ends it at once. Activities whose progress comes from resource assignments or from other activities are not asked about." },
    Topic { id: "dlg-exercises", title: "Exercises for a class", keywords: "dialog exercise class teacher student hand in answer compare results school course",
        body: "On a SAM server where people open only their own projects, an administrator is the teacher and everybody else with an editor place is the class. Exercises are in Open Project, and at the right end of the menu bar beside History.\n\nThe teacher chooses New, gives the exercise a name and picks the project the class starts from. The answer is a project the teacher finished; the class never sees it. Stop Handing In closes an exercise, and Remove takes it off the list. Either way the class keeps its projects.\n\nEach student chooses Start, which makes a copy of their own and opens it, works on it as on any project, and presses Hand In. The version saved at that moment counts. Working on and handing in again is possible while the exercise is open.\n\nResults lists the class: who handed in and when, when their project finishes, and what is different from the answer. An activity is matched by its name, or by its ID when the names differ, so it does not matter in what order somebody typed them. Compared are activities, relationships and lags, durations, constraints, calendars, activity types, resource assignments, progress, WBS places, names, and the project's start, data date and must finish date. Pick a student to see each difference. Open Copy opens their project. Export to Excel writes the class and every difference to a workbook." },
    Topic { id: "class-groups", title: "Groups in a class", keywords: "class groups teacher student together alone mix links who did what school",
        body: "Groups, in the Exercises window, decides how the class works on the exercise you picked. Alone: everybody gets a copy of their own. In groups: each group has one copy, which all of its people open and change at the same time; whoever is in no group works alone. Everybody: the whole class works in one copy. Once somebody has started, this stays, but you can still move people to another group; they leave the old copy at once.\n\nMix makes the groups by chance from everybody who has not started; People says how many are in one. One person hands in for the whole group, and Results shows it for each of them.\n\nCan Send Links says who may share their work with somebody outside the class, by link, by email or by phone. At first nobody may, and it holds for every exercise. Taking it back stops the links that were sent. The box at the bottom lets the students make projects of their own.\n\nWho Did What, in Results, lists each person's changes in a copy, in the order they were saved. What is made in the class says so, with the school and the course, on every print and in every file." },
    Topic { id: "dlg-history", title: "History of a shared project", keywords: "dialog history versions who changed what restore earlier version undo",
        body: "History (beside Share at the right end of the menu bar, or Admin > Project Revision History) shows who changed what in the shared project you have open, newest first. Changes one person makes close together are one line; an AI app is named with the person it works for. Pick a line to see each change with the value before and after; click an activity to go to it. Show limits the list to one person. Open This Version opens an earlier version to look at, print or export: nothing in it can be changed, and Back to the Latest Version returns to the project as it is now. Restore This Version brings an earlier version back: SAM first shows what would change, then saves it as a new version, so nothing is lost and you can go back the same way. The calculated dates come back with the next Schedule. Restoring needs the right to edit every part of the project, and to see its costs and resources. Codes and fields of the project, the WBS and the resources, thresholds and reflections stay as they are today. Somebody who may not see costs or resources sees the changes without them, and somebody who only opened the project's link sees no history." },
    Topic { id: "dlg-schedule", title: "Scheduling and leveling options", keywords: "dialog schedule options leveling data date calculate",
        body: "Schedule calculates dates, float and resource allocations from the Data Date you give; the options decide how relationships, constraints and float are treated. A project made on SAM's earlier rules shows Convert to SAM Scheduling Rules, which lists how its options and dates change under the current rules before anything is saved. Leveling moves activities to keep resources within their limits. Results are shown for review before they replace the saved dates." },
    // notes, so SAM's live in Help, one topic per dialog family).
    Topic { id: "dlg-activity", title: "Adding and editing activities", keywords: "dialog add activity details new activity wizard duration type percent complete type milestone resource dependent calendar time units",
        body: "Durations are typed as a number and a time unit, such as 5d, 40h, 2w or 1.5m (months); a number alone uses the unit chosen in User Preferences > Time Units. A day, week, month and year are the hours set in Admin Preferences > Time Periods, or the activity calendar's own hours when that option is on. A value you leave as shown keeps its exact stored minutes.\n\nActivity Type, Duration Type and % Complete Type list the standard choices. A milestone takes a zero duration; turning it back into a task needs a positive one. A change of activity type or duration type on an existing activity is listed for review before it is saved, and a pair SAM cannot calculate is refused with the reason. Progress (the Status tab) follows SAM's rules for tasks and milestones, constrained activities and dates to the minute; activities with resource assignments follow SAM's assignment progress rules. Resource Dependent activities keep their ID and duration in this version; their name and WBS can be changed in local projects, and a WBS change clears the calculated schedule.\n\nMilestone dates: a start milestone takes a working start and a finish milestone may sit on either shift boundary. Milestones and their dates are written to every exported schedule file.\n\nUser Preferences > Assistance decides whether Add opens the New Activity wizard; the wizard's own check box changes it for that window only.\n\nActivity Details is edited in its tabs: a field takes effect when you press Enter, leave it or pick a value, and goes through the same review as any other change. A value SAM refuses is reported in the status bar and the field shows the saved value again.\n\nActivity Type and Duration Type: only the two types change; durations, planned and remaining units, saved rates and calendar references stay as they are, and calculated results are cleared until the next Schedule. Resource Dependent is calculated with Fixed Units/Time and Task Dependent with Fixed Duration & Units, Fixed Units or Fixed Duration and Units/Time; choosing Resource Dependent therefore also sets Fixed Units/Time, and choosing Task Dependent again keeps a Task Dependent duration type. Changing back needs the same supported state: later relationships or progress can block it, and nothing is discarded to allow it; remove those edits, or use Undo or Admin > Project Revision History.\n\nStatus tab: Started and Finished take the activity's shown start and finish as their dates, which you can then change. Suspend, Resume, Expected Finish and Actual Duration are entered for Task Dependent activities under SAM's rules; Actual Duration for activities without resource or material assignments. Activities with assignments take their actual and remaining units in the Resources tab. Physical % is typed; Duration % and Units % follow the durations and units.\n\nConstraints (Status tab): Tasks and milestones, started or not (a start milestone takes start constraints, a finish milestone finish constraints). Completed activities take none. A newly chosen constraint takes the activity's current start or finish as its date; type another in its Date box. A secondary constraint is an on-or-after or on-or-before bound on the other of start and finish, and only a primary of that kind takes one. Start constraints do not move an activity that has started. Applying None removes the primary constraint. Choosing < None > for the primary clears the secondary too. Unknown constraints are preserved and cannot be edited.\n\nStart On: Early start at/after and late start at/before the Constraint Date; relationships still apply. Finish On: Early finish at/after and late finish at/before the Constraint Date; relationships still apply. Start On or Before: Late start upper bound; a nonworking date is read as the next working start. Early dates stay fixed. Start On or After: Early start lower bound; calendar and relationships may move work later. Finish On or After: Early finish lower bound. A shift-start or nonworking date rounds to one hour into the next shift. Finish On or Before: Late finish upper bound. Early dates stay fixed; missed deadlines give negative float. Mandatory Start: Sets the early and late start under the Mandatory Start rules. Schedule reports supported relationship conflicts in Status. Mandatory Finish: Sets the early and late finish under the Mandatory Finish rules. Schedule reports supported relationship conflicts in Status. As Late As Possible: Moves early dates later only with positive total float, without delaying successors. Adjacent ALAP tasks move successor first; late dates stay fixed. No date required. A constraint date that is not a working start or finish is rounded to the nearest working time the rule needs, and this rounding alone can give negative total float." },
    Topic { id: "dlg-relationship", title: "Relationships and lag", keywords: "dialog relationship predecessor successor lag type assign edit",
        body: "Relationship Type is Finish to Start, Finish to Finish, Start to Start or Start to Finish. Lag is typed like a duration (2d, -4h, or a number in your time unit) and may be negative. It is counted on the relationship lag calendar chosen in Schedule Options. Assign Predecessors and Assign Successors give the same type and lag to every chosen activity and take whole hours. Run Schedule (F9) and Commit (F10) afterwards." },
    Topic { id: "dlg-new-project", title: "Creating a project", keywords: "dialog new project wizard eps project id planned start must finish by responsible manager rate type",
        body: "File > New walks through these steps: the EPS node the project sits under, Project ID and Project Name, Planned Start and Must Finish By, the Responsible Manager and the Assignment Rate Type. The EPS button shows the EPS tree, and an administrator can add an EPS node there, as Enterprise > Enterprise Project Structure does. The project's first Data Date is its Planned Start. Finish lists what will be created for review before anything is saved." },
    Topic { id: "dlg-general", title: "Using a dialog", keywords: "dialog ok cancel close apply review help",
        body: "A dialog works on a draft: nothing changes until you confirm. Changes that affect saved data are listed in a review first, and Cancel or Close leaves everything as it was. Help > Local Help lists every help topic." },
    Topic { id: "dlg-print", title: "Printing", keywords: "dialog print pdf paper layout",
        body: "Print writes the layout you see in the window to a PDF file. Choose what to include and a name for the new file; an existing file is never overwritten. Page Setup sets the paper, margins, headers and footers, and Print Preview shows the pages before you print. Printing changes nothing in the project." },
    Topic { id: "dlg-page-setup", title: "Page Setup", keywords: "dialog page setup paper margins header footer orientation",
        body: "Page Setup decides how a printed page looks: the paper size and orientation and how the chart is fitted to the page (Page), the margins (Margins), the text at the top and bottom of every page (Header and Footer) and what else is printed (Options). OK keeps the settings, Apply uses them without closing, and Default returns to the standard settings." },
    Topic { id: "dlg-print-preview", title: "Print Preview", keywords: "dialog print preview pages zoom",
        body: "Print Preview shows the pages as they will print. Use the arrows to move between pages and Zoom in or Zoom out to read the detail. Page Setup changes the paper and margins, and Print writes the PDF. Closing the preview prints nothing and changes nothing." },
    Topic { id: "dlg-import", title: "Importing a project", keywords: "dialog import file wizard project resource role",
        body: "Choose the kind of file, then what to bring in (projects, resources only or roles only), then the file itself. SAM shows what the file holds before anything is added, and anything it cannot carry is listed rather than dropped. Nothing changes until you confirm the import. Before every import SAM saves a checked copy of the whole workspace in the backups\\automatic folder beside it, named with the time and what it was before, and keeps the newest ten. File > Undo Last Import takes back the most recent import: a project it added is removed and a project it replaced goes back to how it was, as a new revision you can restore later. It asks first, naming the file and the time, and it refuses, saying why, if anyone has changed one of those projects since the import, so no later work is lost. A file in UTF-8 is read as UTF-8 even when Windows-1252 was chosen, and the import notes say so; a line break inside a note is read as part of the note and counted in the notes." },
    Topic { id: "dlg-import-database", title: "Import from a Database", keywords: "dialog import database sql server projects cloud",
        body: "Choose where the database is, then press List Projects. Tick the projects you want: the list shows how many activities each one has, its finish and when it was last changed. Their baselines come along. Send to SAM Cloud puts them on your company's import page, where you choose which ones to import and who may open them, and see each finish beside SAM's. Or save them as files and open those with File > Import. SAM only reads the database, and it does not keep the password." },
    Topic { id: "dlg-export", title: "Exporting a project", keywords: "dialog export file wizard project resource role",
        body: "Choose the kind of file, then what to send out (projects, resources only or roles only), then the name of the new file. Export writes a new file and never replaces an existing one. The project itself is not changed." },
    Topic { id: "dlg-export-source", title: "Exporting the original file", keywords: "dialog export original source file",
        body: "Export Original File writes out, unchanged, the file this project was first read from, so you can keep or share it as it arrived. Choose a new file name; an existing file is never replaced." },
    Topic { id: "dlg-import-part", title: "Importing codes, resources or roles", keywords: "dialog import codes thresholds obs resources roles file",
        body: "This reads one kind of record from a file and adds it to the open project: its codes, thresholds, organization breakdown, resources or roles. SAM lists what is new, what changes and what stays the same, and nothing is changed until you confirm. Choose the file, then press the button at the foot of the window." },
    Topic { id: "dlg-new-workspace", title: "New Workspace", keywords: "dialog new workspace file",
        body: "A workspace is one file that holds your projects. New Workspace creates a new, empty one at the path you choose and switches to it. An existing file is never replaced." },
    Topic { id: "dlg-open-workspace", title: "Open Workspace", keywords: "dialog open workspace file",
        body: "Open Workspace switches to another workspace file. Choose the file, then press Open; the projects it holds are listed under File > Open." },
    Topic { id: "dlg-backup", title: "Backing up the workspace", keywords: "dialog backup workspace copy file",
        body: "Back up saves a complete copy of the workspace file, with all its projects, under a new name. An existing file is never replaced, and the workspace itself is not changed." },
    Topic { id: "dlg-activity-report", title: "Activity Report", keywords: "dialog activity report export csv json file",
        body: "Activity Report writes the activities of the open project, with their dates and progress, to a new file you can open in a spreadsheet. Choose the file name and the format. An existing file is never replaced." },
    Topic { id: "dlg-source-report", title: "Source Report", keywords: "dialog source report import file",
        body: "Source Report lists what was read from the file this project came from, and anything SAM could not carry. It is for reference only and changes nothing." },
    Topic { id: "dlg-mail", title: "E-mail Settings", keywords: "dialog mail e-mail settings",
        body: "E-mail Settings hold the details used to e-mail schedule updates from a shared SAM server. Without a shared server this version sends no e-mail, and the settings stay empty." },
    Topic { id: "dlg-resources", title: "Resources and assignments", keywords: "dialog resource assignment role material capacity usage price curve",
        body: "These windows show or change the resources, roles and materials on the open project: who is assigned to which activity, their units and prices, and how much of each is used over time. Changes are listed for you to confirm before they are applied, and Cancel leaves everything as it was." },
    Topic { id: "dlg-costs", title: "Costs and earned value", keywords: "dialog cost expense earned value performance planned value summarize tracking",
        body: "These windows show or change what the open project costs: expenses, planned and earned value, performance and the summarized figures for each level. Changes are listed for you to confirm before they are applied, and Cancel leaves everything as it was." },
    Topic { id: "dlg-wbs", title: "Work breakdown structure", keywords: "dialog wbs work breakdown node move copy merge paste category",
        body: "These windows work on the project's work breakdown structure: moving, copying, merging or deleting nodes, and choosing which node an activity belongs to. Changes are listed for you to confirm, and Cancel leaves everything as it was." },
    Topic { id: "dlg-checks", title: "Checking the schedule", keywords: "dialog check schedule project checker duplicate ids spelling",
        body: "These windows look for problems in the open project, such as open ends, duplicate activity IDs or misspelled names, and list what they find. Nothing is changed until you choose to fix an item." },
    Topic { id: "dlg-reports", title: "Reports", keywords: "dialog report wizard batch",
        body: "The report windows build a report from the open project: choose what it holds, how it looks and where it is saved. Nothing in the project changes." },
    Topic { id: "dlg-baselines", title: "Baselines", keywords: "dialog baseline assign maintain compare",
        body: "A baseline is a saved copy of the schedule to compare against later. Maintain Baselines adds, renames or removes baselines, Assign Baselines chooses which one the project is measured against, and the comparison shows where the schedule has moved." },
    Topic { id: "dlg-progress", title: "Updating progress", keywords: "dialog progress actuals update percent complete data date",
        body: "These windows record how much work has been done up to a date: actual start and finish dates, percent complete and remaining durations. Choose the date first; the changes are listed for you to confirm before they are applied." },
    Topic { id: "dlg-global-change", title: "Global Change", keywords: "dialog global change rules",
        body: "Global Change applies a rule to many activities at once, such as setting a value on every activity that matches a condition. Each change is listed for you to confirm before it is applied, and Cancel leaves everything as it was." },
    Topic { id: "dlg-columns", title: "Columns", keywords: "dialog columns activity table choose order width",
        body: "Columns chooses which columns the table shows and in what order. Pick a column and use Add or Remove, move it Up or Down, and set its width and alignment. OK applies the choice to the window; Cancel leaves the columns as they were." },
    Topic { id: "dlg-timescale", title: "Time Scale", keywords: "dialog time scale timescale dates units format",
        body: "Time Scale sets the dates along the top of the Gantt chart: the units shown (years down to hours), how the date labels read, and where the scale starts and finishes. OK applies the settings to the chart; Cancel leaves it as it was." },
    Topic { id: "dlg-filters", title: "Filters", keywords: "dialog filters filter activities select show",
        body: "A filter shows only the activities that match its tests. Choose the filters to apply and whether an activity must match all of them or any; New, Modify and Delete work on the saved filters. Filtering only hides rows, it never changes the project." },
    Topic { id: "dlg-collapse", title: "Collapse To", keywords: "dialog collapse to grouping level bands",
        body: "Collapse To closes the grouping bands of the table down to the level you choose, so only the bands up to that level show. It changes only what is on the screen." },
    Topic { id: "dlg-bars", title: "Bars", keywords: "dialog bars gantt chart bar color pattern",
        body: "Bars sets the bars the Gantt chart draws: which activities each bar stands for, its colour and pattern, and the order the bars are laid out. OK applies the settings to the chart; Cancel leaves it as it was." },
    Topic { id: "dlg-table-font", title: "Table, Font and Row", keywords: "dialog table font row height text size",
        body: "This sets the text size and font of the table and the height of its rows. OK applies the settings to the window; Cancel leaves it as it was." },
    Topic { id: "dlg-details-layout", title: "Bottom Layout Options", keywords: "dialog bottom layout details tabs",
        body: "Choose which tabs the details pane under the table shows. Tick a tab to show it and clear it to hide it. The choice lasts until the window is closed." },
    Topic { id: "dlg-eps", title: "Enterprise Project Structure", keywords: "dialog eps enterprise project structure node responsible manager",
        body: "The Enterprise Project Structure is the tree that groups your projects. Add makes a new node under the selected one, Delete removes the selected node when nothing sits under it, and Cut, Copy and Paste move nodes around. Changes are listed for you to confirm before they are saved." },
    Topic { id: "dlg-obs", title: "Organizational Breakdown Structure", keywords: "dialog obs organization breakdown responsible managers",
        body: "The Organizational Breakdown Structure is the tree of the people and groups who are responsible for projects and work. Add makes a new entry under the selected one and Delete removes one that nothing uses. Changes are listed for you to confirm before they are saved." },
    Topic { id: "dlg-roles", title: "Roles", keywords: "dialog roles skills limits prices",
        body: "Roles are the skills a project needs, such as Electrician or Planner, which resources can fill. Add makes a role, Delete removes one that nothing uses, and each role can have its own prices and limits. Changes are listed for you to confirm before they are saved." },
    Topic { id: "dlg-codes", title: "Codes", keywords: "dialog codes activity codes project codes resource codes role codes values",
        body: "Codes are labels you can attach to activities, projects, resources or roles so they can be grouped and filtered. A code has a name and a list of values; each item holds at most one value for a code. Changes are listed for you to confirm before they are saved." },
    Topic { id: "dlg-fields", title: "User Defined Fields", keywords: "dialog user defined fields udf custom field",
        body: "A user defined field is a column of your own: a name, a type such as text, number or date, and the kind of item it belongs to. Once added it can be shown in the table and filled in on each item." },
    Topic { id: "dlg-portfolios", title: "Project Portfolios", keywords: "dialog portfolio portfolios projects group",
        body: "A portfolio is a named group of projects chosen from the whole workspace, so File > Open can list only those. Add makes a portfolio and you tick the projects it holds; Delete removes the group but not its projects." },
    Topic { id: "dlg-curves", title: "Resource Curves", keywords: "dialog resource curve curves distribution",
        body: "A resource curve says how an assignment's work is spread across the activity's duration, for example evenly or weighted to the middle. Choose a curve on an assignment to use it." },
    Topic { id: "dlg-shifts", title: "Resource Shifts", keywords: "dialog resource shifts hours",
        body: "A shift is a named pattern of working hours, such as Day or Night, that resources can follow. Add makes a shift and Delete removes one that nothing uses." },
    Topic { id: "dlg-expense-categories", title: "Expense Categories", keywords: "dialog expense categories",
        body: "Expense categories group the costs entered on activities, such as Travel or Permits. Add makes a category and Delete removes one that nothing uses." },
    Topic { id: "dlg-cost-accounts", title: "Cost Accounts", keywords: "dialog cost accounts chart of accounts",
        body: "Cost accounts form the tree that costs are charged to. Add makes an account under the selected one and Delete removes one that nothing uses. Changes are listed for you to confirm before they are saved." },
    Topic { id: "dlg-funding", title: "Funding Sources", keywords: "dialog funding sources",
        body: "A funding source records where money for a project comes from, with its share. Add makes a source and Delete removes one that nothing uses." },
    Topic { id: "dlg-finance", title: "Financial Periods", keywords: "dialog finance financial period calendar",
        body: "Financial periods divide the year into the periods you report cost in. Add makes a period and Delete removes one that nothing uses. Periods are kept for the workspace or, with a shared server, on the server." },
    Topic { id: "dlg-currencies", title: "Currencies", keywords: "dialog currencies exchange rate",
        body: "Currencies lists the currencies costs can be entered in and their exchange rates against the base currency. Add makes a currency and Delete removes one that nothing uses." },
    Topic { id: "dlg-admin-categories", title: "Administration Categories", keywords: "dialog admin categories",
        body: "Administration categories are the lists that name things across the workspace, such as expense categories, units of measure and work types. Choose a list, then Add, Rename or Delete its entries." },
    Topic { id: "dlg-accounts", title: "SAM Accounts", keywords: "dialog accounts users sign in",
        body: "Accounts are the people who can sign in to a shared SAM server. Add makes an account, and each account's access is set under Users and Global Profiles." },
    Topic { id: "dlg-admin-prefs", title: "Administration Preferences", keywords: "dialog admin preferences settings",
        body: "Administration Preferences are settings for the whole workspace or shared server, such as the length of a day, week, month and year, the default currency and the password rules. With a shared project open they are kept on the server; otherwise in this workspace." },
    Topic { id: "dlg-workspace-admin", title: "Workspace Status, Upgrade and Restore", keywords: "dialog workspace status upgrade restore",
        body: "Workspace Status shows what this workspace file holds and whether it needs upgrading. Upgrade brings an older workspace up to date, and Restore returns it to an earlier saved copy. Make a backup first." },
    Topic { id: "dlg-jobs", title: "Job Services", keywords: "dialog jobs services scheduled background",
        body: "Job Services lists the background jobs the shared server runs for you, such as scheduling, and shows whether each has finished or failed." },
    Topic { id: "dlg-timesheets", title: "Timesheets", keywords: "dialog timesheets resources hours",
        body: "Timesheets collects the hours resources report against their assignments. Choose the period, check the hours entered and approve or return them." },
    Topic { id: "dlg-users", title: "Users and Global Profiles", keywords: "dialog users global profiles security access",
        body: "Users and Global Profiles decide who may do what on a shared SAM server. A profile is a set of permissions; give each user the profile that fits their job." },
    Topic { id: "dlg-project-access", title: "Project Access", keywords: "dialog project access users",
        body: "Project Access lists who may open and change a project. Add a user and choose their level of access, or remove them." },
    Topic { id: "dlg-connections", title: "Connections", keywords: "dialog database connections server",
        body: "Connections are the servers and databases SAM can reach. Enter the address and sign-in details, then test the connection before you rely on it." },
    Topic { id: "dlg-copy-delete", title: "Copy and Delete Projects", keywords: "dialog copy delete projects",
        body: "Copy makes a new project from one you choose, with a new ID, and Delete removes a project. Deleting cannot be undone, so SAM asks you to confirm." },
    Topic { id: "dlg-offline", title: "Work Offline", keywords: "dialog work offline shared server",
        body: "Work Offline takes a copy of a shared project so you can keep working without a connection, and sends your changes back when you reconnect." },
    Topic { id: "dlg-merge", title: "Merging Records", keywords: "dialog merge records duplicates",
        body: "Merge combines two records that mean the same thing, such as two roles or two codes, into one. Everything that used either one then uses the merged record." },
    Topic { id: "dlg-status-updates", title: "Status Updates", keywords: "dialog status updates",
        body: "Status Updates lists progress sent in by the people doing the work. Choose which to accept; accepted updates are applied to the project's activities." },
    Topic { id: "dlg-circular", title: "Circular Relationships", keywords: "dialog circular relationships loop cycle schedule stopped fix link logic",
        body: "A project can't be scheduled while its relationships go round in a loop: each activity waits for the next, so none can start. Circular Relationships lists every loop, shortest first, with its activities in order. For each loop it suggests one relationship to delete, the one the last dates don't fit, and says why. Click another relationship to choose that one instead. Go To shows its activity in the Activities window. Delete Relationship removes it as any edit does, so Undo brings it back. When no loop is left, schedule the project." },
    Topic { id: "dlg-driving-path", title: "Trace Driving Path", keywords: "dialog trace driving path critical longest what drives relative float near critical predecessor successor",
        body: "Trace Driving Path answers two questions about any unfinished activity: what drives it, and what it drives. Choose the activity and Trace. Each activity is listed under the one it ties to, with the relationship, its finish and its relative float: the working time it can slip before it moves the other. Zero is driving. Tick near-driving work to also see what is within a few working days of driving. The trace back stops at work under way, because what came before no longer drives it. It reads the last Schedule, so schedule first. Show the path on the Gantt selects the driving activities when you close the window, and Export writes a PDF, HTML or Excel file." },
    Topic { id: "dlg-schedule-comparison", title: "Schedule Comparison", keywords: "dialog schedule comparison compare projects",
        body: "Schedule Comparison lines up two versions of a schedule and lists the activities whose dates, durations or relationships differ.\n\nChoose the two schedules on the Project tab, then Save & Draw. The Results tab opens: how many days the project finish moved, the two schedules drawn on one dated chart, the milestones that moved and every change. The same results are written to the file on the General tab. Open Report opens an HTML report in your browser, where you can print it." },
    Topic { id: "dlg-window-analysis", title: "Window Analysis", keywords: "dialog window analysis windows half-step time slice delay updates forecast finish",
        body: "Window Analysis compares a project's schedule updates one period at a time. Each window runs from one update to the next. For every window SAM shows how far the forecast finish moved, which activity on the driving path moved it, and, with the half-step split on, how much came from progress and how much from changes to the schedule: the half-step schedule keeps the earlier update's logic and durations and takes the later update's progress, so the two parts add up to the movement exactly. SAM recalculates every update at its own data date with its own schedule options and lists any difference from the file's own dates. Add Submissions adds the open project's recorded Submission Packs, each as the schedule it submitted. The updates themselves are never changed. The cause code and note of a window are the analyst's own; SAM suggests neither." },
    Topic { id: "dlg-schedule-health", title: "Schedule Health", keywords: "dialog schedule health check quality fourteen 14 checks critical path test length index baseline execution deliberate submission review",
        body: "Schedule Health runs the 14 standard schedule checks on the open project as it is now and writes nothing. Each row shows what was counted, the result, the target and Pass or Fail; a check that needs something the project lacks, such as a baseline, is not counted and says why. The targets are the published 14-point standard's, unless you changed them in Check Schedule Parameters. The critical path test adds 600 working days to the first unfinished activity on the longest path in a copy of the project and checks the finish moves by all of it; when it does not, it names the activity where the path breaks and why. The critical path length index is the path's length plus its float to the finish target, divided by its length. Fix first lists the failing checks by what each failure does to the dates. Review items are not counted, but a reviewer will ask about them. Mark Deliberate records why an item that fails is right on purpose, such as a contract date; it is still counted, and every report shows your reason. Export saves the result as HTML, Excel, PDF or JSON." },
    Topic { id: "dlg-schedule-reports", title: "Schedule Reports", keywords: "dialog schedule reports look-ahead lookahead progress period critical milestones baseline variance open ends constraints print pdf excel",
        body: "Schedule Reports prints the reports a planner uses for the update and the submission: the look-ahead of the next weeks' work, progress this period, critical activities, milestones, baseline variance, and open ends and constraints. Each reads the project as it is now and changes nothing. Choose the period, what to show, the output (Print Preview, PDF, HTML or Excel) and the paper, then Run. Add to Submission Pack keeps the chosen report for the project's next pack." },
    Topic { id: "dlg-submission-pack", title: "Submission Pack", keywords: "dialog submission pack monthly update package xer health changes since last submission narrative zip owner",
        body: "Submission Pack builds the whole package for a submission from the open project in one step: the schedule file, the Schedule Health report, the changes since the last submission, layouts printed to PDF, reports, a narrative draft with the facts filled in, and a Window Analysis when one is saved. Every file's size and SHA-256 go into a contents list, and the pack can be zipped ready to send. A failing health check warns and never blocks. The pack is recorded as a submission, so the next one compares against it and Window Analysis can use it as an update." },
    Topic { id: "dlg-time-impact", title: "Time Impact Analysis", keywords: "dialog time impact analysis tia delay event fragment extension of time prospective",
        body: "Time Impact Analysis measures what an event does to the finish. Describe the event, add the fragment: the new activities it brings and how they tie into the schedule, and choose the last update before the event. SAM inserts the fragment into a copy of that update, never the update itself, calculates the copy with and without it, and shows the finish without and with the event, the delay, the float the fragment used, the milestones that moved and the driving path through the event. Save Analysis keeps it with the update's fingerprint and your notes; Export gives HTML, Excel, PDF or JSON." },
    Topic { id: "dlg-progress-sheet", title: "Progress Sheet", keywords: "dialog progress sheet excel workbook field foreman actual start finish remaining notes import export update",
        body: "Export Progress Sheet writes the project's unfinished work for the next weeks to an Excel workbook, one sheet per WBS if you like, with the cells to fill shaded: actual start, actual finish, remaining duration and notes. The workbook carries the project's fingerprint and data date. Import Progress Sheet reads a filled workbook back: it checks the workbook belongs to this project, lists every value that changes and every value that needs you (an activity not in the project, a date that cannot be read, work out of sequence), and Apply sends the changes to Review Changes. Nothing changes until you confirm there; then schedule the project (F9)." },
    Topic { id: "dlg-paste-rows", title: "Paste Rows", keywords: "dialog paste rows excel spreadsheet table copy columns duration predecessors new activities start project",
        body: "Copy rows in Excel, or in any other table, and press Ctrl+V in the Activities window. SAM works out what each column holds: activity names, durations, what comes before what. Click a column's name to change it. A plain number in Predecessors is a row number, as the sheet shows it; an Activity ID works too, and so do 3SS, 4FF-1d and 2FS+3d. Durations may be written as 5, 5 days, 2 weeks or 40h. Dates are used where there are no durations or predecessors. Red cells could not be read: point at a row to see why. Add puts the activities under the WBS element you had chosen, and one Undo takes them all back. Copying activities in SAM puts them on the clipboard as a table, for Excel." },
    Topic { id: "dlg-ai-agent", title: "Connect an AI Agent", keywords: "dialog ai agent mcp model context protocol assistant command line server entry automation",
        body: "On a shared server, copy the MCP address into your AI app and sign in. Check the app and account before allowing access. Read only allows previews and blocks saves. For an app that takes a header, make a personal token, copy it once and keep it private. Revoke a token or app in this window. For a local workspace, choose your AI app and copy the command-line entry. Copy creates the import and export folders. Review each save in your AI app. Admin Preferences > Options > Agents lists the projects where an agent can save without asking. See the project documentation." },
];

/// The notes that left SAM's windows for Help, listed under their topic
/// after its body. Kept beside the code that owns each rule, so a rule and its note change together.
pub(crate) fn extra_lines(id: &str) -> Vec<String> {
    let text = |s: &str| s.to_owned();
    match id {
        "start" => vec![
            text("SAM Scheduler calculates schedules with its own rules."),
        ],
        "dlg-exchange" => crate::exchange_formats_ui::help_lines(),
        "dlg-preferences" => vec![
            text("Time Units: assignment units (Budgeted, Actual and Remaining Units) are shown and typed in the Units Format, durations and lags in the Duration Format, units per time in the Units/Time Format. A typed value with no unit is in that format's unit; SAM keeps every value exact and only the display rounds. Sub-unit writes whole units and then the rest in the next smaller unit (3d6h); it is off while the label is hidden."),
            text("Application Startup Window: SAM shows that window when the first project of a session opens (it also shows with the projects SAM reopens). Labels on grouping bands apply to lists you cannot group yourself, such as Open Project's EPS bands. Codes: Description shows a code value's description in Activity Details > Codes. Columns: the financial periods offered as columns and listed in the Finance dialog."),
            text("Resource Analysis: the role limit is the custom limit of each role or the calculated limit of its primary resources; Exclude inactive resources counts only active ones. SAM's resource spreadsheets and profiles read the open projects with remaining early dates; the other All Projects, Time-Distributed Data and interval choices are kept for compatibility and do not change SAM's spreadsheets yet."),
        ],
        "dlg-schedule" => vec![
            format!("Use Expected Finish Dates: {}", crate::schedule_options_ui::EXPECTED_FINISH_WORDS),
            text(crate::schedule_options_ui::EXPECTED_FINISH_SAM_WORDS),
            text("Level resources during scheduling: Schedule also levels the project with its saved Level settings and keeps the result as its leveling scenario; the Schedule dates stay as calculated."),
            format!("Update Progress: {}", sam_commands::update_progress::SCOPE),
        ],
        "dlg-layouts" => vec![
            text("Layouts: columns, grouping and a literal ID or name filter. Preview does not change the project."),
            text("Saving, replacing, selecting and deleting a layout are undoable; Commit keeps them on reopen. Layout names are case-sensitive."),
        ],
        "dlg-dictionaries" => vec![
            text("Changes to these dictionaries go through Review Changes, project Undo/Redo and Commit; They can make performance figures stale and clear an accepted leveling."),
            text("Project, resource and role codes are kept in the project and in SAM's enterprise dictionary for this workspace; each project, resource or role holds at most one value per code type. Project changes stage in the project (Commit saves, Undo/Redo restores); the enterprise dictionary saves when you choose Save dictionary."),
            text("Expense categories here are the current project's; global categories and the other admin categories are in Admin > Admin Categories."),
            format!("User Defined Fields: {} {}", crate::activity_udf_ui::SCOPE, crate::activity_udf_ui::SAVE),
            format!("Resource curves: {}", crate::curve_dictionary::SCOPE),
            text("A curve's preview on an assignment spreads Planned and Remaining units over the activity's working hours and sums them into calendar buckets; nothing is saved."),
        ],
        "activities" | "dlg-activity" => vec![
            format!("Resources tab: {}", crate::assignments::SCOPE),
            text("Steps tab: a local checklist; completing a step does not change the activity's progress or schedule, and local steps are not exchanged in MPP, XER or XML files."),
            format!("Feedback tab: {}", crate::feedback_tab::FEEDBACK_NOTE),
            text("Expenses tab: manual inputs, and a blank amount is unknown. Add and Replace make the edit; Undo, Redo and Commit are on the project toolbar."),
            text("Codes tab: codes and their values are added in Enterprise > Activity Codes; Assign greys when no code has a value left to assign, and an activity with no codes shows an empty table."),
            text("Steps tab: weighted steps and step templates sit under the checklist; the weighted percentage, like the checklist, does not change the activity's schedule progress."),
            format!("Summary tab: {} A cost SAM cannot price leaves its cells empty. Remaining, Calculated and Current dates of an unstarted activity need a current schedule (run Schedule); Original dates need a project baseline that holds a calculation.", sam_commands::activity_summary::SCOPE),
            text("User Defined Fields tab: the Activity fields are added in Enterprise > User Defined Fields; with none, the tab shows only its Manage button."),
        ],
        "dlg-calendars" => vec![
            text("Global calendars serve activities and resources and can be a base; Project calendars serve activities only; Resource calendars serve resources only. Unclassified calendars keep their earlier use. Assign a Resource calendar in Resources > Details; Used By... shows the resource that holds a personal calendar."),
            text("A Project or Resource calendar may inherit holidays and exceptions from a Global calendar: weekdays not set here, and the base's dated overrides on dates not overridden here, follow the base; hours per time period stay the calendar's own."),
            text("Dated overrides: Work, Nonwork and Standard act on the selected dates (Ctrl or Shift selects several). Empty hours close a date; Standard removes the override and the date follows the workweek again. Hours are whole hours and a day keeps its start time; in Detailed work hours/day, shifts are HH:MM, in order, without overlap and not overnight."),
            text("Calendar Weekly Hours takes whole hours from 0 to 24 for each day; a day set to 0 is nonworking. Hours per Time Period are conversions only: changing them does not rescale activity hours."),
            text("OK clears calculated dates when a calendar input changes; F9 recalculates and F10 commits. A calendar of an imported source project keeps the source schedule unchanged; source name or Activity ID exports cannot carry calendar edits, so save a SAM project to keep them. Unrecognized exception records are kept unchanged and block scheduling."),
        ],
        "dlg-admin" => vec![
            text("Admin Categories and Currencies start from the standard lists until a change is reviewed and confirmed; until then cost entries are not checked against the currency list. The Expense Categories here are the workspace-wide names; a project's own expense categories, with their IDs, are kept in the project."),
            text("Units of Measure: listing unit names is optional; once the list has rows, a material's base unit and units must be on it."),
            text("Options, SAM's own settings: Projects agents may save without approval lists the projects an agent connected through sam-scheduler mcp may commit without asking a person; agents always preview first, and an empty list means a person approves every agent commit."),
        ],
        _ => Vec::new(),
    }
}

pub const WHATS_NEW: &[(&str, &str)] = &[
    // 0.4: a scheduler's four jobs.
    ("Schedule Health", "Tools > Schedule Health... runs the 14 standard schedule checks, with the critical path test, what to fix first, review items and the items you mark deliberate with your reason."),
    ("Schedule Reports", "Tools > Schedule Reports... prints the look-ahead, progress this period, critical activities, milestones, baseline variance, and open ends and constraints."),
    ("Submission Pack", "Tools > Submission Pack... builds the month's package in one step and records it, so the next pack shows the changes since this one."),
    ("Progress sheet", "File > Export Progress Sheet... gives the field an Excel workbook to fill in; File > Import Progress Sheet... brings it back through Review Changes."),
    ("Time Impact Analysis", "Tools > Time Impact Analysis... inserts an event's new activities into a copy of an update and shows the delay, the float used and the milestones that move."),
    ("Reporting a problem", "Help > Report a Problem... puts SAM's log in a file for you to email to us. After a crash or a stall SAM offers it by itself."),
    ("Help and display", "Help > Local Help (F1) with search, What's New, Online Help, and View > Text Size and High Contrast."),
    ("Spelling", "Edit > Spell Check (F7) checks activity names; changes go through the Global Change preview."),
    ("Printing", "The Visualizer prints to PDF from templates kept in their own files."),
    ("Reviewing changes", "Changes that affect calculated dates show a Review dialog before they are saved."),
    ("Frame", "Tab groups, tiling and a Status Bar that remembers whether you hid it."),
];

/// What the browser's Getting started says: the company's server, not a folder on a computer.
const START_BROWSER: &str = "Shortcuts: Ctrl+O Open Project, Ctrl+S Save Changes, F9 Schedule, F10 Save Changes, Insert Add, Delete Remove, F5 Refresh.\n\nYour projects are kept on your company's SAM server, so you can open them from any computer. Use File > Open Project to open one and File > New to create one. Projects, Activities, WBS and Resources are the four main views; the tabs along the top switch between them. Every saved change is kept on the server, with its history. File > Sign Out ends your session.";

/// The try-out's Getting started: no server and no folder, only this browser.
const START_TRYOUT: &str = "Your work is kept in this browser, on this computer, and is there when you come back. It goes when the browser's data is cleared, so export what you want to keep.\n\nChange a duration or a relationship, then press F9 to schedule. File > Samples opens the example projects, File > Import brings in a file of your own, and File > New starts a project. Projects, Activities, WBS and Resources are the four main views; the tabs along the top switch between them.\n\nShortcuts: F9 Schedule, Insert Add, Delete Remove, Ctrl+F Find.";

/// The browser's keyboard topic: the keys the browser keeps for itself (new window, close tab, zoom) are left out.
const SHORTCUTS_BROWSER: &str = "Ctrl+O Open Project, Ctrl+S Save Changes, Ctrl+P Print, Ctrl+F Find, Insert Add, Delete Remove, F1 Help, F5 Refresh, F9 Schedule, Shift+F9 Schedule options, F10 Save Changes. Menus show their own shortcuts beside each command.";

/// A topic's words as this build shows them: the browser's company-server wording where the desktop's talks about a folder.
pub fn body_of(topic: &Topic) -> &'static str {
    if crate::menus::browser() {
        match topic.id {
            "start" => return if crate::app::in_tryout() { START_TRYOUT } else { START_BROWSER },
            "shortcuts" => return SHORTCUTS_BROWSER,
            "projects" => return "The Projects view shows the project that is open. Open another from File > Open Project, which lists your company's projects. Several projects can be open at once.",
            "display" => return "View > Text Size makes the whole interface larger or smaller in steps from 75% to 200%: Increase, Decrease and Standard Size. View > High Contrast darkens outlines and text; schedule colours keep their meaning. This is separate from View > Zoom, which changes the Gantt time scale.",
            _ => {}
        }
    }
    topic.body
}

/// The topics matching every word of `query` in the title, keywords or body; all topics for an empty query.
pub fn search(query: &str) -> Vec<&'static Topic> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    TOPICS.iter().filter(|t| {
        let text = format!("{} {} {}", t.title, t.keywords, body_of(t)).to_lowercase();
        words.iter().all(|w| text.contains(w))
    }).collect()
}

/// The topic F1 opens for the view the planner is in.
pub fn context_topic(view: &str) -> &'static str {
    match view {
        "Projects" => "projects",
        "Activities" => "activities",
        "Wbs" => "wbs",
        "Resources" => "resources",
        _ => "start",
    }
}

pub fn index_of(id: &str) -> usize {
    TOPICS.iter().position(|t| t.id == id).unwrap_or(0)
}

/// Online Help target: the URL only when it is an http(s) address.
pub fn online_target(url: &str) -> Option<&str> {
    let url = url.trim();
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

#[derive(Clone, Debug, Default)]
pub struct HelpState {
    pub query: String,
    /// Index into TOPICS of the topic shown.
    pub topic: usize,
}

impl HelpState {
    pub fn for_view(view: &str) -> Self {
        Self { query: String::new(), topic: index_of(context_topic(view)) }
    }
}

/// SAM's guide for people, on the web: what Online Help opens until a company enters the address of its own help pages.
pub const GUIDE: &str = "https://github.com/SamandSain/sam-scheduler/blob/main/docs/getting-started.md";
/// What Admin Preferences held before a company typed anything, up to 0.5.3: SAM's page, which is no help. Saved preferences still have it.
const FIRST_DEFAULT: &str = "https://samandsain.com/sam-schedule";

thread_local! {
    static ONLINE: std::cell::RefCell<Option<(String, bool)>> = const { std::cell::RefCell::new(None) };
}

/// Takes the address from the saved Admin Preferences: when a workspace opens (rate_display::refresh_from) and when they are read or
/// saved in their window.
pub fn remember_online_help(url: &str, always: bool) {
    let own = online_target(url).filter(|url| ![FIRST_DEFAULT, GUIDE].contains(url)).map(|url| (url.to_string(), always));
    ONLINE.with(|online| *online.borrow_mut() = own);
}

/// What Online Help opens, and whether F1 opens it too: only a company's own pages. The option is on in every new workspace, and F1 stays
/// SAM's own help, which needs no internet, where nobody typed an address.
pub fn online_help() -> (String, bool) {
    ONLINE.with(|online| online.borrow().clone()).unwrap_or_else(|| (GUIDE.to_string(), false))
}

pub fn show(ui: &mut egui::Ui, state: &mut HelpState, close: &mut bool) {
    crate::theme::heading(ui, "SAM Scheduler Help");
    crate::kit::row(ui, |ui| {
        ui.add(egui::Label::new(tr("Search")).selectable(false));
        let first = ui.add(egui::TextEdit::singleline(&mut state.query).desired_width(crate::kit::within(ui, crate::layout::W_LONG)).hint_text(tr("a word or two"))).accessible_name(tr("Search"));
        crate::kit::first_field(ui, &first);
    });
    crate::kit::rule(ui);
    let found = search(&state.query);
    if !found.iter().any(|t| TOPICS[state.topic].id == t.id) {
        if let Some(first) = found.first() { state.topic = index_of(first.id); }
    }
    // Both panes take the room the window leaves, and their scroll bars stay drawn, so no topic is cut off unseen. The window itself
    // never scrolls: in a small browser window Close was below its edge.
    let above = ui.cursor().top() - ui.min_rect().top();
    let pane_height = (crate::dialogs::dialog_room(ui).y - above - 2. * crate::layout::SP_SM).clamp(120., 520.);
    crate::dialog_help::solid_bars(ui);
    crate::kit::beside(ui, |ui| {
        ui.vertical(|ui| {
            crate::kit::set_width(ui, 190.);
            egui::ScrollArea::vertical().id_salt("help-topics").max_height(pane_height).show(ui, |ui| {
                if found.is_empty() { ui.label(tr("No topic matches.")); }
                for t in &found {
                    let i = index_of(t.id);
                    if crate::file_grid::row_wrapped(ui, state.topic == i, t.title).clicked() { state.topic = i; }
                }
            });
        });
        crate::kit::rule(ui);
        ui.vertical(|ui| {
            ui.set_width(ui.available_width().max(220.));
            egui::ScrollArea::vertical().id_salt("help-body").max_height(pane_height).show(ui, |ui| {
                if !found.is_empty() {
                    let t = &TOPICS[state.topic];
                    ui.label(egui::RichText::new(told(t.title)).font(crate::theme::semibold(crate::theme::HEADING)));
                    ui.add_space(crate::layout::SP_XS);
                    ui.label(crate::theme::paragraph(crate::menus::key_label(body_of(t))));
                    for line in extra_lines(t.id) {
                        ui.label(crate::theme::paragraph(told(line)));
                    }
                }
            });
        });
    });
    *close |= crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
}

pub fn show_whats_new(ui: &mut egui::Ui, close: &mut bool) {
    crate::kit::set_width(ui, 460.);
    crate::theme::heading(ui, "What's New");
    ui.label(egui::RichText::new(trs(format!("SAM Scheduler {}", env!("CARGO_PKG_VERSION")))).color(crate::theme::SECONDARY));
    crate::kit::rule(ui);
    for (title, text) in WHATS_NEW {
        ui.label(egui::RichText::new(told(*title)).family(crate::theme::semibold_family()).color(crate::theme::INK));
        ui.add(egui::Label::new(crate::theme::paragraph(told(*text))).wrap());
        ui.add_space(crate::layout::SP_SM);
    }
    *close |= crate::dialogs::column_button(ui, crate::kit::cmd("Close")).clicked();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_ids_are_unique_and_have_text() {
        for (i, t) in TOPICS.iter().enumerate() {
            assert!(!t.title.is_empty() && !t.body.is_empty());
            assert_eq!(index_of(t.id), i, "duplicate id {}", t.id);
        }
    }

    #[test]
    fn search_needs_every_word_and_ignores_case() {
        assert_eq!(search("").len(), TOPICS.len());
        assert!(search("CONTRAST text").iter().any(|t| t.id == "display"));
        assert!(search("contrast zzzzqq").is_empty());
    }

    #[test]
    fn each_view_has_its_own_topic() {
        for view in ["Projects", "Activities", "Wbs", "Resources"] {
            assert_ne!(context_topic(view), "start");
            assert!(TOPICS.iter().any(|t| t.id == context_topic(view)));
        }
        assert_eq!(context_topic("Other"), "start");
    }

    #[test]
    fn online_help_needs_a_web_address() {
        assert_eq!(online_target(" https://help.example/x "), Some("https://help.example/x"));
        assert_eq!(online_target("ftp://x"), None);
        assert_eq!(online_target(""), None);
    }
}
