# A native screen for Atrium in GPUI: go or no-go

**No-go.** Do not start a rewrite of the screen. With 8 sessions writing, the native window shows a typed key in 18.1 ms at the 95th percentile and the React screen in 22.2 ms. That is 18 % lower, where the rule asked for at least a third. A person would not feel 4 ms: one frame at 60 Hz is 17 ms.

The native window is clearly better on other things: the longest pause (14 ms against 73 ms), processor, memory, start time and size. None of these was a complaint that justifies writing the screen twice, and twice it would be, because phones keep the React page.

## 1. The rule

Fixed before the measures: go only if, with 8 sessions writing and on the median of the 3 runs, typing p95 is at least a third lower than React's, the longest pause is at most half of React's, and mods, selection with copy, and accents work.

| Condition | Result | Met |
| --- | --- | --- |
| Typing p95 at least a third lower | 18.1 ms against 22.2 ms: 18 % lower (the limit was 14.8 ms). The three runs: 18.1, 19.5 and 17.4 against 22.2, 21.4 and 22.2 | **no** |
| Longest pause at most half | 14.3 ms against 72.9 ms: a fifth. In the run with rendered frames (section 2) it is 39.2 ms, just over half | yes |
| Mods | Shown, themed, fed with the sessions, a click and a key made by script work. Menus and dialogs are drawn under them. Not tried with a real mouse and keyboard | with limits |
| Selection with copy | Works in a message, in a code block and across messages that are on screen. It is lost when one end scrolls out of view | with limits |
| Accents | é typed, a dead key and longer compositions work through the system's input calls, in tests. Not tried on a real keyboard | in tests only |

**Would a person feel it?** In typing, no: both screens answer within about one frame. In pauses, perhaps: 73 ms is four frames, a small catch the eye can see while text is moving, and it happened often (24 pauses over 50 ms in a minute of writing, none in the native window).

**The typing target could hardly be met.** As measured here, a key waits for the next tick of a 60 Hz screen: up to 16.7 ms, 15.8 ms at the 95th percentile, whatever draws it. The limit of 14.8 ms is under that. In other words, the improved React screen is already close to what a 60 Hz screen allows.

## 2. The figures

One Apple M4 Pro, macOS 27, Chrome 159. Both screens ran the same scenario on a throwaway Atrium with 2,300 made up sessions and one conversation open: 100 keys with nothing going on, then 150 keys while 8 sessions write. Times are the median of 3 runs of one minute. The React screen is a headless Chrome on the built page. The native window is a hidden window drawn 60 times a second. Both clocks stop when the main thread has drawn the frame, before the graphics card.

"GPUI, rendered" is one run where each frame is also rendered and read back to the computer: an upper bound for the work the hidden window leaves out. The last column is the React screen with **three** conversations open, as published with pull request 136, not taken again.

