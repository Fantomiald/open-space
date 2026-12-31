//! The marks: an agent's logo and its badge, an agent of a pipeline, the chat apps, Snowkite itself.

use super::{SIZE, drawn, shape, sized};
use rune::{Color, El, Icon, el, icon};
use snowkite_core::protocol::MessengerKind;

/// The logos of the catalog's agents, by their id in it.
macro_rules! logos {
    ($($id:literal $file:literal,)*) => {
        fn catalog_logo(id: &str) -> Option<&'static Icon> {
            Some(match id {
                $($id => {
                    static LOGO: Icon = Icon::svg($id, include_str!($file));
                    &LOGO
                })*
                _ => return None,
            })
        }
    };
}

logos! {
    "amp-acp" "../../../../public/agents/amp-acp.svg",
    "auggie" "../../../../public/agents/auggie.svg",
    "autohand" "../../../../public/agents/autohand.svg",
    "bob" "../../../../public/agents/bob.svg",
    "cline" "../../../../public/agents/cline.svg",
    "codebuddy-code" "../../../../public/agents/codebuddy-code.svg",
    "cortex-code" "../../assets/agents/cortex-code.svg",
    "corust-agent" "../../../../public/agents/corust-agent.svg",
    "crow-cli" "../../../../public/agents/crow-cli.svg",
    "cursor" "../../../../public/agents/cursor.svg",
    "deepagents" "../../../../public/agents/deepagents.svg",
    "devin" "../../../../public/agents/devin.svg",
    "dimcode" "../../../../public/agents/dimcode.svg",
    "dirac" "../../assets/agents/dirac.svg",
    "factory-droid" "../../../../public/agents/factory-droid.svg",
    "fast-agent" "../../../../public/agents/fast-agent.svg",
    "gemini" "../../../../public/agents/gemini.svg",
    "github-copilot-cli" "../../../../public/agents/github-copilot-cli.svg",
    "gitlab-duo" "../../../../public/agents/gitlab-duo.svg",
    "glm-acp-agent" "../../../../public/agents/glm-acp-agent.svg",
    "goose" "../../../../public/agents/goose.svg",
    "grok-build" "../../../../public/agents/grok-build.svg",
    "harn" "../../../../public/agents/harn.svg",
    "junie" "../../../../public/agents/junie.svg",
    "kilo" "../../../../public/agents/kilo.svg",
    "kimchi" "../../../../public/agents/kimchi.svg",
    "kiro" "../../../../public/agents/kiro.svg",
    "minimax-code" "../../../../public/agents/minimax-code.svg",
    "minion-code" "../../../../public/agents/minion-code.svg",
    "mistral-vibe" "../../../../public/agents/mistral-vibe.svg",
    "muse-code" "../../../../public/agents/muse-code.svg",
    "nova" "../../../../public/agents/nova.svg",
    "pi-acp" "../../../../public/agents/pi-acp.svg",
    "poolside" "../../../../public/agents/poolside.svg",
    "qoder" "../../../../public/agents/qoder.svg",
    "qwen-code" "../../../../public/agents/qwen-code.svg",
    "sigit" "../../../../public/agents/sigit.svg",
    "stakpak" "../../../../public/agents/stakpak.svg",
    "vtcode" "../../assets/agents/vtcode.svg",
}

/// The logo of another coding app, `size` points, by its id as the server says it.
pub fn app_logo(id: &str, size: f32) -> El {
    macro_rules! logo {
        ($file:literal) => {{
            static LOGO: Icon = Icon::svg($file, include_str!(concat!("../../assets/apps/", $file, ".svg")));
            icon(&LOGO, size).icon_one_color().a11y_hidden()
        }};
    }
    match id {
        "orca" => logo!("orca"),
        "t3code" => logo!("t3code"),
        "vscode" => logo!("vscode"),
        "cursor" => agent_logo("acp-cursor", size),
        _ => sized(super::code(), size),
    }
}

/// Shown for an agent without a mark of its own.
pub(super) const ROBOT: &str = "bot";

/// The mark of an agent's maker, the robot for one that has none. `cli` is its id as the server says it: `claude`,
/// `codex`, `acp-goose`...
pub(super) fn logo(cli: &str) -> &'static Icon {
    let base = snowkite_core::rules::providers::base_of(cli);
    match base.as_str() {
        "claude" => shape!("brand-claude"),
        "codex" => shape!("brand-openai"),
        "gemini" => shape!("brand-gemini"),
        "kimi" => shape!("brand-kimi"),
        "opencode" => shape!("brand-opencode"),
        _ => base.strip_prefix("acp-").and_then(catalog_logo).unwrap_or(shape!("bot")),
    }
}

