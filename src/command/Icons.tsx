// Snowkite's icons, from Lucide (lucide.dev), all at one size and stroke, in the text colour around them.
// The rest of the page uses these names, so an icon is changed here only.
import type { ReactNode } from 'react';
import type { ApiProvider } from '../../shared/api-accounts.ts';
import type { ModIcon } from '../../shared/mods.ts';
import {
  BadgeCheck, Split, Forward, TextQuote, AppWindow, Crown, Hand, Archive, ShieldCheck, ShieldOff, Eraser, FileDiff, GitBranch, GitCommitHorizontal, GitMerge, GitPullRequest, GitPullRequestDraft, GitPullRequestClosed, EyeOff, ArrowLeft, Check, ArrowRight,
  Bell, BellOff, ChevronDown, ChevronUp, CircleStop, Download, Ellipsis, ExternalLink, File, Link, FileText, Image, Info, LayoutGrid, Maximize2, Minimize2, MessagesSquare, Monitor, Moon, Sun,
  Paperclip, Pause, Pencil, Palette, Play, Plus, Power, CircleDollarSign, Keyboard, NotebookPen, MessageSquareText, ChartColumn, Clock, Minus, Folder, FolderOpen,
  FolderPlus, FilePlus, Save, FileCode, FileBraces, FileImage, FileCog, FileLock, FileArchive, FilePlay, FileMusic, FileSpreadsheet, Copy, Languages, Activity, Webhook, TrendingUp, CalendarDays, Bot,
  CornerDownLeft, ArrowUpDown, ScrollText, Gauge, Timer, Hourglass, Sparkles, ChevronLeft, ChevronRight, RotateCw, CopyPlus, Brain, Shrink, ListChecks, Workflow, Inbox, Search, Settings,
  SlidersHorizontal, Layers, SkipForward, Smartphone, SquareTerminal, Star, Type, Tag, Trash2, User, Users, Volume2, RotateCcw, VolumeX, X, Zap, Globe, KeyRound, PictureInPicture2, Pin, PinOff,
  SquareArrowOutUpRight, House, RotateCwSquare, Camera, Tablet, SquareArrowDownLeft, CodeXml, Eye, FolderSearch, List, Puzzle, Coins, ChartLine, Heart, Rocket, Scale, FlaskConical, Columns2, Space, AtSign, ArrowUp, Square, CircleDot, CircleHelp, CircleX,
  Wrench, WrenchOff, Plug, ListFilter, MousePointer2, LayoutDashboard, GripVertical, FastForward, Unplug, ServerOff, FileX, BookX, LightbulbOff, Laptop, Lock, LockOpen, Undo2, Redo2, Logs, LoaderCircle, Circle,
  CircleCheck, CircleOff, Cloud, Cpu, Trophy, MessageCircle, SquareSlash, Mic, MicOff, CalendarCheck, ArchiveRestore, CircleUserRound, CornerUpLeft, TriangleAlert, ShieldQuestionMark, CircleDashed, LogIn, LogOut, Scan, CalendarClock, Server, MapPin, Contrast, ALargeSmall, Volume1, SquareStack, SunMoon, ScanText, Video, Triangle,
  Bug, Database, Package, ChartPie, Target, Table, SquareKanban, Mail, Radio, SquareDashedMousePointer, Send, Ticket, Flag, Bookmark, AlarmClock, BookOpen, Briefcase, Building2, Lightbulb, Music, Headphones, Gamepad2, CreditCard, Wallet, Receipt, ShoppingCart, Store, Gift, Flame, Leaf, PawPrint, Coffee, Utensils, BicepsFlexed, GraduationCap, Car, Plane, Map as MapShape, Compass,
  PanelLeft, PanelLeftDashed, History, SquareMenu, type LucideIcon,
} from 'lucide-react';

const icon = (Shape: LucideIcon) => () => <Shape className="cp-icon" size={16} strokeWidth={1.75} aria-hidden="true" />;

