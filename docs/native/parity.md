# The window against the page

Every screen and dialog of the page (`src/command`), and what the window draws for it (`native/app/src`, paths below from there). Read side by side, both on the same server; "same" means the same words, actions and messages to the server. The page stays for phones and plain browsers.

## Everywhere

| Difference | Reason |
| --- | --- |
| No `ErrorBoundary` screen | that is React's screen for a component that threw |
| Notifications of the system come from the app, not from a browser subscription | the page keeps its own for phones |
| Zoom, menus and the title bar are the system's | a native window, not a web page |

## Every day

| Screen or dialog | Page | Window | Same, or the difference and its reason |
| --- | --- | --- | --- |
| Rail: recap, rooms, counts, connection dot | src/command/Header.tsx | screens/rail/pages.rs | same: a button of the rooms, a pinned mod or a shortcut leaves the settings; the recap mark opens beneath them, on both |
| Header tools: search, usage, accounts, phone alert, mods, settings | src/command/Header.tsx | screens/window/root/tools.rs | same (in the rail, without the "Search everywhere" label) |
| Rail mods | src/command/RailMods.tsx | screens/rail/mods.rs | same |
| Rail shortcuts, rail menu, shortcut picker | src/command/RailShortcuts.tsx | screens/rail/shortcuts.rs, pick.rs, order.rs | same |
| Session list, sections, sort/options menu, resting, below pill, quick answers, sub-agents | src/command/SessionList.tsx | screens/sessions/ | same |
| Session menu, rest and switch off | src/command/SessionMenu.tsx | screens/menus/session.rs, sessions/leaving.rs, window/session/leave.rs | same |
| Switch off a session with its own branch | src/command/SwitchOffDialog.tsx | screens/notices/mod.rs | same |
| Name, face, state badge | src/command/SessionTitle.tsx, SessionFace.tsx, StateBadge.tsx | screens/shared/marks | same |
| Tags, tag editor, suggested tag | src/command/TagChips.tsx, TagEditor.tsx | screens/rail/tags.rs, shared/marks | same |
| Provider, agent, machine, cache, pull request, branch marks | src/command/ProviderChip.tsx, AgentBadge.tsx, AgentMark.tsx, MachineBadge.tsx, CacheDot.tsx, PullRequestBadge.tsx, BranchCard.tsx | screens/shared/marks, icons/marks.rs | same |
| Session pane: head, chips, views, split, zoom | src/command/Detail.tsx, SessionTabs.tsx | screens/window/session/ | same (the back button is the phone page's only) |
| Sessions side by side, handles | src/command/Stack.tsx, GridHandles.tsx, FreeHandles.tsx, ResizeHandle.tsx | screens/window/stack/ | same |
| Sessions as tabs: the bar, its menus, the closed tabs | src/command/OpenTabs.tsx | screens/window/tabs/ | same |
| Pipeline bar of an agent's session | src/command/TeamBar.tsx | screens/pipelines/room | same |
| Conversation | src/command/Feed.tsx | screens/conversation/thread/ | same |
| Search in a conversation | src/command/FeedSearch.tsx | screens/conversation/thread/find.rs | same |
| Tool actions, diffs | src/command/ActionBlock.tsx, DiffBlock.tsx | screens/conversation/blocks/action.rs, thread/ | same |
| Background tasks | src/command/BackgroundTasks.tsx | screens/conversation/blocks/tasks.rs | same |
| Aside (/btw) | src/command/AsidePanel.tsx | screens/conversation/blocks/aside.rs | same |
| Pending strip | src/command/PendingStrip.tsx | screens/conversation/blocks/pending.rs | same |
| Copy on select | src/command/CopyOnSelect.tsx | screens/conversation/thread/list.rs | same |
| Search snippets, copy buttons | src/command/Snippet.tsx, Copyable.tsx | kit, screens/shared | same |
| Message box, queue, banners, stop/send | src/command/Composer.tsx | screens/composer/box/ | same |
| Suggestions "/", "@", paths, prompt suggestion | src/command/CommandField.tsx | screens/composer/box/offers.rs | same |
| Attachments | src/command/Attachments.tsx | screens/composer/box/files.rs | same |
| Cache band | src/command/CacheBand.tsx | screens/shared/marks | same |
| Dictation | src/command/Dictation.tsx | screens/composer/dictation/ | same |
| Questions, permissions, keys asked, usage limit | src/command/QuestionPrompt.tsx, PermissionPrompt.tsx, SecretPrompt.tsx, LimitQuestion.tsx | screens/questions/ | same |
| Trust of a folder | src/command/TrustDialog.tsx | screens/notices/mod.rs | same |
| New session | src/command/Launcher.tsx | screens/new_session/ | same, except that starting a pipeline from it keeps the files already added, where the page drops them |
| Folder, person, model menus and the folder field | src/command/FolderMenu.tsx, FolderPicker.tsx, PersonPicker.tsx, TuneMenu.tsx | screens/menus/pickers.rs, tune.rs | same |
| Context menus | src/command/ContextMenu.tsx, MenuItems.tsx, Submenu.tsx | screens/menus/items.rs | same |
| Project menu | src/command/ProjectMenu.tsx | screens/menus/project.rs | not in the window: the page renders it nowhere |
| Windows taken out | src/command/OutApp.tsx, OutControls.tsx | screens/window/out/ | same |
| Shared controls and parts, drawn inside the screens above | Modal.tsx, Switch.tsx, Segmented.tsx, PageHead.tsx, PanelFrame.tsx, QrCode.tsx, SaveNote.tsx, Skeleton.tsx, ScrollingName.tsx, Marquee.tsx, QuotaMeter.tsx, Icons.tsx | kit/, icons/, screens/shared/ | same |

## Settings, automations, mods and the rest

| Screen or dialog | Page | Window | Same, or the difference and its reason |
| --- | --- | --- | --- |
| Settings and its search | SettingsDialog.tsx | screens/settings/main/{frame,rows,mod,draft}.rs | same |
| Settings rows | PrefsRow.tsx | screens/settings/main/rows.rs | same |
| Sessions alive at once | LiveSessions.tsx | screens/settings/main/rows.rs | same |
| What becomes of the sessions started | SpawnedRow.tsx | screens/automations/editor/view.rs, screens/pipelines/page/detail.rs | same |
| Folders, language, habits fields | PreferenceFields.tsx | screens/settings/main/folders.rs, rows.rs, screens/onboarding/setup.rs | same (HabitsFields is used by nothing in the page) |
| Window styles | StylePicker.tsx | screens/settings/main/style.rs | same |
| Devices, phones and computers | DevicesPanel.tsx, DeviceTiles.tsx, AccessStatus.tsx | screens/settings/links/{devices,tiles}.rs | same |
| Link a phone or a computer | LinkDialog.tsx | screens/settings/links/link.rs | same; a code whose server went is said to be over |
| A phone's own notifications | PushPhoneRow.tsx | none | page only: shown on a linked phone |
| Saved keys | KeysPanel.tsx | screens/settings/links/keys.rs, entries.rs | same |
| Logs | LogsPanel.tsx | screens/settings/main/logs.rs | same |
| Connections, chat bots, forges | ConnectionsPage.tsx | screens/settings/links/bots.rs | same |
| Shortcuts | Shortcuts.tsx | screens/palette/keys.rs | same |
| Tags | SavedTags.tsx | screens/settings/tags/{saved,editor}.rs | same |
| Tag rules | TagRules.tsx | screens/settings/tags/{rules,sentence}.rs | same |
| Claude accounts | Accounts.tsx, AccountAction.tsx, AccountMeter.tsx | screens/accounts/claude/{panel,menu,usage,read}.rs | same |
| Add an account or agent | AccountDialog.tsx | screens/accounts/claude/{dialog,api}.rs | same |
| Agent accounts | AgentAccounts.tsx, AgentFields.tsx | screens/accounts/agents/{accounts,library}.rs | same |
| Agent catalogue | AgentCatalog.tsx | screens/accounts/agents/catalog.rs | same |
| Agents view | AgentsView.tsx | screens/accounts/agents/mod.rs | same |
| Fallback order | RelayOrder.tsx | screens/accounts/claude/relay.rs | same |
| Automations board | AutomataBoard.tsx | screens/automations/board/ | same |
| Automation editor | AutomataDialog.tsx, ScheduleField.tsx, ScriptFields.tsx | screens/automations/editor/ | same: neither shows the "launch choices" switch (the page puts it in a block that naming a pipeline hides, though the switch needs one) |
| Mods in their windows | ModWindows.tsx, useModPage.tsx | screens/mods/windows/ | same |
| A mod's service: the dialog, the choice in its window, the account in its head | ModConnect.tsx | screens/mods/connect/ | same, but a call the server was cut from is refused, where the page's waits for ever; the page of a mod being made, only looked at, opens neither the dialog nor a session |
| A mod's settings | ModSettings.tsx | screens/mods/windows/settings.rs | same |
| Mods page | ModsTab.tsx, MakingMod.tsx, DescribeField.tsx, ModIconPicker.tsx | screens/mods/page/ | same, but an install the server was cut from can be asked again |
| Rail mods | RailMods.tsx | screens/rail/mods.rs | same |
| Rail shortcuts | RailShortcuts.tsx | screens/rail/shortcuts.rs | same |
| Dashboards | Dashboards.tsx | screens/mods/dashboards/ | same ("Put here" is never shown by the page) |
| Usage | UsagePanel.tsx, BarChart.tsx | screens/usage/ | same |
| Notes board | BoardDialog.tsx | screens/board/{sheet,notes}.rs | same |
| Recap | RecapPage.tsx | screens/board/recap.rs | same |
| Saved pages | PagesView.tsx | screens/pages/ | same |
| First start | Onboarding.tsx, Intro.tsx | screens/onboarding/{setup,steps,opening}.rs | same |
| What is new | WhatsNewDialog.tsx | screens/onboarding/news.rs | same |
| GitHub star card | StarPrompt.tsx | screens/notices/mod.rs | same |
| Aquarium | Aquarium.tsx | screens/decoration/aquarium/ | same |
| Background dots, daylight, fibre | Fibre.tsx, design/ | screens/decoration/ground/, icons/fibre.rs | same |
| Toasts | Notices.tsx | screens/notices/mod.rs | same |
| Sounds (a session waits, an error, the sample) | lib/chime.ts (state/sessions.ts) | sound.rs | same |
| Update card, phone card | NoticeCards.tsx, NoticeCard.tsx | screens/notices/mod.rs | same |
| Usage limit question | LimitQuestion.tsx | screens/questions/limit.rs | same |
| Trust a folder | TrustDialog.tsx | screens/notices/mod.rs | same |
| Update rows and restart | AppUpdateAction.tsx | screens/notices/mod.rs, desktop/update.rs | same |
| Switch off a session with a branch | SwitchOffDialog.tsx | screens/notices/mod.rs | same |
| Crash screen | ErrorBoundary.tsx | none | page only: React's screen for a component that threw |

## Pipelines and tools

| Screen or dialog | Page | Window | Same, or the difference and its reason |
| --- | --- | --- | --- |
| Pipelines page: list, new, menu, launch, runs, settings, describe | TeamsDialog.tsx | screens/pipelines/page/ | same |
| Agents of the library and their page | AgentsView.tsx, AgentFields.tsx | pipelines/page/list.rs, accounts/agents/library.rs | same |
| Pipeline editor (graph, cards, panel, add menu) | TeamFlow.tsx, ScriptFields.tsx | screens/pipelines/graph/ | same (read by words and messages, not gesture by gesture) |
| Room of a run: head, crew, menu, thread, search, requests, keys, side tabs | TeamSalon.tsx | screens/pipelines/room/ | same |
| Room of a run: message box | TeamSalon.tsx (GroupComposer) | pipelines/room/mod.rs composer() | same |
| Back bar over an agent's session, stop button | TeamBar.tsx | pipelines/room/head.rs bar() | same |
| Terminal panel | TerminalPanel.tsx | screens/terminal/ | same |
| Browser view | BrowserView.tsx | screens/browser/ | same |
| Browser picture in picture | BrowserPip.tsx | screens/browser/pip.rs | same |
| Mac apps: bar, card, guide, view | ComputerBar.tsx, ComputerCard.tsx, ComputerGuide.tsx, ComputerView.tsx | screens/computer/ | same |
| Changes and line comments | Changes.tsx, DiffBlock.tsx | screens/changes/ | same; a blank line of a diff is named for a screen reader by what a press on it does |
| Branches and what to clean | BranchesDialog.tsx, BranchCard.tsx | screens/branches/ | same |
| Files and code editor | FilesView.tsx, CodeEditor.tsx | screens/files/ | same |
| File viewer, markdown, pictures, audio | Viewer.tsx, Prose.tsx, Pictures.tsx, AudioPlayer.tsx | screens/shared/media/ | same |
| A picture being drawn | PictureField.tsx | screens/decoration/ground/mod.rs | same |
| Attachments of a new session | Launcher.tsx, Attachments.tsx | screens/new_session/view.rs add_menu | same |
| Claude's tools, context, usage | ClaudeViews.tsx | screens/claude_views/ | same |
| Published pages | PagesView.tsx | screens/pages/ | same |
| Search palette | SearchPalette.tsx | screens/palette/ | same |
| Shortcuts help and global keys | Shortcuts.tsx, App.tsx | screens/palette/keys.rs, keys.rs | same |
| Find in a conversation | FeedSearch.tsx | screens/conversation/thread/find.rs, pipelines/room/thread.rs | same |

## Tests only the page has

`node native/tools/tests-carried.ts` over `src/state`, `src/lib` and `src/command` finds every case in a Rust test but these, which are the page's alone:

| Case | Why the window has none |
| --- | --- |
| wraps the tokens of a known language in the editor classes | the window colours code with its toolkit's highlighter, no HTML |
| escapes the code, inside and outside the tokens | no HTML is written |
| keeps the line breaks of the block | the window colours code with its toolkit's highlighter |
| colours the lines of a file by its name, one HTML line per line | the window colours code with its toolkit's highlighter |
| leaves a block in a language it does not know as it is | the window colours code with its toolkit's highlighter |
| a diagram: nothing for a wrong one, colors left to the page for a right one | the window's toolkit draws diagrams, no SVG is made here |
| a diagram: a node its text paints light keeps a dark label in every theme | the window's toolkit draws diagrams, no SVG is made here |
| a diagram: a table keeps light text on its own card, a timeline has round cards | the window's toolkit draws diagrams, no SVG is made here |
| a diagram cannot loosen its settings, link, load or run anything | the window's toolkit draws diagrams without a browser: there is nothing to link, load or run |
| subscribes again for the computer’s key when the one the browser holds is for keys made before | a browser’s push subscription, only the page takes one |
| hands the server the subscription it holds for the computer’s key as it is | a browser’s push subscription, only the page takes one |
| follows the visual viewport, so the page grows back when the keyboard closes | a phone browser’s viewport, only the page runs there |
| does not shrink the page when the user pinch-zooms | a phone browser’s viewport, only the page runs there |
| falls back on the window when the browser has no visual viewport | a phone browser’s viewport, only the page runs there |
| moves the page to the view the browser panned and scrolled down to, both at once | a phone browser’s viewport, only the page runs there |
| leaves a page that scrolls on its own, or a pinch-zoomed view, where they are | a phone browser’s viewport, only the page runs there |
| sees the keyboard when the visual viewport is much shorter than the window | a phone browser’s viewport, only the page runs there |
| a batch inside a batch tells only at the end of the outer one | there are no nested batches: the window hears what waits in one loop, then applies it once |
| a subscriber gone during the batch is not told | nothing subscribes: the places are fixed when the program is built |
| a batch that throws still tells the changes made before | hearing a message cannot fail; one that does not parse never reaches the state |
