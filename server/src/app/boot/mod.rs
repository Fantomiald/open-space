//! Start and stop: what is read and in what order, the three ports, what is printed, the signals.

mod open;

use crate::base::stored_file::make_private;
use std::fs;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, UNIX_EPOCH};

use shared::types::OwnMessage;
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::task::spawn_local;

use crate::app::App;
use crate::app::hub::Started;
use crate::base::config::load_config;
use crate::base::environment::{self, Environment};
use crate::base::launched;
use crate::base::peer;
use crate::claude::process::{find_claude, read_claude_defaults};
use crate::files::guard::attachments::attachments_folder;
use crate::files::guard::paths::real_path;
use crate::files::guard::uploads::uploads_folder;
use crate::files::guard::wallpapers::wallpapers_folder;
use crate::i18n::{set_server_language, st};
use crate::keys::app_port::{self, AppEvent, AppMessage, AppPort, vault_place};
use crate::keys::vault::Cipher;
use crate::mods::mods_folder;
use crate::settings::agents::Agents;
use crate::settings::crew::Crew;
use crate::settings::preferences::Settings;
use crate::settings::sounds::{prepare_sounds, sounds_folder};
use crate::web::http::{Door, Options, Server, mobile_updates::mobile_updates_folder};
use crate::web::security::keeping::{Keeper, Kept, SEALED_FILE, keep_secret};
use crate::web::security::loopback_policy;

const HOST: &str = "127.0.0.1";
const DEV_PORT: u16 = 5174;
/// The whole stop has this long, whatever still runs.
const STOP_WITHIN: Duration = Duration::from_secs(10);

/// Runs the server until a signal or the desktop app stops it. To be called inside a `LocalSet`.
pub async fn serve(args: Vec<String>) -> ExitCode {
    let env = environment::current();
    // before anything is printed or started: stdin and stdout are the app's alone from then on
    let (app_port, news) = match app_port::connect(&env) {
        Ok(Some((port, news))) => (Some(port), Some(news)),
        Ok(None) => (None, None),
        Err(error) => return cannot_start(&error.to_string()),
    };
    // heard from the start: a stop that comes while the sessions are read back ends it there
    let (stop, mut stopped) = unbounded_channel();
    if let Err(error) = hear_signals(stop.clone()) {
        return cannot_start(&error.to_string());
    }
    let dev = args.iter().any(|arg| arg == "--dev");
    let app = match assemble(env, app_port.clone(), dev).await {
        Ok(app) => app,
        Err(error) => return cannot_start(&error.to_string()),
    };
    if let Some(news) = news {
        spawn_local(hear_app(app.clone(), news, stop.clone()));
    }
    let open = args.iter().any(|arg| arg == "--open") && !dev;
    let mut starting = spawn_local(start(app.clone()));
    tokio::select! {
        started = &mut starting => match started {
            Ok(Ok(link)) => {
                if open {
                    let (hub, port) = (app.hub.clone(), app.hub.config().port);
                    spawn_local(async move { open::open_if_alone(hub, || open::open_page(&link, port)).await });
                }
                let _ = stopped.recv().await;
            }
            Ok(Err(code)) => return code,
            Err(error) => return cannot_start(&error.to_string()),
        },
        _ = stopped.recv() => starting.abort(),
    }
    // before all is read nothing was changed, and memory holds only part of what is kept: the files stay as they are
    if app.ready() {
        shutdown(&app).await;
    }
    if let Some(app_port) = app_port {
        app_port.flush().await;
    }
    ExitCode::SUCCESS
}

fn cannot_start(why: &str) -> ExitCode {
    let _ = writeln!(io::stderr(), "{} {why}", st().console.cannot_start);
    ExitCode::FAILURE
}

/// Reads what is kept beside the sessions, and puts the areas together.
async fn assemble(env: Environment, app_port: Option<Rc<AppPort>>, dev: bool) -> io::Result<Rc<App>> {
    let home = std::env::home_dir().map(|home| home.to_string_lossy().into_owned()).unwrap_or_default();
    let mut config = load_config(&env, &home, Path::exists);
    let cipher = app_port.as_deref().filter(|_| vault_place(true, &env).is_some()).map(|port| port as &dyn Cipher);
    let (secret, kept) = keep_secret(&config.data_dir, if app_port.is_some() { Keeper::App(cipher) } else { Keeper::Alone }).await?;
    let ports = [u16::try_from(config.port).unwrap_or(0), DEV_PORT];
    let policy = loopback_policy(if dev { &ports } else { &ports[..1] }, secret);
    let claude = find_claude(&env).await;
    let mut settings = Settings::new(config.data_dir.join("settings.json"), home.clone());
    settings.load();
    set_server_language(settings.preferences.language.as_ref().map_or("fr", |language| language.as_str()));
    // the mods' folder, where sessions run too, by its real path: what a session running there has as its own. As
    // `real_path` writes it, which the paths asked for are compared to: Windows' `canonicalize` gives a `\\?\` one
    let mods = mods_folder(&config.data_dir);
    make_private(&mods)?;
    config.own_roots = vec![real_path(&mods)?];
    let mut crew = Crew::new(config.data_dir.join("crew.json"));
    crew.load();
    let mut agents = Agents::new(config.data_dir.join("agents.json"));
    agents.load()?;
    agents.adopt(crew.legacy_agents())?;
    crew.drop_legacy_agents()?;
    let claude_defaults = read_claude_defaults(Path::new(&home)).await;
    // the compiled UI's version: an open tab reloads itself when it changes
    let build = fs::metadata(dist_folder(&env).join("index.html"))
        .and_then(|page| page.modified())
        .ok()
        .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
        .map_or_else(|| "dev".to_owned(), |since| format!("{:.0}", since.as_secs_f64() * 1000.0));
    let app = App::new(Started { env, home, build, dev, config, settings, crew, agents, claude_defaults, policy, app_port });
    app.hub.apply_settings();
    say_where_the_secret_is(&app, kept);
    if let Some(claude) = claude {
        app.hub.set_claude(claude);
    }
    Ok(app)
}