| Figure | React | GPUI | GPUI, rendered | React, 3 conversations | How it was taken |
| --- | --- | --- | --- | --- | --- |
| Typing p50, idle (ms) | 16.2 | 10.8 | 25.1 | 18 | measured: key received to frame drawn |
| Typing p95, idle (ms) | 21.4 | 19 | 37 | 22 | measured, as above |
| Typing p50, 8 writing (ms) | 15.1 | 10.7 | 18.7 | 20 | measured, as above |
| Typing p95, 8 writing (ms) | 22.2 | 18.1 | 25.7 | 33 | measured, as above |
| Longest pause, 8 writing (ms) | 72.9 | 14.3 | 39.2 | 83 | measured: longest gap of a 5 ms timer on the main thread (last column: Chrome's longest task) |
| Processor, nothing going on (% of a core) | 8 | 2.2 | 3 | not measured | measured: processor time of the screen's processes |
| Processor, typing idle (%) | 29.8 | 6 | 18.6 | not measured | measured, as above |
| Processor, 8 writing (%) | 39.1 | 4.8 | 11.2 | 36 (main thread only) | measured, as above |
| Memory at start (MB) | 773 | 166 | 180 | 295 (page process only) | measured: MEM of `top`, all the screen's processes |
| Memory after 10 minutes (MB) | 822 | 144 | 213 | 476 (page process only) | measured: one run of 10 minutes, as above |
| Start (ms) | 700 | 325 | not measured | not measured | measured: launch to conversation drawn, server already up, median of 5 |
| Size installed (MB) | 314.3 | 24.6 | not measured | not measured | measured: the Mac app for Apple chips, server included; the stripped prototype alone. 1 MB = 1,000,000 bytes |
| Size with what must ship (MB) | 314.3 | 149.3 without the page, 157.7 with it | not measured | not measured | added up, no such package was built: prototype, Node, server, terminal library, and the page for phones |

The 10 minute run says the same: typing p95 with 8 writing 17.5 ms against 21.0 ms (17 % lower), longest pause 87 ms against 197 ms, 1 pause over 50 ms against 138.

The server is not counted on either side. The page process of React alone, after a cleanup of its memory, held 306 MB at the end of the one minute runs and 300 MB at the end of the 10 minute one.

**What tilts these figures.** The hidden window does no work on the graphics card, which favours GPUI. Its text column was 1128 px wide against 646 px in the page, which favours React. Chrome is counted with all its processes, and it is not the Electron app. The timer costs Chrome about 3 points of processor. The machine was shared: its load was 3.8 to 8.6 at the start of each run, except 21 before the first React run, whose figures agree with the other two. The native window's memory at start moves a lot from one session to the next (a later full run read higher), its memory at the end much less.

**Not measured:** the two screens on a lit screen (`compare.ts --display` puts only the native window on screen, React stays a headless Chrome at 60 Hz, so it does not compare them), a 120 Hz screen, the Electron app itself, scrolling, battery, other Macs, Windows, Linux.

## 3. What was hard or missing in GPUI

- **Markdown.** The library's view silently dropped raw HTML, so `Vec<String>` in prose lost `<String>`. Deeply nested text crashed the window (stack overflow), again at each opening of the conversation. Both are worked around: HTML is shown as text and very deep blocks as written.
- **Selection across messages.** It lasts only while both ends are drawn. Selecting further than the screen needs a selection of our own, or every row drawn.
- **Search.** The browser gives the page highlights for its search in a conversation. The Markdown view of GPUI Kit 1.1.0 has no search and no way to highlight a range: to be built.
- **Menus over a mod.** A mod is a system web view laid over the window: menus, dialogs and tooltips go under it, and it is not clipped when scrolled. The fork `gpui-fast` fixes this on macOS and Linux, not on Windows, at the price of depending on a second engine.
- **Mods.** Their kit talks to the page around them. A small script stands in for it, and only the theme, the sessions and the size were written. Data, settings, refresh, actions, several mods and video embeds remain. Tab does not move between the window and a mod.
- **Terminal and flow graph.** GPUI Kit has neither (section 7).
- **Releases.** GPUI is before 1.0 and GPUI Kit had 9 releases from 26 October to 21 December, about one a week, 1.0.0 among them. Versions are pinned. Someone has to follow them, and each step can break code.
- **Good surprises.** No Xcode needed. Markdown, coloured code, a list that follows its end, text boxes with input methods and a diff view are all there.

## 4. VoiceOver

GPUI describes the window to macOS through AccessKit. The tree the window builds, read in a test (not through VoiceOver), holds:

- the session list as a list, one item a session, named by its title, name and state ("Fix the parser, Ada, Ready"), with a click action;
- the "Hide mod" button;
- the conversation as a log of articles: "You: ...", one line per run of actions ("Read parser.ts"), "Answer" with the words of the reply under it, "Error: ...";
- links of a reply as links, with click and focus;
- the message box as a multiline text input named "Message", whose value can be set.

What it lacks: inside a reply, headings, lists, tables and code blocks are flat runs of text, so VoiceOver cannot jump between headings or read a table by cells, as it can in the page. The "No mod" line has a role but no name, so it may be silent. The content of a mod is a web view with a tree of its own, not looked at.

VoiceOver itself was **not run**. Check by hand, 5 minutes, with the window started as the README says:

1. Cmd+F5 to start VoiceOver, click the window.
2. VO+arrows through the session list: each row should say its title, name and state. Press Enter on another one.
3. Move into the conversation: each message should be announced as an article and its words read, the code block too.
4. Go to the message box: it should be named, and typed text read back, accents included.
5. Press "Hide mod", then "Show mod", and try to reach the mod's content.
6. Stop the server: the warning line should be announced.

## 5. Phones

**React stays.** In a browser, GPUI draws the whole window in one canvas, with a hidden input field for the keyboard. GPUI Kit's documentation labels its web build "Showcase only" and says it has not validated it as a way to ship a full application. GPUI's own README calls iOS support experimental. Nothing says a screen reader would get from the canvas what it gets from a page. So the React page is kept and improved in any case, and a native window would be a second screen for as long as phones exist.

## 6. Windows and Linux

From the documentation and the code only. Nothing was built or run.

- **Windows.** GPUI draws with Direct3D 11 and DirectWrite, and describes windows to screen readers through UI Automation. Mods would run in WebView2, above menus and dialogs, which the web view library says is not solved yet. The stand-in script of the mods would also reach their frames there and needs a guard. Input methods are not covered by the pages read.
- **Linux.** Wayland and X11, screen readers through AT-SPI. The web view of mods works on X11 only (XWayland in a Wayland session), so a window with mods cannot be a Wayland window. Dictation has no system engine.

## 7. A rewrite, screen by screen

S: built from components that exist. M: components exist, real work or unknowns. L: a large piece to write or to prove. No number of days is given: nothing here was measured to support one.

| Screen (`src/command`) | Lines | GPUI Kit has | Size | Unknowns |
| --- | --- | --- | --- | --- |
| Conversation | 1,654 | Message list that follows its end, Markdown, coloured code | L | selection past the screen, search, mermaid diagrams (none), pages and PDF shown inside it |
| Pipeline graph and room | 2,636 | Forms and dialogs, nothing for a graph | L | the whole canvas: pan, zoom, links, handles |
| Terminal | 223 | Nothing | L | a terminal widget on an engine such as `alacritty_terminal`; xterm.js does this work today |
| Session window and layout | 2,678 | Dock, resizable panels, tabs | L | windows placed by hand, windows taken out of the app |
| Dashboards and mods | 1,271 | Web view, grid, charts | L | many web views at once, all above the window; the rest of the mod kit |
| Settings | 2,298 | A settings component, forms, switches, selects | M | many pages: large but plain |
| Session list | 1,582 | Virtual list, tags, menus | M | the user's sections, tag rules, drag |
| Message box | 1,363 | Text box with input methods, popover, attachments, speech | M | @ and / lists, pictures from the clipboard, dictation |
| Files and code editor | 376 | Code editor with tree-sitter, tree | M | large files, completion, languages against CodeMirror |
| Browser view | 586 | Images only | M | a live picture stream to decode and input to send back |
| Automations | 1,332 | Forms, tables, dialogs | M | none known |
| Accounts and agents | 1,259 | Forms, dialogs, progress bars | M | sign-in flows |
| Board, recap, saved pages | 951 | Markdown, lists, web view | M | saved web pages need a web view |
| Decoration | 1,116 | Custom drawing only | M | the aquarium is drawn by hand: redo or drop |
| Menus, dialogs, popovers | 581 | All of them | S | over a mod (section 3) |
| Changes (diff) | 295 | A diff view | S | matching what the page shows |
| Questions asked in a session | 717 | Dialogs, a questionnaire, inputs | S | none known |
| New session | 723 | Select, combobox, inputs | S | none known |
| Search palette and shortcuts | 485 | A command palette, key names | S | none known |
| Usage | 528 | Bar, line and pie charts | S | none known |
| Onboarding and news | 755 | Stepper, carousel | S | none known |
| Notices | 210 | Notifications | S | none known |
| Shared helpers | 451 | Lucide icons, skeletons | S | none known |

The 24,070 lines above are not all. The screen also rests on `src/state` (6,376 lines of logic to write again in Rust), `src/i18n` (6,289, two languages), `src/design` (9,872: 9,057 lines of CSS to redo as native styles, 815 of themes, tokens and components), `src/lib`, `src/link`, `src/net` (2,072) and `App.tsx` with `main.tsx` (336).

## 8. Both screens side by side during the move

- **Same server, same protocol.** The native window is one more client of the WebSocket, as the prototype is. No server change is needed to start. Each new message type then has two screens to teach.
- **One window at a time, behind a setting.** The Mac app opens either the web screen or the native one, and the user can go back. The native one starts with what the prototype has and grows screen by screen.
- **Phones** keep the React page, served by the same server.
- **The Electron parts** have to be replaced before Electron can go: the server's process (ship Node and start it), updates (nothing in GPUI, a system such as Sparkle to add), the keys vault (GPUI can store in the system keychain, but keys sealed by Electron must be moved over), the tray icon (not found in GPUI 0.3.0), notifications and the dock menu (GPUI has them), signing and notarisation of a new kind of package.
- Until Electron goes, the app ships both and grows.

## 9. Recommendation

**No-go.** Keep the React screen and go on measuring it with the same bench.

Look again if one of these changes:

- the typing difference turns out to be felt: try both by hand on a 120 Hz screen or a slower Mac. The bench cannot settle it as it is: `--display` changes only the native side. Both screens would have to be visible, on the same screen, and timed to the presented frame;
- pauses, processor or memory become what users complain about, for example on battery or with many conversations open: GPUI is well ahead there, and the pause condition is already met;
- the web page stops being needed for phones, so that there is one screen to maintain;
- GPUI and GPUI Kit settle (a GPUI 1.0), and a web view can go under menus without a fork.

## Appendix: the files of each screen

Every file of `src/command` but its tests, 24,070 lines.

- **Conversation**: Feed.tsx, Prose.tsx, ActionBlock.tsx, DiffBlock.tsx, FeedSearch.tsx, useFeedSearch.ts, useSearchMarks.ts, Snippet.tsx, copyCode.ts, copyLinks.ts, CopyOnSelect.tsx, Copyable.tsx, AudioPlayer.tsx, diagrams.ts, Pictures.tsx, Viewer.tsx, BackgroundTasks.tsx, PendingStrip.tsx, useRoomy.ts
- **Pipeline graph and room**: TeamFlow.tsx, TeamsDialog.tsx, TeamBar.tsx, TeamSalon.tsx, ScriptFields.tsx
- **Terminal**: TerminalPanel.tsx
- **Session window and layout**: Detail.tsx, Header.tsx, SessionTabs.tsx, SessionMenu.tsx, TuneMenu.tsx, Stack.tsx, boxes.ts, GridHandles.tsx, FreeHandles.tsx, ResizeHandle.tsx, useWindowDrag.ts, dock.ts, PanelFrame.tsx, BranchCard.tsx, BranchesDialog.tsx, PullRequestBadge.tsx, ClaudeViews.tsx, OutApp.tsx, OutControls.tsx
- **Dashboards and mods**: Dashboards.tsx, useModPage.tsx, ModWindows.tsx, RailMods.tsx, ModsPanel.tsx, BarChart.tsx
- **Settings**: SettingsDialog.tsx, PreferenceFields.tsx, PrefsRow.tsx, StylePicker.tsx, Switch.tsx, Segmented.tsx, SaveNote.tsx, useAutosave.ts, KeysPanel.tsx, DevicesPanel.tsx, QrCode.tsx, PushPhoneRow.tsx, ConnectionsPage.tsx, LogsPanel.tsx, RelayOrder.tsx, useRelays.ts, AppUpdateAction.tsx
- **Session list**: SessionList.tsx, SessionFace.tsx, SessionTitle.tsx, ScrollingName.tsx, CacheDot.tsx, SpawnedRow.tsx, TagChips.tsx, TagEditor.tsx, TagRules.tsx, SavedTags.tsx, useOpenSections.ts, StateBadge.tsx, AgentBadge.tsx, AgentMark.tsx, ProviderChip.tsx
- **Message box**: Composer.tsx, CommandField.tsx, Attachments.tsx, useAttachments.ts, Dictation.tsx, usePathMentions.ts, ownCommands.ts, CacheBand.tsx, AsidePanel.tsx
- **Files and code editor**: FilesView.tsx, CodeEditor.tsx
- **Browser view**: BrowserView.tsx, BrowserPip.tsx
- **Automations**: AutomataBoard.tsx, AutomataDialog.tsx, ScheduleField.tsx
- **Accounts and agents**: Accounts.tsx, AccountDialog.tsx, AgentAccounts.tsx, AgentCatalog.tsx, AgentsView.tsx
- **Board, recap, saved pages**: BoardDialog.tsx, RecapPage.tsx, PagesView.tsx, PageHead.tsx
- **Decoration**: Aquarium.tsx, aquarium.ts, daylight.ts, dot-field.ts, Fibre.tsx, Marquee.tsx
- **Menus, dialogs, popovers**: ContextMenu.tsx, MenuItems.tsx, Submenu.tsx, FolderMenu.tsx, ProjectMenu.tsx, Modal.tsx, top-layer.ts, useBelow.ts, useMenuBelow.ts, usePanelAbove.ts, useDismiss.ts, AccountAction.tsx
- **Changes (diff)**: Changes.tsx
- **Questions asked in a session**: PermissionPrompt.tsx, QuestionPrompt.tsx, LimitQuestion.tsx, SecretPrompt.tsx, TrustDialog.tsx, SwitchOffDialog.tsx, useAnswerButtons.ts
- **New session**: Launcher.tsx, FolderPicker.tsx, AgentFields.tsx, PersonPicker.tsx, PictureField.tsx
- **Search palette and shortcuts**: SearchPalette.tsx, Shortcuts.tsx, useShortcut.ts
- **Usage**: UsagePanel.tsx, QuotaMeter.tsx, AccountMeter.tsx
- **Onboarding and news**: Onboarding.tsx, Intro.tsx, WhatsNewDialog.tsx, StarPrompt.tsx
- **Notices**: Notices.tsx, NoticeCard.tsx, NoticeCards.tsx, useCacheAlerts.ts
- **Shared helpers**: Icons.tsx, Skeleton.tsx, ErrorBoundary.tsx, useCan.ts, useUndo.ts, usePageStyle.ts, usePhoneBack.ts
