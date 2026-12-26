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
| A row's one line: what it asks, its error, what it said last, since when its machine is away | src/command/SessionLine.tsx | screens/sessions/rows.rs, shared/marks/faces.rs | same; a machine's name with no room is clipped to its icon, where the page's runs under the dots |
| The card of a row, asking and answering | src/command/RowCard.tsx | screens/sessions/card/mod.rs | same |
| Switch off a session with its own branch | src/command/SwitchOffDialog.tsx | screens/notices/mod.rs | same |
| Name, face, state badge | src/command/SessionTitle.tsx, SessionFace.tsx, StateBadge.tsx | screens/shared/marks | same |
| Tags, tag editor, suggested tag | src/command/TagChips.tsx, TagEditor.tsx | screens/rail/tags.rs, shared/marks | same |
| Provider, agent, machine, cache, pull request, branch marks | src/command/ProviderChip.tsx, AgentBadge.tsx, AgentMark.tsx, MachineBadge.tsx, CacheDot.tsx, PullRequestBadge.tsx, BranchCard.tsx | screens/shared/marks, icons/marks.rs | same |
| Session pane: head, chips, views, split, zoom | src/command/Detail.tsx, SessionTabs.tsx | screens/window/session/ | same (the back button is the phone page's only) |
| Head of a session, its chips and tools | SessionHead.tsx, SessionTabs.tsx, useToolTabs.tsx, TerminalSlot.tsx | screens/window/session/ | same |
| Pages of the rail and the hidden sessions | RailPages.tsx | screens/rail/pages.rs | same |
| Sessions side by side, handles | src/command/Stack.tsx, GridHandles.tsx, FreeHandles.tsx, ResizeHandle.tsx | screens/window/stack/ | same |
| Sessions as tabs: the bar, its menus, the closed tabs | src/command/OpenTabs.tsx | screens/window/tabs/ | same |
| Pipeline bar of an agent's session | src/command/TeamBar.tsx | screens/pipelines/room | same |
| Conversation | src/command/Feed.tsx | screens/conversation/thread/ | same |
| Its scrolling, checkpoints, rewind, fork, retry | ThreadScroller.tsx, RewindDialog.tsx | screens/conversation/thread/, message/ | same |
| Menu of a message, what is selected, quotes | MessageLayer.tsx, SelectionBubble.tsx, Quotes.tsx | screens/conversation/message/ | same |
| Result cards and sent files | ResultCard.tsx, ThreadFiles.tsx | screens/conversation/result/ | same |
| Search in a conversation | src/command/FeedSearch.tsx | screens/conversation/thread/find.rs | same |
| Tool actions, diffs | src/command/ActionBlock.tsx, DiffBlock.tsx | screens/conversation/blocks/action.rs, thread/ | same |
| Background tasks | src/command/BackgroundTasks.tsx | screens/conversation/blocks/tasks.rs | same |
| Aside (/btw) | src/command/AsidePanel.tsx | screens/conversation/blocks/aside.rs | same |
| Pending strip | src/command/PendingStrip.tsx | screens/conversation/blocks/pending.rs | same |
| Copy on select | src/command/CopyOnSelect.tsx | screens/conversation/thread/list.rs | same |
| Search snippets, copy buttons | src/command/Snippet.tsx, Copyable.tsx | kit, screens/shared | same |
| Message box, queue, banners, stop/send | src/command/Composer.tsx | screens/composer/box/ | same |
| Plan strip, tools of the box | PlanStrip.tsx, ComposerTools.tsx | screens/composer/box/ | same |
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
| Shared controls and parts, drawn inside the screens above | Modal.tsx, Switch.tsx, Segmented.tsx, PageHead.tsx, PanelFrame.tsx, QrCode.tsx, SaveNote.tsx, Skeleton.tsx, ScrollingName.tsx, Marquee.tsx, QuotaMeter.tsx, PreviewBar.tsx, Halo.tsx, design/Tooltip.tsx, ToolLogo.tsx, ModLogo.tsx, OwnToolLogo.tsx, Icons.tsx | kit/, icons/, screens/shared/ | same |

## Settings, automations, mods and the rest

| Screen or dialog | Page | Window | Same, or the difference and its reason |
| --- | --- | --- | --- |
| Settings and its search | SettingsDialog.tsx | screens/settings/main/{frame,rows,mod,draft}.rs | same |
| Settings rows | PrefsRow.tsx | screens/settings/main/rows.rs | same |
| Apps of the Mac a session may use without asking | AgreedAppsRow.tsx | screens/settings/main/rows.rs | same |
| About: the version, the programs and their updates, the checkup | src/command/Checkup.tsx | screens/settings/programs/ | same; on a lost server "Check again" is freed and asks again, and an update under way is forgotten when the server comes back, where the page says it for ever |
| Saved prompts, scripts of each repository | src/command/Snippets.tsx, ProjectScripts.tsx | screens/settings/saved/ | same |
| Accounts and agents in the order they take over | src/command/Roster.tsx | screens/accounts/ | same |
| Messengers (chat bots) | src/command/Messengers.tsx | screens/settings/links/bots.rs | same |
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
| Mac apps: bar, card, guide, view | ComputerBar.tsx, ComputerCard.tsx, ComputerGuide.tsx, ComputerView.tsx, ComputerPhase.tsx, AppIcon.tsx | screens/computer/ | same |
| Changes and line comments | GitCode.tsx, DiffBlock.tsx | screens/git/code/, screens/changes/ | same; a blank line of a diff is named for a screen reader by what a press on it does |
| Git panel | GitPanel.tsx, GitParts.tsx, GitSteps.tsx, LineCounts.tsx | screens/git/panel/ | same |
| Pull request | GitPullRequest.tsx | screens/git/pull_request/ | same |
| Tools page | AddonsPage.tsx, ToolsTab.tsx, ToolPanel.tsx, ToolConnections.tsx, ToolsMap.tsx, ServerDialog.tsx | screens/tools/ | same |
| Simulators: the devices and their screen | SimulatorView.tsx, SimulatorDevices.tsx | screens/simulator/view/, android/ | same |
| What is seen and set on a simulator | SimulatorEyes.tsx, SimulatorSettings.tsx | screens/simulator/eyes/, settings/ | same |
| An app on the simulator | SimulatorApp.tsx | screens/simulator/app/ | same |
| Sharp or light picture of a phone | SimulatorQuality.tsx | none | page only: a choice for a linked phone, this computer always has the sharp one |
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

## What main brought

What changed on main while the window was written, up to 2.14.3, file by file. Paths of the window are from `native/`. What came after is below, commit by commit.

| What | Files of main | Window | Carried over, with its test, or why not |
| --- | --- | --- | --- |
| Messages, rules and shared types | shared/activity.ts, shared/capabilities.ts, shared/computer.ts, shared/cut-markdown.test.ts, shared/cut-markdown.ts, shared/cuts.test.ts, shared/cuts.ts, shared/file-mentions.test.ts, shared/file-mentions.ts, shared/git.test.ts, shared/git.ts, shared/mods-sort.test.ts, shared/mods.test.ts, shared/mods.ts, shared/protocol.ts, shared/rail.test.ts, shared/rail.ts, shared/secrets.ts, shared/shortcuts.test.ts, shared/shortcuts.ts, shared/simulator-app.test.ts, shared/simulator-app.ts, shared/simulator-settings.ts, shared/simulator.ts, shared/teams.ts, shared/tools.test.ts, shared/tools.ts, shared/triggers.ts, src/lib/format.ts, src/lib/markdown.ts, src/net/connection.ts | core/src/protocol, core/src/rules | carried over: core/src/protocol/tests.rs, tools/protocol-samples.test.ts |
| The words | src/i18n/en/addons.ts, src/i18n/en/automata.ts, src/i18n/en/common.ts, src/i18n/en/composer.ts, src/i18n/en/computer.ts, src/i18n/en/focus.ts, src/i18n/en/git.ts, src/i18n/en/index.ts, src/i18n/en/link.ts, src/i18n/en/mods.ts, src/i18n/en/search.ts, src/i18n/en/session.ts, src/i18n/en/settings.ts, src/i18n/en/showcase.ts, src/i18n/en/teams.ts, src/i18n/fr/addons.ts, src/i18n/fr/automata.ts, src/i18n/fr/common.ts, src/i18n/fr/composer.ts, src/i18n/fr/computer.ts, src/i18n/fr/focus.ts, src/i18n/fr/git.ts, src/i18n/fr/index.ts, src/i18n/fr/link.ts, src/i18n/fr/mods.ts, src/i18n/fr/search.ts, src/i18n/fr/session.ts, src/i18n/fr/settings.ts, src/i18n/fr/showcase.ts, src/i18n/fr/teams.ts | core/src/words | carried over: tools/convert-words.test.ts |
| Icons and tool logos | public/tools/airtable.svg, public/tools/algolia.svg, public/tools/amplitude.svg, public/tools/appium.svg, public/tools/asana.svg, public/tools/atlassian.svg, public/tools/bitbucket.svg, public/tools/brave.svg, public/tools/circleci.svg, public/tools/clickup.svg, public/tools/cloudflare.svg, public/tools/datadog.svg, public/tools/discord.svg, public/tools/docker.svg, public/tools/elasticsearch.svg, public/tools/expo.svg, public/tools/figma.svg, public/tools/file.svg, public/tools/firebase.svg, public/tools/folder.svg, public/tools/github.svg, public/tools/gitlab.svg, public/tools/gmail.svg, public/tools/googleanalytics.svg, public/tools/googlecalendar.svg, public/tools/googlechrome.svg, public/tools/googledrive.svg, public/tools/googletagmanager.svg, public/tools/grafana.svg, public/tools/growthbook.svg, public/tools/hubspot.svg, public/tools/huggingface.svg, public/tools/intercom.svg, public/tools/jenkins.svg, public/tools/kubernetes.svg, public/tools/linear.svg, public/tools/miro.svg, public/tools/mixpanel.svg, public/tools/mongodb.svg, public/tools/mysql.svg, public/tools/n8n.svg, public/tools/neon.svg, public/tools/netlify.svg, public/tools/notion.svg, public/tools/obsidian.svg, public/tools/paypal.svg, public/tools/perplexity.svg, public/tools/playwright.svg, public/tools/postgresql.svg, public/tools/posthog.svg, public/tools/prisma.svg, public/tools/puppeteer.svg, public/tools/railway.svg, public/tools/redis.svg, public/tools/resend.svg, public/tools/revenuecat.svg, public/tools/sanity.svg, public/tools/scrapegraph.svg, public/tools/sentry.svg, public/tools/server.svg, public/tools/shopify.svg, public/tools/slack.svg, public/tools/snowflake.svg, public/tools/sonarqube.svg, public/tools/stripe-small.svg, public/tools/stripe.svg, public/tools/supabase.svg, public/tools/telegram.svg, public/tools/todoist.svg, public/tools/trello.svg, public/tools/vercel.svg, public/tools/webflow.svg, public/tools/wordpress.svg, public/tools/zapier.svg, shared/tool-logos.test.ts, shared/tool-logos.ts, src/command/Icons.tsx, src/command/ModLogo.tsx, src/command/ToolLogo.tsx, src/lib/logo-picture.ts, src/lib/mod-icon-search.test.ts, src/lib/mod-icon-search.ts, src/lib/tool-mark.ts | app/src/icons, app/assets | carried over: app/src/icons/tests.rs, tools_tests.rs, search_tests.rs |
| Points of light, halo and shared controls | src/command/AgentMark.tsx, src/command/Halo.tsx, src/command/PictureField.tsx, src/command/PrefsRow.tsx, src/command/PreviewBar.tsx, src/command/Segmented.tsx, src/command/SessionFace.tsx, src/command/dot-field.test.ts, src/command/dot-field.ts, src/design/agent-light.css, src/design/components.css, src/design/fibre.css, src/design/themes.ts, src/design/tokens.css, src/state/agent-light.ts, src/state/agent-mark.test.ts, src/state/agent-mark.ts | app/src/kit, theme, screens/decoration | carried over: app/src/theme/tests.rs |
| The frame of the new screens | src/App.tsx, src/lib/preferences.ts, src/state/sessions.test.ts, src/state/sessions.ts | core/src/state/desk | carried over: core/src/state/desk/tests.rs |
| Sessions as tabs, the rules | src/state/out-tabs.test.ts, src/state/saved-tabs.test.ts, src/state/session-tabs.test.ts, src/state/tabs.test.ts, src/state/tabs.ts | core/src/state/tabs | carried over: core/src/state/tabs/tests.rs |
| The header of a session and its tools | src/command/Detail.tsx, src/command/SessionHead.tsx, src/command/SessionTabs.tsx, src/command/TerminalSlot.tsx, src/command/useSessionDiff.ts, src/command/useToolTabs.tsx, src/design/redesign-focus.css, src/design/work-panel.css, src/state/left-off.ts | app/src/screens/window/session | carried over: app/src/screens/window/session/tests.rs |
| The rail, its pages and the hidden list | src/command/Header.tsx, src/command/RailMods.tsx, src/command/RailPages.tsx, src/command/RailShortcuts.tsx, src/command/SearchPalette.tsx, src/command/Shortcuts.tsx, src/command/TitleBar.tsx, src/lib/media.ts, src/lib/platform.ts, src/lib/title-bar.ts, src/main.tsx, src/state/dashboards-shown.test.ts, src/state/dashboards-shown.ts, src/state/rail.test.ts, src/state/rail.ts | app/src/screens/rail, window/root, palette | carried over: app/src/screens/rail/tests.rs |
| Sessions as tabs, the bar | src/command/OpenTabs.tsx, src/command/OutApp.tsx, src/command/Stack.tsx, src/command/focusSession.ts, src/command/stopOnEscape.ts, src/design/open-tabs.css, src/lib/typing.ts, src/state/out.ts | app/src/screens/window/tabs, stack, out | carried over: app/src/screens/window/tabs/tests.rs |
| The Git panel | src/command/GitPanel.tsx, src/command/GitParts.tsx, src/command/GitSteps.tsx, src/command/LineCounts.tsx, src/design/git.css, src/state/git-steps.test.ts, src/state/git-steps.ts, src/state/git.test.ts, src/state/git.ts | app/src/screens/git/panel | carried over: app/src/screens/git/panel/tests.rs |
| The code of a change | src/command/Changes.tsx, src/command/GitCode.tsx | app/src/screens/git/code, changes | carried over: app/src/screens/git/code/tests.rs |
| Pull requests | src/command/GitPullRequest.tsx | app/src/screens/git/pull_request | carried over: app/src/screens/git/pull_request/tests.rs |
| Result cards and sent files | src/command/Pictures.tsx, src/command/Prose.tsx, src/command/ResultCard.tsx, src/command/ThreadFiles.tsx, src/command/Viewer.tsx, src/command/proseActions.ts, src/state/result-versions.ts | app/src/screens/conversation/result, shared/media | carried over: app/src/screens/conversation/result/tests.rs |
| Checkpoints, rewind, fork, retry | src/command/AsidePanel.tsx, src/command/Feed.tsx, src/command/PendingStrip.tsx, src/command/ThreadScroller.tsx, src/command/useFeedSearch.ts, src/command/useReturnedFiles.ts, src/state/drafts.test.ts, src/state/drafts.ts, src/state/feed.ts, src/state/thread-place.test.ts, src/state/thread-place.ts | app/src/screens/conversation/thread | carried over: app/src/screens/conversation/thread/tests.rs |
| The menu of a message and quotes | src/command/MessageLayer.tsx, src/command/Quotes.tsx, src/command/RewindDialog.tsx, src/command/SelectionBubble.tsx, src/design/messages.css, src/state/message-points.test.ts, src/state/message-points.ts, src/state/quotes.test.ts, src/state/quotes.ts, src/state/retry-models.test.ts, src/state/retry-models.ts, src/state/thread-message.test.ts, src/state/thread-message.ts | app/src/screens/conversation/message | carried over: app/src/screens/conversation/message/tests.rs |
| Accounts signed out | src/command/AccountAction.tsx, src/command/Accounts.tsx, src/command/AgentCatalog.tsx, src/command/LimitQuestion.tsx, src/command/NoticeCards.tsx, src/command/Notices.tsx, src/command/QuestionPrompt.tsx, src/command/RelayOrder.tsx, src/command/TuneMenu.tsx, src/state/notice-cards.test.ts, src/state/notice-cards.ts | app/src/screens/accounts, menus/tune, questions, notices | carried over: app/src/screens/accounts/claude/tests.rs |
| Saved keys for automations | src/command/AutomataBoard.tsx, src/command/AutomataDialog.tsx, src/command/KeysPanel.tsx, src/command/SecretPrompt.tsx, src/state/keys.test.ts, src/state/keys.ts | app/src/screens/automations, settings/links | carried over: app/src/screens/automations/editor/tests.rs |
| Unread, menus and the list | src/command/ContextMenu.tsx, src/command/MenuItems.tsx, src/command/SessionList.tsx, src/command/SessionMenu.tsx, src/command/Submenu.tsx, src/state/labels.ts, src/state/list-groups.test.ts, src/state/list-groups.ts, src/state/logic.test.ts, src/state/pending.ts, src/state/queue.ts, src/state/status.test.ts, src/state/status.ts | app/src/screens/sessions, menus, core/src/state/list | carried over: app/src/screens/sessions/tests.rs |
| Computer use with Cua Driver | src/command/AppIcon.tsx, src/command/ComputerBar.tsx, src/command/ComputerCard.tsx, src/command/ComputerGuide.tsx, src/command/ComputerPhase.tsx, src/command/ComputerView.tsx, src/design/computer.css, src/state/computer.test.ts, src/state/computer.ts | app/src/screens/computer | carried over: app/src/screens/computer/tests.rs |
| The new settings | src/command/AgreedAppsRow.tsx, src/command/SettingsDialog.tsx, src/design/redesign-settings.css, src/state/settings-index.test.ts, src/state/settings-index.ts | app/src/screens/settings/main | carried over: app/src/screens/settings/main/tests.rs |
| Linked computers and devices | src/command/AccessStatus.tsx, src/command/DeviceTiles.tsx, src/command/DevicesPanel.tsx, src/command/LinkDialog.tsx, src/command/MachineBadge.tsx, src/command/MachinesPanel.tsx, src/design/devices.css, src/state/machines.test.ts, src/state/machines.ts | app/src/screens/settings/links | carried over: app/src/screens/settings/links/tests.rs |
| The Tools page | src/command/AddonsPage.tsx, src/command/OwnToolLogo.tsx, src/command/ServerDialog.tsx, src/command/ToolConnections.tsx, src/command/ToolPanel.tsx, src/command/ToolsMap.tsx, src/command/ToolsTab.tsx, src/design/addons.css, src/state/tools.test.ts, src/state/tools.ts | app/src/screens/tools | carried over: app/src/screens/tools/tests.rs |
| The Mods page | src/command/DescribeField.tsx, src/command/MakingMod.tsx, src/command/ModIconPicker.tsx, src/command/ModsPanel.tsx, src/command/ModsTab.tsx, src/state/mod-making.test.ts, src/state/mod-making.ts | app/src/screens/mods/page | carried over: app/src/screens/mods/page/tests.rs |
| Official mods and their services | public/mod-kit/kit.css, public/mod-kit/kit.js, src/command/Dashboards.tsx, src/command/ModConnect.tsx, src/command/ModSettings.tsx, src/command/ModWindows.tsx, src/command/useModPage.tsx, src/design/redesign-dashboards.css, src/state/mod-services.test.ts, src/state/mod-services.ts, src/state/mods.ts | app/src/screens/mods/windows, connect, dashboards | carried over: app/src/screens/mods/connect/tests.rs |
| The message box and the new session | src/command/CommandField.tsx, src/command/Composer.tsx, src/command/ComposerTools.tsx, src/command/Launcher.tsx, src/command/PlanStrip.tsx, src/command/useAttachments.ts, src/command/useDraft.ts, src/command/useNamedTools.ts, src/design/redesign-launcher.css, src/state/waiting-files.test.ts, src/state/waiting-files.ts | app/src/screens/composer, new_session | carried over: app/src/screens/composer/box/tests.rs |
| New agent tools and pipeline fixes | src/command/TeamSalon.tsx, src/command/TeamsDialog.tsx, src/design/redesign-pipelines.css, src/state/team-writer.ts, src/state/teams.test.ts, src/state/teams.ts | app/src/screens/pipelines, core/src/state/teams | carried over: app/src/screens/pipelines/room/tests.rs |
| IOS simulator devices | src/command/BrowserPip.tsx, src/command/SimulatorDevices.tsx, src/command/SimulatorView.tsx, src/command/useSimulator.ts, src/state/pip.test.ts, src/state/pip.ts, src/state/simulator.test.ts, src/state/simulator.ts | app/src/screens/simulator/view, browser/pip.rs | carried over: app/src/screens/simulator/view/tests.rs |
| See and set a simulator | src/command/SimulatorEyes.tsx, src/command/SimulatorSettings.tsx | app/src/screens/simulator/eyes, settings | carried over: app/src/screens/simulator/eyes/tests.rs |
| IOS apps on the simulator | src/command/SimulatorApp.tsx, src/state/simulator-app.test.ts, src/state/simulator-app.ts | app/src/screens/simulator/app | carried over: app/src/screens/simulator/app/tests.rs |
| The live video of a phone | src/lib/live-video.test.ts, src/lib/live-video.ts | app/src/screens/simulator/video, core/src/net/video.rs | carried over: app/src/screens/simulator/video/tests.rs |
| The simulator process beside the server | desktop/main.ts | package/port.mjs | carried over: tools/port.test.ts |
| Files at a line, browser bar, pages | src/command/BrowserView.tsx, src/command/ClaudeViews.tsx, src/command/CodeEditor.tsx, src/command/FilesView.tsx, src/command/Onboarding.tsx, src/command/PagesView.tsx, src/command/RecapPage.tsx, src/command/useClaudePageLinks.ts, src/state/files.test.ts, src/state/files.ts | app/src/screens/files, browser, pages, board, claude_views, onboarding | carried over: app/src/screens/files/tests.rs |
| What is new in 2.14 | CHANGELOG.md, public/whats-new/2.14.webp, public/whats-new/2.7.webp, src/command/WhatsNewDialog.tsx, src/state/whats-new.ts | app/src/screens/onboarding, core/src/state/accounts/whats_new.rs | carried over: app/src/screens/onboarding/tests.rs, core/src/state/accounts/tests.rs |
| The mod kit | public/mod-kit/GUIDE.md, public/mod-kit/gallery.html | core/src/state/workspace | carried over: core/src/state/workspace/modpage/tests.rs |
| The mods of the catalogue | public/mod-catalog/costs/index.html, public/mod-catalog/costs/mod.json, public/mod-catalog/costs/preview.en.webp, public/mod-catalog/costs/preview.fr.webp, public/mod-catalog/jira/index.html, public/mod-catalog/jira/mod.json, public/mod-catalog/jira/preview.en.webp, public/mod-catalog/jira/preview.fr.webp, public/mod-catalog/jira/source.js, public/mod-catalog/kanban/index.html, public/mod-catalog/kanban/mod.json, public/mod-catalog/kanban/preview.en.webp, public/mod-catalog/kanban/preview.fr.webp, public/mod-catalog/linear/index.html, public/mod-catalog/linear/mod.json, public/mod-catalog/linear/preview.en.webp, public/mod-catalog/linear/preview.fr.webp, public/mod-catalog/linear/source.js, public/mod-catalog/sentry/account.js, public/mod-catalog/sentry/index.html, public/mod-catalog/sentry/mod.json, public/mod-catalog/sentry/preview.en.webp, public/mod-catalog/sentry/preview.fr.webp, public/mod-catalog/sentry/source.js | none | not needed: the server serves them |
| Scripts, model prices | scripts/machine-words.ts, scripts/mod-catalog.test.ts, scripts/orphans-allow.json, shared/model-prices-data.ts | none | not needed in the window: taken as they are, the prices are read from shared/ when it is built |
| The rail counts a pipeline run once (2.14.3) | src/command/Header.tsx, src/state/list-groups.ts, src/state/list-groups.test.ts | app/src/screens/rail/pages.rs, core/src/state/list/list_groups.rs | carried over: core/src/state/list/tests/list_groups.rs |
| The simulators in the packages | .github/workflows/ci.yml, .github/workflows/mac.yml, CLAUDE.md, desktop/licenses/serve-sim.LICENSE, docs/ARCHITECTURE.md, docs/DESIGN.md, docs/design/reference.md, docs/guide/automations.fr.md, docs/guide/automations.md, docs/guide/machines.fr.md, docs/guide/machines.md, docs/guide/mcp.fr.md, docs/guide/mcp.md, docs/guide/secrets.fr.md, docs/guide/secrets.md, docs/guide/sessions.fr.md, docs/guide/sessions.md, electron-builder.yml, package-lock.json, package.json | native/package, the workflows, the guides | not yet: the packages do not carry the simulators |

## What main brought after 2.14.3

Merged up to 8d9a29d7. The words, messages, settings and shared rules of these commits are carried over (core/src/protocol/tests.rs, core/src/rules, tools/convert-words.test.ts); each line says which change brings what it draws.

| What | Files of main | Window | Carried over, with its test, or why not |
| --- | --- | --- | --- |
| Every text reads on every theme, Stop whole with three sessions (fb125e6b) | src/design/themes.ts, src/design/components.css, src/design/git.css, src/design/onboarding.css | app/src/theme, kit, screens | carried over: app/src/theme/tests.rs compares every token with the page's own code on the 14 built in styles and three odd ones. Dimmed words are in the muted colour, icons alone stay dimmed, the first start keeps the classic colours |
| One line per session, answers from the list, tag dots, a tag's colour (5b1d7f2c) | src/state/session-line.ts, src/command/SessionList.tsx, src/command/AskCard.tsx, src/command/SavedTags.tsx, src/design/tag-colors.ts | app/src/screens/sessions, settings/tags, theme | carried over: core/src/state/list/session_line.rs (7 tests), app/src/screens/sessions/tests.rs, marks/tests.rs, settings/tags (the colour chosen for a saved tag, in the rules, the editor, the list and the header), app/src/screens/sessions/tests/card.rs. The answers are in the card, not in the row. src/command/TagChips.tsx: carried over, FitTags removed as on main; src/command/ProviderChip.tsx and src/design/provider-tag.test.ts: removed with the page's |
| The card of a session in the list (701a5eb6) | src/command/RowCard.tsx, src/state/last-said.ts, src/state/ask-card.ts | app/src/screens/sessions/card | carried over: app/src/screens/sessions/tests/card.rs, app/src/screens/questions (the card's sizes), core state for what was last said and asked |
| 203 tool logos and the pencil (741f4c88) | public/tools, shared/tool-logos.ts, src/command/OwnToolLogo.tsx, src/command/ToolPanel.tsx, src/lib/mod-icon-search.ts | app/src/icons, assets, screens/tools | carried over: app/src/icons/tools_tests.rs, app/src/screens/tools/tests.rs. Four logos write their colours with `#`, which the window's toolkit reads |
| Settings page by page, updates, saved prompts, scripts, who takes over, awake (88e50307) | src/command/SettingsDialog.tsx, Checkup.tsx, Snippets.tsx, ProjectScripts.tsx, Roster.tsx, Accounts.tsx, Messengers.tsx, DevicesPanel.tsx, desktop/main.ts | app/src/screens/settings, accounts, composer, rail, palette, desktop | the first start saves main's defaults (app/src/screens/onboarding/tests.rs); carried over: app/src/screens/settings (main, programs, saved, links), accounts/claude, composer/box, palette, screens/rail, app/src/desktop, each with its tests |
| Dictation on a local model (1080011b) | src/command/Dictation.tsx, useDictation.ts, src/state/dictation.ts, src/lib/microphone.ts, shared/dictation.ts, speech-engines, desktop/main.ts | app/src/screens/composer/dictation, package | carried over: app/src/screens/composer/dictation/tests.rs (the composer, a new session, a question, a row's card, a pipeline's room, a window taken out), desktop and package (native/package/port.mjs, scripts/package-native.ts) |
| Escape cancels a dictation before it closes a card (8d9a29d7) | src/command/RowCard.tsx, src/i18n | app/src/screens/sessions/card | carried over: app/src/screens/sessions/tests/card.rs |

| Not needed | Why |
| --- | --- |
| scripts/copy-desktop-assets.mjs | it copied files for Electron's build, which is gone; the licence goes to native/package |
| src/command/SimulatorQuality.tsx | the choice between a sharp and a light picture is for a linked phone: on this computer main always shows the sharp one (App: the page keeps it) |
| src/command/usePresence.ts | presence `inBrowser` tells the server a page is in a web browser: the window never is |
| src/design/cut-rules.test.ts | tests of the page's own style sheets: the window has none |
| src/design/has-rules.test.ts | tests of the page's own style sheets: the window has none |
| src/design/machine-row.test.ts | tests of the page's own style sheets: the window has none |
| src/design/provider-tag.test.ts | tests of the page's own style sheets: the window has none |
| vite.config.ts | the proxy of the page's own development server |
| src/design/redesign-mobile.css | the page on a phone: the window is never that narrow |
| src/state/picture-quality.test.ts | the choice between a sharp and a light picture is for a linked phone: on this computer main always shows the sharp one (App: the page keeps it) |
| src/state/picture-quality.ts | the choice between a sharp and a light picture is for a linked phone: on this computer main always shows the sharp one (App: the page keeps it) |
| vite.desktop.config.ts | it copied files for Electron's build, which is gone; the licence goes to native/package |

| Cases with no twin in Rust | How many | Why |
| --- | --- | --- |
| shared/access.test.ts | 11 | the server watches Tailscale; the window shows the state it is told |
| shared/account-colors.test.ts | 2 | the server gives each account its colour |
| shared/agent-options.test.ts | 3 | the server keeps and filters the options of the agents; the window reads them (core/src/state/teams/agents.rs) |
| shared/agent-usage.test.ts | 4 | the server adds the turns up; the window sums a period (core/src/state/accounts/usage.rs, its own tests) |
| shared/devices.test.ts | 2 | the code and the name a browser gives itself when it links: the page of a phone |
| shared/pwa.test.ts | 5 | the service worker of a browser |
| src/state/picture-quality.test.ts | 2 | the choice between a sharp and a light picture is for a linked phone |

## The walk of what main brought

Page and window side by side on the same made up server (`node native/tools/pictures.ts --place <place> --out <folder>`), at 1440 and 900 px, dark and light, in French and English; then the same day's path on both, comparing what each sends the server: a message, a question answered from the list, a commit message asked from the Git panel, a mod installed, going back before a message, a prompt saved, and the server gone while something is typed. The simulator was looked at with a made up server only: no phone of the computer is listed or started.

What still differs:

| Difference | Reason |
| --- | --- |
| A result card shows an HTML page as its icon, the page draws it live | the window has no web view inside the thread; it opens in the viewer |
| "Automatic updates" is in the window's About and not in a browser's | only the app updates itself |
| The messages of a thread follow the text size, the page's stay at 14 px | the page's own style sheet wins over its setting, which says "in the thread and the message field" |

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