fn say_where_the_secret_is(app: &App, kept: Kept) {
    let console = &st().console;
    let sealed = app.hub.config().data_dir.join(SEALED_FILE);
    let sealed = sealed.to_string_lossy();
    match kept {
        Kept::Sealed => {}
        Kept::File => app.hub.tell(console.secret_in_file),
        Kept::Apart => app.hub.tell(console.secret_apart),
        Kept::Refused => app.hub.log(console.secret_refused, None),
        Kept::Closed => app.hub.log(&(console.secret_closed)(&sealed), None),
        Kept::ClosedBesideFile => app.hub.log(&(console.secret_closed_beside_file)(&sealed), None),
    }
}

/// The built page: the folder of OFFICE_DIST, else `dist` beside the program, else the repository's.
fn dist_folder(env: &Environment) -> PathBuf {
    if let Some(folder) = env.get("OFFICE_DIST").filter(|folder| !folder.is_empty()) {
        return PathBuf::from(folder);
    }
    let beside = std::env::current_exe().ok().and_then(|program| Some(program.parent()?.join("dist")));
    beside.filter(|folder| folder.is_dir()).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../dist"))
}

/// A port of this computer alone. As Node: one just closed is taken again at once.
fn listen(port: u32) -> io::Result<TcpListener> {
    let port = u16::try_from(port).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
    let socket = TcpSocket::new_v4()?;
    // on Windows the same option would take a port another program listens on
    #[cfg(unix)]
    socket.set_reuseaddr(true)?;
    socket.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))?;
    socket.listen(511)
}

/// Reads the sessions back, opens the ports and says where: the link that lets a browser in. Err: it cannot serve, said
/// already.
async fn start(app: Rc<App>) -> Result<String, ExitCode> {
    let config = app.hub.config();
    // the port is taken first: a second server on the same folder stops here, before it writes anything of the first's
    let main = listen(config.port).map_err(|error| match error.kind() {
        io::ErrorKind::AddrInUse => {
            let _ = writeln!(io::stderr(), "{}", (st().console.port_taken)(config.port.into()));
            ExitCode::FAILURE
        }
        _ => cannot_start(&error.to_string()),
    })?;
    app.hub.before.set(launched::stop_leftovers(&config.data_dir).await);
    launched::begin(&config.data_dir);
    app.start().await.map_err(|error| cannot_start(&error.to_string()))?;

    let server = web_server(&app);
    spawn_local(server.clone().serve(main, Door::Main));
    // a port taken there only leaves the webhooks without their tunnel's door, or the mods' windows empty: it runs on
    match listen(config.hooks_port) {
        Ok(hooks) => {
            app.hub.hooks_port.set(Some(config.hooks_port));
            spawn_local(server.clone().serve(hooks, Door::Hooks));
        }
        Err(error) => app.hub.log(&format!("webhooks port {}", config.hooks_port), Some(&error.to_string())),
    }
    match listen(config.mods_port) {
        Ok(mods) => drop(spawn_local(server.serve(mods, Door::Mods))),
        Err(error) => app.hub.log(&format!("mods port {}", config.mods_port), Some(&error.to_string())),
    }

    let link = announce(&app);
    app.listening();
    let data_dir = config.data_dir.clone();
    let hub = app.hub.clone();
    spawn_local(async move { prepare_sounds(&data_dir, |message| hub.log(message, None)).await });
    Ok(link)
}

