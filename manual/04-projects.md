# 4. Projects

A project is what the bots and teams work on: a folder on disk that holds its description, the notes every agent reads, the standards and plugins it uses, the files you send and everything the agents produce. From 0.3.0 a project has its own mode in the window, **Project mode**, where one of your bots manages the project and hands the work to the teams and bots you link to it. This chapter explains how to set a project up in Project mode, how the project manager works, how to make, open, save and delete projects, the **Files** tab and its viewer, the **Design office** where you talk to a whole team, and templates that save a set-up for later projects.

![Project mode on the Diagram tab: the projects and the manager on the left, the manager Krit linked to two bots and a team by their assignments, and Krit's chat on the right](images/project-diagram.webp)

## Project mode

Click **Project mode** in the top bar to open the open project in Project mode, and **Bot mode** to go back to your bots and teams. The tabs **Diagram**, **Files**, **Details**, **Standards** and **Plugins** sit at the top of the left panel. The **Diagram** tab is where a project is set up and run, **Files** shows everything in the project folder, **Details** holds the name, notes and templates, and **Standards** and **Plugins** choose what the project's agents may cite and drive. The **Project mode** button shows a small mark while the open project has no manager yet.

## Choose the project manager

A project starts with its manager. When a project has none, the middle of the window asks **Who manages this project?** and shows your bots as cards, each with its picture, tagline and the model it runs on. Click a bot to make it the manager. The manager plans the work, hands each part to a member of the project and reports to you, so choose a bot whose character and model suit the job, such as a senior engineer who cites the standard for a design, or a fast model for a quick check. If you have no bots yet, the page offers **Make a project manager for me**, which makes a bot called Project manager on the default model and sets it as the manager in one click, or **Go to Bot mode** to make your own first ([chapter 2](02-bots.md)). Change the manager later with **Change…** under **Project manager** in the left panel.

![Who manages this project? Your bots as cards, ready to be chosen as the project manager](images/project-manager.webp)

## The project diagram

The **Diagram** tab draws the project's organisation. The manager sits on the left, marked **Project manager**, and a line runs from it to each member of the project, which is a team or a bot. The toolbar at the top of the canvas adds members: **+ Team** lists your saved teams and **+ Bot** lists your other bots, and a member already in the project is greyed out. Drag a box to move it, drag the empty canvas to pan, and hover over a member and click its **×** to take it off the project.

Each line carries the member's **assignment**, its job description in the project, such as "Pile capacity and settlement to EC7 from the borehole logs" for a geotechnical bot, or "Pile cap design, drawings and the calculation report" for the design office team. Click a member or its assignment label to edit it: the left panel shows **Assignment (job description)** for that member, with **Open the bot** or **Open the team** to change the member itself, and **Remove from project**. A line without an assignment shows **+ assignment**. Write each assignment as you would brief a colleague, with the scope, the standard and the deliverable, because it is what the manager uses to decide who does what.

## Talk to the project manager

Click **Talk to the manager** in the toolbar, **Project manager** at the top right of the window, or double-click the manager's box to open the manager's chat on the right. The chat works like a bot's chat ([chapter 2](02-bots.md)): Enter sends, Shift+Enter adds a line, the plus button attaches files, and **New conversation** starts over while the old conversation's files stay in the project's `sessions/` folder. **Hide** closes the panel, and the chat stays open beside the **Files**, **Details**, **Standards** and **Plugins** tabs, so you can watch the files arrive while the manager works.

In Project mode the diagram is the whole organisation of the project. The manager hands work only to the members on the diagram, even if the same bot calls everyone in Bot mode, and every task it sends carries that member's assignment. A team on the diagram joins through its lead, who passes the work to the team's own agents along the team's links ([chapter 3](03-teams-and-agents.md)), whereas the bots and teams a member calls elsewhere are not brought in, so draw every member the project needs. A project with no members is worked by the manager alone, who tells you which members the project needs. The manager's conversation is kept in the project folder as `chat-project-manager.json`, apart from the bots' own conversations.

## Make, open, save and delete projects

The **Projects** panel at the top of the **Diagram** tab lists every project in your projects folder, newest change first, with the open project highlighted. Type a name in **new project name** and click **New** to make a project folder there, which then asks for its manager. Click a project in the list to open it, or right-click it for **Show in Finder** (**Show in Explorer** on Windows) and **Delete project…**. **Save** writes the project, its diagram and its conversations to the folder at once, although TellusHive also saves every change by itself. **Open folder…** opens any folder as a project, or makes it one.

**Delete…** removes the open project after you confirm with **Delete project**. The folder and all its files go to the Trash on macOS or the Recycle Bin on Windows, so a project deleted by mistake can be restored from there, and TellusHive opens the next project in the list. The first time you delete a project on macOS, the system asks whether TellusHive may control the Finder, which lets the Finder's **Put Back** restore the folder later; if you do not answer within 20 seconds, TellusHive moves the folder into the Trash itself. The plugins a project's agents used run in the project folder, and Windows cannot move a folder a program is working in, so TellusHive ends the project's plugins when you delete the project or switch to another one; the next task starts them again in the project it is for. A project cannot be switched or deleted while its manager or the design office is working, so stop the task first.

New projects go into your projects folder, `~/Documents/TellusHive` unless you change it under **Settings › General**. The **Home** page also makes projects from the examples, your templates or a brief, which then names the project and becomes its description, and the project menu at the top left of the window has **Create** and **Open project folder…**. A bot can also work in its own folder, or be pointed at any project in its **Setup** ([chapter 2](02-bots.md)).

## Files and the viewer

The **Files** tab shows the project folder as a tree, with folders first and the size of each file. The deliverable folders `calcs/`, `drawings/` and `reports/` start open, and the tree refreshes every few seconds, so a file the agents write appears without a click. Click a file to show it in the viewer, double-click it to open it in its own program, and right-click it for **Open with the default program**, **Show in Finder** (**Show in Explorer** on Windows) and **Copy path**. **Refresh** reads the folder again, **Show in Finder** (**Open folder** on Windows) opens it, and **System files** also lists the engine's own files: `sessions/`, the conversations and `project.json`.

![Project › Files: the folder tree on the left and a borehole log shown as a table](images/project-files.webp)

The viewer shows most of what a design produces. A PDF report is drawn page by page in the window, with zoom and **Open PDF** for your PDF reader, and a report that has its Markdown source beside it offers **Markdown** to read that instead. A calculation sheet shows every step with its clause and a PASS or FAIL, a drawing shows with **Open in CADCraft** and **DXF**, a CSV or TSV file shows as a table, a picture shows with zoom, an Aedifex model shows in 3D, and Markdown and text files show as text. A file the viewer cannot show offers **Open**, which hands it to its own program.

## Details, standards and plugins

**Details.** **Project folder** shows the folder on disk that is this project, with **Choose folder…** to work in another folder and **Show in Finder** (**Show in Explorer** on Windows). **Project** holds the **Name** and the **Description**, a short statement of the job such as "Single-storey steel warehouse, 60 x 40 m, on soft Bangkok clay"; a project started from a brief on Home has that brief here. **Notes every agent reads** is the place for facts that apply to every task: the client, the site, load assumptions, units, the groundwater level and office rules. Every agent reads these notes, so keep them short and factual. **Save as template** saves the whole set-up, described at the end of this chapter, and the canvas shows a summary card for each part of the project.

![The Details tab, with the project folder, name, description, notes and a summary of the project](images/project-details.webp)

**Standards.** This tab switches on the standards from the library that this project follows. The agents search only the standards switched on here and cite their clauses, and with none switched on they search the whole library. The search box on the canvas lets you try a search the way the agents do. Standards are imported once, for every project, under **Settings › Standards library** ([chapter 5](05-standards-library.md)), and **Import or manage standards in Settings** takes you there.

![Project › Standards: the switches that choose the standards this project follows](images/project-standards.webp)

**Plugins.** This tab chooses which plugins this project's agents may use. With **Use every plugin switched on in Settings** on, the project uses all of them, and that is the default. Switch it off to choose plugins one by one for this project. A plugin switched off in Settings shows "off in Settings" and cannot be used by any project. The canvas shows the selected plugin with its description, program and arguments, and **Connect and list tools** to test it. Plugins themselves are added and edited under **Settings › Plugins & MCP** ([chapter 6](06-plugins-and-mcp.md)), and **Add or manage plugins in Settings** goes there.

![Project › Plugins: the plugins this project's agents may use](images/project-plugins.webp)

## The Design office

The **Design office** is where you talk to a whole team about the open project, rather than to a bot or a project manager. It appears in Bot mode in the **Bots** rail as the team's round badge, and the chat shows the team's agents on the left, the conversation in the middle and the files on the right. The empty chat offers the three example requests, and the box at the bottom works like a bot's: Enter sends, Shift+Enter adds a line, and the paper clip attaches files. **Technical details** shows the tool calls, reasoning and token counts. On the **Teams** page, **Assistant** at the top right opens the same chat in a panel beside the page, so you can ask the team something while you edit its set-up.

![The Design office, with the team on the left and the example requests](images/design-office.webp)

When the agents work in an analysis program, TellusHive can open the program's window so you see the model, which you can switch off under **Settings › General**. When they build a BIM model in Aedifex, a 3D view of the model appears beside the chat and refreshes as the model changes. Drag to rotate, right-drag or Shift-drag to pan, scroll to zoom and double-click to fit.

## Files in a project folder

The project folder is an ordinary folder you can open in Finder or Explorer. It holds `project.json` (the name, description, notes, standards, plugins, team, manager and diagram), `attachments/` for the files you send, `calcs/` for calculation sheets, `drawings/` for SVG, DXF and JSON drawings, `reports/` for the reports, `images/` for pictures, `models/` for the analysis models, `work/` for scripts and working files, and `sessions/` with the full log of every agent's work. Each bot, each team and the project manager keep their own conversation in the project, so several of them can work in one project without mixing their chats.

## Templates

A template saves the whole set-up so a new project can start from it: the team with each agent's role, instructions, model, tools, skills, plugins and delegation links, the chosen standards, the description and notes, the default and vision models, the plugins the team uses and the skill folders. API keys are never saved, and plugin environment values and HTTP headers are blanked, while the chat and the outputs stay with their project. A template does not carry the project manager or the diagram, so choose them in the new project.

Save a template with **Save as template** on the **Details** tab or **Save as template…** in the project menu. On the **Home** page, **Your templates** lists them with **New project**, **Export…** and **Delete**, and **Import template…** reads a template file from another computer. When a template names plugins this computer does not have, they are added but switched off until their program is found, and standards missing from the library are listed so you can import them.
