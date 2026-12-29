//! The icons, the marks of the agents and the logos of the tools: `src/command/Icons.tsx`, `AgentMark.tsx`,
//! `AgentBadge.tsx`, `Fibre.tsx`, `ToolLogo.tsx` and `ModLogo.tsx`.
//!
//! An icon is drawn in the window's text colour (`Cx::foreground`), or the one given with `.color(..)`. It says nothing
//! to a screen reader: the button or the row that holds it bears the name.

pub mod fibre;
pub mod marks;
pub mod picture;
pub mod search;
#[cfg(test)]
mod tests;
pub mod tools;

use rune::{El, Icon, LoopSpec, icon};

/// The size an icon has when nothing else is asked, in points.
pub const SIZE: f32 = 16.0;

/// An icon at `size` points, its lines as thick as at any other size. For the icons made of lines, not for the brands.
pub fn sized(icon: El, size: f32) -> El {
    icon.size(size, size).icon_stroke_scale(SIZE / size)
}

fn drawn(shape: &'static Icon) -> El {
    icon(shape, SIZE).a11y_hidden()
}

/// A shape of `assets/icons/`.
macro_rules! shape {
    ($file:literal) => {{
        static SHAPE: Icon = Icon::svg($file, include_str!(concat!("../../assets/icons/", $file, ".svg")));
        &SHAPE
    }};
}
use shape;

/// One function each, named as on the page without its `Icon`, and all of them by name for the tests.
macro_rules! icons {
    ($($name:ident $file:literal,)*) => {
        $(pub fn $name() -> El {
            drawn(shape!($file))
        })*

        #[cfg(test)]
        const ALL: &[(&str, &str, fn() -> El)] = &[$((stringify!($name), $file, $name)),*];
    };
}