/** The mods (shared/mods.ts): the header's button and the pictures a mod may wear. */
export const ModsIcon = icon(Puzzle);
export const MOD_ICONS: Record<ModIcon, () => ReactNode> = {
  puzzle: icon(Puzzle), chart: icon(ChartLine), bars: icon(ChartColumn), coins: icon(Coins), timer: icon(Timer), list: icon(List), bell: icon(Bell),
  calendar: icon(CalendarDays), star: icon(Star), heart: icon(Heart), bolt: icon(Zap), globe: icon(Globe), note: icon(NotebookPen), terminal: icon(SquareTerminal),
  trophy: icon(Trophy), shield: icon(ShieldCheck), message: icon(MessageCircle), hourglass: icon(Hourglass),
  'pull-request': icon(GitPullRequest), branch: icon(GitBranch), merge: icon(GitMerge), commit: icon(GitCommitHorizontal), code: icon(CodeXml), bug: icon(Bug), test: icon(FlaskConical), robot: icon(Bot), workflow: icon(Workflow), webhook: icon(Webhook), server: icon(Server), database: icon(Database), cloud: icon(Cloud), cpu: icon(Cpu), package: icon(Package), rocket: icon(Rocket), plug: icon(Plug), key: icon(KeyRound), lock: icon(Lock), wrench: icon(Wrench),
  activity: icon(Activity), gauge: icon(Gauge), trend: icon(TrendingUp), pie: icon(ChartPie), target: icon(Target), table: icon(Table), layers: icon(Layers), board: icon(SquareKanban), dashboard: icon(LayoutDashboard), search: icon(Search), eye: icon(Eye), alert: icon(TriangleAlert),
  inbox: icon(Inbox), mail: icon(Mail), send: icon(Send), tasks: icon(ListChecks), ticket: icon(Ticket), flag: icon(Flag), pin: icon(Pin), tag: icon(Tag), bookmark: icon(Bookmark), clock: icon(Clock), alarm: icon(AlarmClock), folder: icon(Folder), file: icon(FileText), book: icon(BookOpen), link: icon(Link), briefcase: icon(Briefcase), building: icon(Building2), user: icon(User), users: icon(Users),
  bulb: icon(Lightbulb), brain: icon(Brain), sparkles: icon(Sparkles), palette: icon(Palette), image: icon(Image), camera: icon(Camera), video: icon(Video), music: icon(Music), headphones: icon(Headphones), mic: icon(Mic), game: icon(Gamepad2), phone: icon(Smartphone), monitor: icon(Monitor),
  card: icon(CreditCard), wallet: icon(Wallet), receipt: icon(Receipt), cart: icon(ShoppingCart), store: icon(Store), gift: icon(Gift),
  home: icon(House), sun: icon(Sun), moon: icon(Moon), fire: icon(Flame), leaf: icon(Leaf), paw: icon(PawPrint), coffee: icon(Coffee), food: icon(Utensils), fitness: icon(BicepsFlexed), school: icon(GraduationCap), car: icon(Car), plane: icon(Plane), map: icon(MapShape), compass: icon(Compass),
};

export const PlusIcon = icon(Plus);
export const LayersIcon = icon(Layers);
export const MicIcon = icon(Mic);
export const MicOffIcon = icon(MicOff);
/** The dashboards of mods, beside the rooms. */
export const DashboardIcon = icon(LayoutDashboard);
/** The corner that resizes a dashboard's tile. */
export const GripIcon = icon(GripVertical);
/** Each action of a session on its own in its thread, with its diff or what it gave back (Preferences.detailedActions). */
export const DiffIcon = icon(FileDiff);
export const ColumnsIcon = icon(Columns2);
export const SpaceIcon = icon(Space);
export const OverviewIcon = icon(SquareMenu);
export const FailedIcon = icon(CircleX);
export const QuestionIcon = icon(CircleHelp);
export const ToolIcon = icon(Wrench);
export const McpIcon = icon(Plug);
export const SessionsIcon = icon(MessagesSquare);
/** The other computer a session runs on. */
export const MachineIcon = icon(Server);