/// An agent's logo, `size` points: see [`logo`].
pub fn agent_logo(cli: &str, size: f32) -> El {
    let logo = logo(cli);
    // one colour, whatever the file names: the page uses it as a mask
    if logo.name == ROBOT { sized(drawn(logo), size) } else { icon(logo, size).icon_one_color().a11y_hidden() }
}

/// How an agent's badge looks.
#[derive(Clone, Copy)]
pub enum Badge {
    /// in the agent's colour
    Here(Color),
    /// its program is not there: no ground, a dashed `edge`
    Missing { edge: Color, text: Color },
}

/// An agent's logo in a round badge, `size` points across.
pub fn agent_badge(cli: &str, size: f32, look: Badge) -> El {
    let badge = el().size(size, size).center().radius(size / 2.0);
    let (badge, text) = match look {
        Badge::Here(color) => (badge.fill(color.alpha(0.14)).border(1.0, color.alpha(0.24)), color),
        Badge::Missing { edge, text } => (badge.border(1.0, edge).border_dash(3.0, 3.0), text),
    };
    badge.child(agent_logo(cli, SIZE.min(size)).color(text)).a11y_hidden()
}

/// The size of an agent's mark.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum MarkSize {
    Xs,
    Sm,
    #[default]
    Md,
    Lg,
}

impl MarkSize {
    pub fn points(self) -> f32 {
        match self {
            Self::Xs => 16.0,
            Self::Sm => 20.0,
            Self::Md => 28.0,
            Self::Lg => 36.0,
        }
    }
}

/// The icon of what an agent does, by the kind `src/state/agent-mark.ts` finds in its name: the robot for any other.
pub fn kind_icon(kind: &str) -> El {
    match kind {
        "lead" => super::lead(),
        "code" => super::code(),
        "design" => super::palette(),
        "test" => super::test(),
        "review" => super::preview(),
        "deploy" => super::deploy(),
        "merge" => super::merge(),
        "health" => super::activity(),
        "write" => super::pencil(),
        "data" => super::chart(),
        "store" => super::phone(),
        "research" => super::search(),
        "translate" => super::language(),
        "money" => super::cost(),
        "legal" => super::legal(),
        "plan" => super::plan(),
        "grow" => super::trend(),
        _ => super::agent(),
    }
}

/// The mark of an agent of a pipeline or of the crew: `icon` (see [`kind_icon`], the terminal for a script's step) in a
/// tile of its colour. With a `title`, it is a picture of that name, shown under the pointer; without, a decoration.
pub fn agent_mark(icon: El, color: Color, size: MarkSize, title: Option<&str>) -> El {
    let size = size.points();
    let tile = el().size(size, size).center().radius(size * 0.3).fill(color.alpha(0.16)).border(1.0, color.alpha(0.24));
    let tile = tile.child(sized(icon, size * 0.56).color(color));
    match title {
        Some(title) => tile.role("img").label(title).help(title),
        None => tile.a11y_hidden(),
    }
}

/// A chat app Snowkite speaks to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatApp {
    Telegram,
    Slack,
    Discord,
}

impl ChatApp {
    pub fn of(kind: &MessengerKind) -> Self {
        match kind {
            MessengerKind::Discord => Self::Discord,
            MessengerKind::Slack => Self::Slack,
            _ => Self::Telegram,
        }
    }

    /// `--brand-<app>`
    pub fn color(self) -> Color {
        Color::srgb(match self {
            Self::Telegram => 0x26a5e4,
            Self::Slack => 0x4a154b,
            Self::Discord => 0x5865f2,
        })
    }
}

/// A chat app's mark, white in a tile of its colour, `size` points.
pub fn chat_app(app: ChatApp, size: f32) -> El {
    let shape = match app {
        ChatApp::Telegram => shape!("brand-telegram"),
        ChatApp::Slack => shape!("brand-slack"),
        ChatApp::Discord => shape!("brand-discord"),
    };
    let mark = icon(shape, size * 0.76).color(Color::WHITE);
    el().size(size, size).center().radius(6.0).fill(app.color()).child(mark).a11y_hidden()
}

/// Snowkite's own mark, `size` points.
pub fn snowkite(size: f32) -> El {
    drawn(shape!("brand-snowkite")).size(size, size)
}