icons! {
    mods "puzzle",
    plus "plus",
    layers "layers",
    mic "mic",
    mic_off "mic-off",
    dashboard "layout-dashboard",
    grip "grip-vertical",
    diff "file-diff",
    columns "columns-2",
    space "space",
    issue "circle-dot",
    ticket "ticket",
    panel_right "panel-right",
    overview "square-menu",
    failed "circle-x",
    question "circle-help",
    tool "wrench",
    mcp "plug",
    sessions "messages-square",
    machine "server",
    filter "list-filter",
    fold_list "panel-left-close",
    unfold_list "panel-left-open",
    info "info",
    pages "app-window",
    tidy "layout-grid",
    crew "users",
    person "user",
    pipeline "workflow",
    lock_open "lock-open",
    laptop "laptop",
    remove "trash-2",
    its_me "circle-user-round",
    turn_left "corner-up-left",
    reset "rotate-ccw",
    slash_command "square-slash",
    bell_on "bell",
    bell_off "bell-off",
    sound_on "volume-2",
    sound_off "volume-x",
    paperclip "paperclip",
    image "image",
    search "search",
    chevron_up "chevron-up",
    chevron_down "chevron-down",
    check "check",
    official "badge-check",
    close "x",
    pencil "pencil",
    star "star",
    power "power",
    globe "globe",
    pip "picture-in-picture-2",
    home "house",
    android_back "triangle",
    rotate_device "rotate-cw-square",
    capture "camera",
    tablet "tablet",
    cursor "mouse-pointer-2",
    appearance "sun-moon",
    elements "scan-text",
    film "video",
    place "map-pin",
    contrast "contrast",
    text_size "a-large-small",
    quieter "volume-1",
    open_apps "square-stack",
    mac_apps "monitor",
    pop_out "square-arrow-out-up-right",
    put_back "square-arrow-down-left",
    pin "pin",
    unpin "pin-off",
    tag "tag",
    shield_off "shield-off",
    key "key-round",
    lock "lock",
    undo "undo-2",
    fork "split",
    forward "forward",
    quote "text-quote",
    once "calendar-check",
    restore "archive-restore",
    redo "redo-2",
    phone "smartphone",
    ready "circle-check",
    todo "circle",
    off "circle-off",
    terminal "square-terminal",
    r#type "type",
    download "download",
    file "file",
    file_text "file-text",
    external_link "external-link",
    link "link",
    alert "triangle-alert",
    permission "shield-question-mark",
    pending "circle-dashed",
    login "log-in",
    logout "log-out",
    fit "scan",
    desk "monitor",
    rest "moon",
    wake "sun",
    more "ellipsis",
    pause "pause",
    hand "hand",
    lead "crown",
    play "play",
    server "radio",
    point "square-dashed-mouse-pointer",
    stop "circle-stop",
    next "skip-forward",
    send "arrow-right",
    send_up "arrow-up",
    square_stop "square",
    at "at-sign",
    maximize "maximize-2",
    minimize "minimize-2",
    tune "sliders-horizontal",
    ultracode "zap",
    fast "fast-forward",
    settings "settings",
    peer "messages-square",
    back "arrow-left",
    refresh "rotate-cw",
    cost "circle-dollar-sign",
    keyboard "keyboard",
    pinch "shrink",
    notes "notebook-pen",
    message "message-square-text",
    chart "chart-column",
    clock "clock",
    history "history",
    folder "folder",
    folder_open "folder-open",
    new_folder "folder-plus",
    new_file "file-plus",
    save "save",
    code "code-xml",
    preview "eye",
    reveal "folder-search",
    file_code "file-code",
    file_data "file-braces",
    file_image "file-image",
    file_config "file-cog",
    file_lock "file-lock",
    file_archive "file-archive",
    file_video "file-play",
    file_audio "file-music",
    file_table "file-spreadsheet",
    copy "copy",
    language "languages",
    activity "activity",
    trend "trending-up",
    week "calendar-days",
    agent "bot",
    automaton "calendar-clock",
    webhook "webhook",
    enter "corner-down-left",
    arrows "arrow-up-down",
    changelog "scroll-text",
    logs "logs",
    gauge "gauge",
    timer "timer",
    cache "hourglass",
    sparkles "sparkles",
    palette "palette",
    thinking "brain",
    duplicate "copy-plus",
    compact "shrink",
    plan "list-checks",
    guard "shield-check",
    plugin_off "unplug",
    server_off "server-off",
    instructions_off "file-x",
    skill_off "lightbulb-off",
    tool_off "wrench-off",
    memory_off "book-x",
    inbox "inbox",
    unread "circle-check",
    peak "zap",
    chevron_left "chevron-left",
    chevron_right "chevron-right",
    branch "git-branch",
    merge "git-merge",
    commit "git-commit-horizontal",
    pull_request "git-pull-request",
    pull_request_draft "git-pull-request-draft",
    pull_request_closed "git-pull-request-closed",
    unwatch "eye-off",
    rail "panel-left",
    rail_hide "panel-left-dashed",
    keep "archive",
    clean "eraser",
    minus "minus",
    deploy "rocket",
    legal "scale",
    test "flask-conical",
}

/// The bell, crossed out when the notices are off.
pub fn bell(muted: bool) -> El {
    if muted { bell_off() } else { bell_on() }
}

/// The speaker, crossed out when the sounds are off.
pub fn sound(muted: bool) -> El {
    if muted { sound_off() } else { sound_on() }
}

/// The Run button of a shell code block.
pub fn run() -> El {
    drawn(shape!("terminal"))
}

/// The loading circle. It rests when the user reduces motion.
pub fn starting() -> El {
    drawn(shape!("loader-circle")).looping(LoopSpec::rotation(0.9))
}