export const FilterIcon = icon(ListFilter);
export const InfoIcon = icon(Info);
export const PagesIcon = icon(AppWindow);
/** The floating windows docked back in the grid. */
export const TidyIcon = icon(LayoutGrid);
export const CrewIcon = icon(Users);
export const PersonIcon = icon(User);
export const PipelineIcon = icon(Workflow);
export const LockOpenIcon = icon(LockOpen);
export const RemoveIcon = icon(Trash2);
export const ItsMeIcon = icon(CircleUserRound);
export const TurnLeftIcon = icon(CornerUpLeft);
export const ResetIcon = icon(RotateCcw);
export const SlashCommandIcon = icon(SquareSlash);
export const BellIcon = ({ muted }: { muted: boolean }) => (muted ? <BellOffIcon /> : <BellOnIcon />);
const BellOnIcon = icon(Bell);
const BellOffIcon = icon(BellOff);
export const SoundIcon = ({ muted }: { muted: boolean }) => (muted ? <SoundOffIcon /> : <SoundOnIcon />);
const SoundOnIcon = icon(Volume2);
export const SoundOffIcon = icon(VolumeX);
export const PaperclipIcon = icon(Paperclip);
export const ImageIcon = icon(Image);
export const SearchIcon = icon(Search);
export const ChevronUpIcon = icon(ChevronUp);
export const ChevronDownIcon = icon(ChevronDown);
export const CheckIcon = icon(Check);
export const OfficialIcon = icon(BadgeCheck);
export const CloseIcon = icon(X);
export const PencilIcon = icon(Pencil);
export const StarIcon = icon(Star);
export const PowerIcon = icon(Power);
/** A session's browser (BrowserView). */
export const GlobeIcon = icon(Globe);
export const PipIcon = icon(PictureInPicture2);
/** An iOS simulator's buttons (SimulatorView). */
export const HomeIcon = icon(House);
/** Android's own drawing of its Back, laid on its side by the bar (cp-sim__back) */
export const AndroidBackIcon = icon(Triangle);
export const RotateDeviceIcon = icon(RotateCwSquare);
export const CaptureIcon = icon(Camera);
export const TabletIcon = icon(Tablet);
export const CursorIcon = icon(MousePointer2);
/** The simulator's settings and its other buttons (SimulatorSettings). */
export const AppearanceIcon = icon(SunMoon);
export const ElementsIcon = icon(ScanText);
export const FilmIcon = icon(Video);
export const PlaceIcon = icon(MapPin);
export const ContrastIcon = icon(Contrast);
export const TextSizeIcon = icon(ALargeSmall);
export const QuieterIcon = icon(Volume1);
export const OpenAppsIcon = icon(SquareStack);
/** The apps of the Mac (ComputerView). */
export const MacAppsIcon = icon(Monitor);
/** A window taken out of Snowkite (src/state/out.ts): out, back in, kept over the other apps or not. */
export const PopOutIcon = icon(SquareArrowOutUpRight);
export const PutBackIcon = icon(SquareArrowDownLeft);
export const PinIcon = icon(Pin);
export const UnpinIcon = icon(PinOff);
export const TagIcon = icon(Tag);
export const ShieldOffIcon = icon(ShieldOff);
export const KeyIcon = icon(KeyRound);
export const LockIcon = icon(Lock);
export const LaptopIcon = icon(Laptop);
export const UndoIcon = icon(Undo2);
export const ForkIcon = icon(Split);
export const ForwardIcon = icon(Forward);
export const QuoteIcon = icon(TextQuote);
/** a trigger that runs once, a deleted one put back */
export const OnceIcon = icon(CalendarCheck);
export const RestoreIcon = icon(ArchiveRestore);
export const RedoIcon = icon(Redo2);
/** Remote Control: the session reached from the phone or claude.ai. */
export const PhoneIcon = icon(Smartphone);
/** Settings > Devices: the state of the access (ready, being set up, off) */
export const ReadyIcon = icon(CircleCheck);
export const TodoIcon = icon(Circle);
/**
 * The loading circle. Its span takes the icon's class and turns, the svg inside only fills it:
 * Chrome does not run an animation set on an svg element on the compositor, so a spinning svg
 * restyled the page on every frame.
 */
export const StartingIcon = () => <span className="cp-icon cp-spinner" aria-hidden="true"><LoaderCircle className="cp-spinner__shape" size={16} strokeWidth={1.75} aria-hidden="true" /></span>;
export const OffIcon = icon(CircleOff);
export const TerminalIcon = icon(SquareTerminal);
export const TypeIcon = icon(Type);
/**
 * The Run button of a shell code block, written into the HTML of a message (src/lib/markdown.ts), where React draws
 * nothing: Lucide's "terminal", at the size and stroke of the others.
 */