fn web_server(app: &Rc<App>) -> Rc<Server> {
    let hub = &app.hub;
    let data_dir = hub.config().data_dir.clone();
    let mut options =
        Options::new(hub.policy.clone(), dist_folder(&hub.env), sounds_folder(&data_dir), attachments_folder(&data_dir), uploads_folder(&data_dir), wallpapers_folder(&data_dir));
    options.dev = hub.dev;
    options.dev_port = DEV_PORT;
    options.mobile_updates_dir = Some(mobile_updates_folder(&data_dir));
    let connections = Rc::downgrade(app);
    options.on_connection = Box::new(move |connection| match connections.upgrade() {
        Some(app) => app.connect(connection),
        None => connection.client.terminate(),
    });
    let logs = hub.clone();
    options.log = Rc::new(move |message, error| logs.log(message, error));
    let settings = hub.clone();
    options.device_permissions = Some(Box::new(move || settings.settings.borrow().preferences.device_permissions.clone()));
    options.devices = app.devices.web();
    options.session_file = app.files.web();
    options.machine_files = app.machines.web();
    options.transcribe = app.messengers.web();
    options.dictation = Some(app.dictation.clone());
    options.mods = app.mods.web();
    options.secrets = app.mcp.web_secrets();
    options.hooks = app.automation.web();
    options.mcp = app.mcp.web();
    options.tools = app.tools.web();
    options.computer = app.computer.web();
    options.simulators = app.simulator.web();
    options.browser = app.browser.web();
    if peer::can_tell() {
        options.of_this_user = Box::new(peer::of_this_user);
    } else {
        hub.log("the account behind a connection cannot be told on this computer: only the keys protect Snowkite from its other accounts", None);
    }
    let stopping = hub.clone();
    options.stopping = Box::new(move || stopping.stopping());
    Server::new(options)
}

/// Prints where it serves, the link that lets a browser in among it, and tells the desktop app. Returns that link.
fn announce(app: &App) -> String {
    let hub = &app.hub;
    let config = hub.config();
    let console = &st().console;
    let port = if hub.dev { u32::from(DEV_PORT) } else { config.port };
    let address = format!("http://{HOST}:{port}");
    let link = format!("{address}/pair?secret={}", hub.policy.borrow().secret.expose());
    let shown = format!("{address}/pair?secret=…");
    let roots = std::env::join_paths(&config.roots).map(|roots| roots.to_string_lossy().into_owned()).unwrap_or_default();
    let claude = match hub.claude() {
        Some(claude) => format!("  Claude Code {} ({})", claude.binary.version, claude.binary.path),
        None => {
            let agents: Vec<String> = app.accounts.agents_ready().iter().map(|cli| crate::agents::specs::labels::agent_label(cli.as_str())).collect();
            match agents.is_empty() {
                true => console.claude_missing.to_owned(),
                false => (console.claude_missing_agents)(&agents.join(", ")),
            }
        }
    };
    let lines = [
        String::new(),
        "  Snowkite".to_owned(),
        format!("  ->  {address}{}", if hub.dev { console.dev_bridge } else { console.bookmark }),
        // under the app the link goes to it on their channel: what is printed ends in server.log, which holds no secret
        (console.pair)(if hub.app_port.is_some() { &shown } else { &link }),
        (console.folders)(&roots),
        (console.data)(&config.data_dir.to_string_lossy()),
        claude,
        console.stop_hint.to_owned(),
        String::new(),
    ];
    // nobody may be reading: the server runs on
    let _ = writeln!(io::stdout(), "{}", lines.join("\n"));
    if let Some(app_port) = &hub.app_port {
        app_port.post(AppMessage::Ready { link: link.clone().into() });
    }
    link
}

/// What the desktop app says: a new version of itself, or that the server must stop.
async fn hear_app(app: Rc<App>, mut news: UnboundedReceiver<AppEvent>, stop: UnboundedSender<()>) {
    while let Some(event) = news.recv().await {
        match event {
            AppEvent::Update(update) => {
                *app.hub.app_update.borrow_mut() = Some(update.clone());
                app.hub.broadcast(OwnMessage::AppUpdate { update });
            }
            AppEvent::Stop => {
                let _ = stop.send(());
            }
        }
    }
}

/// Says so on `stop` each time a signal asks the server to end. Heard from this call on.
fn hear_signals(stop: UnboundedSender<()>) -> io::Result<()> {
    #[cfg(unix)]
    let signals = {
        use tokio::signal::unix::{SignalKind, signal};
        [signal(SignalKind::interrupt())?, signal(SignalKind::terminate())?, signal(SignalKind::hangup())?]
    };
    // Windows: Ctrl+C and a console closed, as Node's SIGINT and SIGHUP; the app asks through its channel
    #[cfg(windows)]
    let (mut interrupt, mut close) = (tokio::signal::windows::ctrl_c()?, tokio::signal::windows::ctrl_close()?);
    #[cfg(unix)]
    for mut signal in signals {
        let stop = stop.clone();
        spawn_local(async move {
            while signal.recv().await.is_some() {
                let _ = stop.send(());
            }
        });
    }
    #[cfg(windows)]
    spawn_local(async move {
        loop {
            tokio::select! {
                Some(()) = interrupt.recv() => {}
                Some(()) = close.recv() => {}
                else => return,
            }
            let _ = stop.send(());
        }
    });
    Ok(())
}

/// The ordered stop: no new message, then each area, the sessions saved last. Past 10 s the program ends where it is.
async fn shutdown(app: &App) {
    app.hub.stop();
    // a thread of its own: it ends the program even if the server's one is stuck
    std::thread::spawn(|| {
        std::thread::sleep(STOP_WITHIN);
        std::process::exit(1);
    });
    app.shutdown().await;
    launched::end();
}