/// The picture a mod wears, by its name in `shared/mods.ts`: the puzzle for one that is not known, as the server does.
pub fn mod_icon(name: &str) -> El {
    drawn(match name {
        "chart" => shape!("chart-line"),
        "bars" => shape!("chart-column"),
        "coins" => shape!("coins"),
        "timer" => shape!("timer"),
        "list" => shape!("list"),
        "bell" => shape!("bell"),
        "calendar" => shape!("calendar-days"),
        "star" => shape!("star"),
        "heart" => shape!("heart"),
        "bolt" => shape!("zap"),
        "globe" => shape!("globe"),
        "note" => shape!("notebook-pen"),
        "terminal" => shape!("square-terminal"),
        "trophy" => shape!("trophy"),
        "shield" => shape!("shield-check"),
        "message" => shape!("message-circle"),
        "hourglass" => shape!("hourglass"),
        "pull-request" => shape!("git-pull-request"),
        "branch" => shape!("git-branch"),
        "merge" => shape!("git-merge"),
        "commit" => shape!("git-commit-horizontal"),
        "code" => shape!("code-xml"),
        "bug" => shape!("bug"),
        "test" => shape!("flask-conical"),
        "robot" => shape!("bot"),
        "workflow" => shape!("workflow"),
        "webhook" => shape!("webhook"),
        "server" => shape!("server"),
        "database" => shape!("database"),
        "cloud" => shape!("cloud"),
        "cpu" => shape!("cpu"),
        "package" => shape!("package"),
        "rocket" => shape!("rocket"),
        "plug" => shape!("plug"),
        "key" => shape!("key-round"),
        "lock" => shape!("lock"),
        "wrench" => shape!("wrench"),
        "activity" => shape!("activity"),
        "gauge" => shape!("gauge"),
        "trend" => shape!("trending-up"),
        "pie" => shape!("chart-pie"),
        "target" => shape!("target"),
        "table" => shape!("table"),
        "layers" => shape!("layers"),
        "board" => shape!("square-kanban"),
        "dashboard" => shape!("layout-dashboard"),
        "search" => shape!("search"),
        "eye" => shape!("eye"),
        "alert" => shape!("triangle-alert"),
        "inbox" => shape!("inbox"),
        "mail" => shape!("mail"),
        "send" => shape!("send"),
        "tasks" => shape!("list-checks"),
        "ticket" => shape!("ticket"),
        "flag" => shape!("flag"),
        "pin" => shape!("pin"),
        "tag" => shape!("tag"),
        "bookmark" => shape!("bookmark"),
        "clock" => shape!("clock"),
        "alarm" => shape!("alarm-clock"),
        "folder" => shape!("folder"),
        "file" => shape!("file-text"),
        "book" => shape!("book-open"),
        "link" => shape!("link"),
        "briefcase" => shape!("briefcase"),
        "building" => shape!("building-2"),
        "user" => shape!("user"),
        "users" => shape!("users"),
        "bulb" => shape!("lightbulb"),
        "brain" => shape!("brain"),
        "sparkles" => shape!("sparkles"),
        "palette" => shape!("palette"),
        "image" => shape!("image"),
        "camera" => shape!("camera"),
        "video" => shape!("video"),
        "music" => shape!("music"),
        "headphones" => shape!("headphones"),
        "mic" => shape!("mic"),
        "game" => shape!("gamepad-2"),
        "phone" => shape!("smartphone"),
        "monitor" => shape!("monitor"),
        "card" => shape!("credit-card"),
        "wallet" => shape!("wallet"),
        "receipt" => shape!("receipt"),
        "cart" => shape!("shopping-cart"),
        "store" => shape!("store"),
        "gift" => shape!("gift"),
        "home" => shape!("house"),
        "sun" => shape!("sun"),
        "moon" => shape!("moon"),
        "fire" => shape!("flame"),
        "leaf" => shape!("leaf"),
        "paw" => shape!("paw-print"),
        "coffee" => shape!("coffee"),
        "food" => shape!("utensils"),
        "fitness" => shape!("biceps-flexed"),
        "school" => shape!("graduation-cap"),
        "car" => shape!("car"),
        "plane" => shape!("plane"),
        "map" => shape!("map"),
        "compass" => shape!("compass"),
        _ => shape!("puzzle"),
    })
}

/// The mark of who serves an account's models, by its name in `shared/api-accounts.ts`: the globe for any other.
pub fn provider_icon(name: &str) -> El {
    drawn(match name {
        "anthropic" => shape!("brand-anthropic"),
        "deepseek" => shape!("brand-deepseek"),
        "openrouter" => shape!("brand-openrouter"),
        "bedrock" => shape!("cloud"),
        "ollama" | "lmstudio" => shape!("cpu"),
        _ => shape!("globe"),
    })
}