export const RUN_ICON_HTML = '<svg class="cp-icon" viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19h8"/><path d="m4 17 6-6-6-6"/></svg>';
export const DownloadIcon = icon(Download);
export const FileIcon = icon(File);
export const FileTextIcon = icon(FileText);
export const ExternalLinkIcon = icon(ExternalLink);
export const LinkIcon = icon(Link);
export const AlertIcon = icon(TriangleAlert);
export const PermissionIcon = icon(ShieldQuestionMark);
export const PendingIcon = icon(CircleDashed);
export const LoginIcon = icon(LogIn);
export const LogoutIcon = icon(LogOut);
export const FitIcon = icon(Scan);
/** The office. */
export const DeskIcon = icon(Monitor);
/** Putting a session to rest. */
export const RestIcon = icon(Moon);
export const WakeIcon = icon(Sun);
export const MoreIcon = icon(Ellipsis);
export const PauseIcon = icon(Pause);
export const HandIcon = icon(Hand);
export const LeadIcon = icon(Crown);
export const PlayIcon = icon(Play);
export const ServerIcon = icon(Radio);
export const PointIcon = icon(SquareDashedMousePointer);
export const StopIcon = icon(CircleStop);
export const NextIcon = icon(SkipForward);
export const SendIcon = icon(ArrowRight);
export const SendUpIcon = icon(ArrowUp);
export const SquareStopIcon = icon(Square);
export const AtIcon = icon(AtSign);
export const MaximizeIcon = icon(Maximize2);
export const MinimizeIcon = icon(Minimize2);
export const TuneIcon = icon(SlidersHorizontal);
export const UltracodeIcon = icon(Zap);
/** Claude Code's fast mode, in the model's menu. */
export const FastIcon = icon(FastForward);
export const SettingsIcon = icon(Settings);
/** A message from another session, when its sender is not someone of the crew. */
export const PeerIcon = icon(MessagesSquare);
export const BackIcon = icon(ArrowLeft);
export const RefreshIcon = icon(RotateCw);

/* The search palette and the settings: one icon per kind of result, per section and per row. */
export const CostIcon = icon(CircleDollarSign);
export const KeyboardIcon = icon(Keyboard);
export const PinchIcon = icon(Shrink);
export const NotesIcon = icon(NotebookPen);
export const MessageIcon = icon(MessageSquareText);
export const ChartIcon = icon(ChartColumn);
export const ClockIcon = icon(Clock);
export const HistoryIcon = icon(History);
export const FolderIcon = icon(Folder);
export const FolderOpenIcon = icon(FolderOpen);
export const NewFolderIcon = icon(FolderPlus);
export const NewFileIcon = icon(FilePlus);
export const SaveIcon = icon(Save);
export const CodeIcon = icon(CodeXml);
export const PreviewIcon = icon(Eye);
export const RevealIcon = icon(FolderSearch);
/** A file of the explorer, by kind (see fileKind in src/state/files.ts). */
export const FileCodeIcon = icon(FileCode);
export const FileDataIcon = icon(FileBraces);
export const FileImageIcon = icon(FileImage);
export const FileConfigIcon = icon(FileCog);
export const FileLockIcon = icon(FileLock);
export const FileArchiveIcon = icon(FileArchive);
export const FileVideoIcon = icon(FilePlay);
export const FileAudioIcon = icon(FileMusic);
export const FileTableIcon = icon(FileSpreadsheet);
export const CopyIcon = icon(Copy);
export const LanguageIcon = icon(Languages);
export const ActivityIcon = icon(Activity);
export const TrendIcon = icon(TrendingUp);
export const WeekIcon = icon(CalendarDays);
export const AgentIcon = icon(Bot);
/** The custom agent, which has no logo of its own, shown where the agents' logos are. */
export const AgentLogoIcon = () => <Bot className="cp-icon" data-brand size={16} strokeWidth={1.75} aria-hidden="true" />;
/** an automaton: a headless agent of the user's orchestrator, watched read-only (shared/automata.ts) */
export const AutomatonIcon = icon(CalendarClock);
export const WebhookIcon = icon(Webhook);
export const EnterIcon = icon(CornerDownLeft);
export const ArrowsIcon = icon(ArrowUpDown);
export const ChangelogIcon = icon(ScrollText);
export const LogsIcon = icon(Logs);
export const GaugeIcon = icon(Gauge);
export const TimerIcon = icon(Timer);
/** The prompt cache of a conversation, counted down (src/command/CacheBand.tsx) */
export const CacheIcon = icon(Hourglass);
export const SparklesIcon = icon(Sparkles);
export const PaletteIcon = icon(Palette);
export const ThinkingIcon = icon(Brain);
export const DuplicateIcon = icon(CopyPlus);
export const CompactIcon = icon(Shrink);
export const PlanIcon = icon(ListChecks);
export const GuardIcon = icon(ShieldCheck);
/** What a trigger's runs start without (shared/triggers.ts TriggerRestrict): plugins, MCP servers, CLAUDE.md files, skills, auto memory. */
export const PluginOffIcon = icon(Unplug);
export const ServerOffIcon = icon(ServerOff);
export const InstructionsOffIcon = icon(FileX);
export const SkillOffIcon = icon(LightbulbOff);
export const ToolOffIcon = icon(WrenchOff);
export const MemoryOffIcon = icon(BookX);
export const InboxIcon = icon(Inbox);
export const UnreadIcon = icon(CircleCheck);
export const PeakIcon = icon(Zap);
export const ChevronLeftIcon = icon(ChevronLeft);
export const ChevronRightIcon = icon(ChevronRight);

/* A session on a branch of its own (worktrees): its branch, merging it, a pull request, keeping it, the cleaning panel. */
export const BranchIcon = icon(GitBranch);
export const MergeIcon = icon(GitMerge);
export const CommitIcon = icon(GitCommitHorizontal);
export const TicketIcon = icon(Ticket);
export const IssueIcon = icon(CircleDot);
export const PullRequestIcon = icon(GitPullRequest);
export const PullRequestDraftIcon = icon(GitPullRequestDraft);
export const PullRequestClosedIcon = icon(GitPullRequestClosed);
/** stop watching a pull request */
export const UnwatchIcon = icon(EyeOff);
/** The pages of the rail: choosing those it shows, taking one off. */
export const RailIcon = icon(PanelLeft);
export const RailHideIcon = icon(PanelLeftDashed);
export const KeepIcon = icon(Archive);
export const CleanIcon = icon(Eraser);

/** The official marks of the chat apps (Simple Icons, CC0), in a tile of their colour (design/components.css, .cp-brand). */
const BRAND_PATHS = {
  telegram: 'M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z',
  slack: 'M5.042 15.165a2.528 2.528 0 0 1-2.52 2.523A2.528 2.528 0 0 1 0 15.165a2.527 2.527 0 0 1 2.522-2.52h2.52v2.52zM6.313 15.165a2.527 2.527 0 0 1 2.521-2.52 2.527 2.527 0 0 1 2.521 2.52v6.313A2.528 2.528 0 0 1 8.834 24a2.528 2.528 0 0 1-2.521-2.522v-6.313zM8.834 5.042a2.528 2.528 0 0 1-2.521-2.52A2.528 2.528 0 0 1 8.834 0a2.528 2.528 0 0 1 2.521 2.522v2.52H8.834zM8.834 6.313a2.528 2.528 0 0 1 2.521 2.521 2.528 2.528 0 0 1-2.521 2.521H2.522A2.528 2.528 0 0 1 0 8.834a2.528 2.528 0 0 1 2.522-2.521h6.312zM18.956 8.834a2.528 2.528 0 0 1 2.522-2.521A2.528 2.528 0 0 1 24 8.834a2.528 2.528 0 0 1-2.522 2.521h-2.522V8.834zM17.688 8.834a2.528 2.528 0 0 1-2.523 2.521 2.527 2.527 0 0 1-2.52-2.521V2.522A2.527 2.527 0 0 1 15.165 0a2.528 2.528 0 0 1 2.523 2.522v6.312zM15.165 18.956a2.528 2.528 0 0 1 2.523 2.522A2.528 2.528 0 0 1 15.165 24a2.527 2.527 0 0 1-2.52-2.522v-2.522h2.52zM15.165 17.688a2.527 2.527 0 0 1-2.52-2.523 2.526 2.526 0 0 1 2.52-2.52h6.313A2.527 2.527 0 0 1 24 15.165a2.528 2.528 0 0 1-2.522 2.523h-6.313z',
  discord: 'M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z',
} as const;
export type Brand = keyof typeof BRAND_PATHS;
export const BrandIcon = ({ brand }: { brand: Brand }) => (
  <span className="cp-brand" data-brand={brand} aria-hidden="true">
    <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true"><path d={BRAND_PATHS[brand]} /></svg>
  </span>
);
export const MinusIcon = icon(Minus);

const brand = (path: string) => () => <svg className="cp-icon" data-brand viewBox="0 0 24 24" width={16} height={16} fill="currentColor" aria-hidden="true"><path d={path} /></svg>;

export const AnthropicIcon = brand('M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z');
export const DeepSeekIcon = brand('M23.748 4.651c-.254-.124-.364.113-.512.233-.051.04-.094.09-.137.137-.372.397-.806.657-1.373.626-.829-.046-1.537.214-2.163.848-.133-.782-.575-1.248-1.247-1.548-.352-.155-.708-.311-.955-.65-.172-.24-.219-.509-.305-.774-.055-.16-.11-.323-.293-.35-.2-.031-.278.136-.356.276-.313.572-.434 1.202-.422 1.84.027 1.436.633 2.58 1.838 3.393.137.094.172.187.129.323-.082.28-.18.553-.266.833-.055.179-.137.218-.328.14a5.5 5.5 0 0 1-1.737-1.179c-.857-.828-1.631-1.743-2.597-2.46a12 12 0 0 0-.689-.47c-.985-.957.13-1.743.387-1.836.27-.098.094-.433-.778-.428-.872.003-1.67.295-2.687.685a3 3 0 0 1-.465.136 9.6 9.6 0 0 0-2.883-.101c-1.885.21-3.39 1.1-4.497 2.622C.082 8.776-.231 10.854.152 13.02c.403 2.284 1.568 4.175 3.36 5.653 1.857 1.533 3.997 2.284 6.438 2.14 1.482-.085 3.132-.284 4.994-1.86.47.234.962.328 1.78.398.629.058 1.235-.031 1.705-.129.735-.155.684-.836.418-.961-2.155-1.004-1.682-.595-2.112-.926 1.095-1.295 2.768-3.598 3.284-6.733.05-.346.115-.834.108-1.114-.004-.171.035-.238.23-.257a4.2 4.2 0 0 0 1.545-.475c1.397-.763 1.96-2.016 2.093-3.517.02-.23-.004-.467-.247-.588M11.58 18.168c-2.088-1.642-3.101-2.183-3.52-2.16-.39.024-.32.472-.234.763.09.288.207.487.371.74.114.167.192.416-.113.603-.673.416-1.842-.14-1.897-.168-1.361-.801-2.5-1.86-3.301-3.306-.775-1.393-1.225-2.888-1.299-4.482-.02-.385.094-.522.477-.592a4.7 4.7 0 0 1 1.53-.038c2.131.311 3.946 1.264 5.467 2.774.868.86 1.525 1.887 2.202 2.89.72 1.066 1.494 2.082 2.48 2.915.348.291.626.513.892.677-.802.09-2.14.109-3.055-.615zm1.001-6.44a.306.306 0 0 1 .415-.287.3.3 0 0 1 .113.074.3.3 0 0 1 .086.214c0 .17-.136.307-.308.307a.303.303 0 0 1-.306-.307m3.11 1.596c-.2.081-.4.151-.591.16a1.25 1.25 0 0 1-.798-.254c-.274-.23-.47-.358-.551-.758a1.7 1.7 0 0 1 .015-.588c.07-.327-.007-.537-.238-.727-.188-.156-.426-.199-.689-.199a.6.6 0 0 1-.254-.078.253.253 0 0 1-.114-.358 1 1 0 0 1 .192-.21c.356-.202.767-.136 1.146.016.352.144.618.408 1.001.782.392.451.462.576.685.915.176.264.336.536.446.848.066.194-.02.353-.25.45');
export const OpenRouterIcon = brand('M16.778 1.844v1.919q-.569-.026-1.138-.032-.708-.008-1.415.037c-1.93.126-4.023.728-6.149 2.237-2.911 2.066-2.731 1.95-4.14 2.75-.396.223-1.342.574-2.185.798-.841.225-1.753.333-1.751.333v4.229s.768.108 1.61.333c.842.224 1.789.575 2.185.799 1.41.798 1.228.683 4.14 2.75 2.126 1.509 4.22 2.11 6.148 2.236.88.058 1.716.041 2.555.005v1.918l7.222-4.168-7.222-4.17v2.176c-.86.038-1.611.065-2.278.021-1.364-.09-2.417-.357-3.979-1.465-2.244-1.593-2.866-2.027-3.68-2.508.889-.518 1.449-.906 3.822-2.59 1.56-1.109 2.614-1.377 3.978-1.466.667-.044 1.418-.017 2.278.02v2.176L24 6.014Z');
export const ClaudeIcon = brand('m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z');
export const GeminiIcon = brand('M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81');
export const OpenAIIcon = brand('M21.55 10.004a5.416 5.416 0 00-.478-4.501c-1.217-2.09-3.662-3.166-6.05-2.66A5.59 5.59 0 0010.831 1C8.39.995 6.224 2.546 5.473 4.838A5.553 5.553 0 001.76 7.496a5.487 5.487 0 00.691 6.5 5.416 5.416 0 00.477 4.502c1.217 2.09 3.662 3.165 6.05 2.66A5.586 5.586 0 0013.168 23c2.443.006 4.61-1.546 5.361-3.84a5.553 5.553 0 003.715-2.66 5.488 5.488 0 00-.693-6.497v.001zm-8.381 11.558a4.199 4.199 0 01-2.675-.954c.034-.018.093-.05.132-.074l4.44-2.53a.71.71 0 00.364-.623v-6.176l1.877 1.069c.02.01.033.029.036.05v5.115c-.003 2.274-1.87 4.118-4.174 4.123zM4.192 17.78a4.059 4.059 0 01-.498-2.763c.032.02.09.055.131.078l4.44 2.53c.225.13.504.13.73 0l5.42-3.088v2.138a.068.068 0 01-.027.057L9.9 19.288c-1.999 1.136-4.552.46-5.707-1.51h-.001zM3.023 8.216A4.15 4.15 0 015.198 6.41l-.002.151v5.06a.711.711 0 00.364.624l5.42 3.087-1.876 1.07a.067.067 0 01-.063.005l-4.489-2.559c-1.995-1.14-2.679-3.658-1.53-5.63h.001zm15.417 3.54l-5.42-3.088L14.896 7.6a.067.067 0 01.063-.006l4.489 2.557c1.998 1.14 2.683 3.662 1.529 5.633a4.163 4.163 0 01-2.174 1.807V12.38a.71.71 0 00-.363-.623zm1.867-2.773a6.04 6.04 0 00-.132-.078l-4.44-2.53a.731.731 0 00-.729 0l-5.42 3.088V7.325a.068.068 0 01.027-.057L14.1 4.713c2-1.137 4.555-.46 5.707 1.513.487.833.664 1.809.499 2.757h.001zm-11.741 3.81l-1.877-1.068a.065.065 0 01-.036-.051V6.559c.001-2.277 1.873-4.122 4.181-4.12.976 0 1.92.338 2.671.954-.034.018-.092.05-.131.073l-4.44 2.53a.71.71 0 00-.365.623l-.003 6.173v.002zm1.02-2.168L12 9.25l2.414 1.375v2.75L12 14.75l-2.415-1.375v-2.75z');
/** Kimi's and OpenCode's marks, from lobe-icons (MIT). */
export const KimiIcon = brand('M21.846 0a1.923 1.923 0 110 3.846H20.15a.226.226 0 01-.227-.226V1.923C19.923.861 20.784 0 21.846 0zM11.065 11.199l7.257-7.2c.137-.136.06-.41-.116-.41H14.3a.164.164 0 00-.117.051l-7.82 7.756c-.122.12-.302.013-.302-.179V3.82c0-.127-.083-.23-.185-.23H3.186c-.103 0-.186.103-.186.23V19.77c0 .128.083.23.186.23h2.69c.103 0 .186-.102.186-.23v-3.25c0-.069.025-.135.069-.178l2.424-2.406a.158.158 0 01.205-.023l6.484 4.772a7.677 7.677 0 003.453 1.283c.108.012.2-.095.2-.23v-3.06c0-.117-.07-.212-.164-.227a5.028 5.028 0 01-2.027-.807l-5.613-4.064c-.117-.078-.132-.279-.028-.381z');
export const OpenCodeIcon = brand('M16 6H8v12h8V6zm4 16H4V2h16v20z');
export const PROVIDER_ICONS: Record<ApiProvider, () => ReactNode> = { anthropic: AnthropicIcon, deepseek: DeepSeekIcon, openrouter: OpenRouterIcon, bedrock: icon(Cloud), ollama: icon(Cpu), lmstudio: icon(Cpu), custom: icon(Globe) };

export function BrandMark() {
  return (
    <svg className="cp-brand" viewBox="0 0 64 64" aria-hidden="true">
      <path d="M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982ZM18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z" fill="currentColor" />
    </svg>
  );
}

export const DeployIcon = icon(Rocket);
export const LegalIcon = icon(Scale);
export const TestIcon = icon(FlaskConical);
