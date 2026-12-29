use super::*;
use crate::files::guard::paths::tests::{link, put, temporary};
use crate::keys::vault::tests::{entry, secret};
use shared::accounts::secrets::{MAX_SECRET_LENGTH, parse_env_block};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;

type Answer<'a> = Box<dyn Fn(&SecretStore, &[String], &KeysCard) + 'a>;

/// A stand-in for Snowkite: the store, a user who plays `answer` on every box (none: refuses), and a browser that records
/// cookies, logins and what is typed.
pub(crate) struct Fake<'a> {
    store: &'a SecretStore,
    answer: Option<Answer<'a>>,
    roots: Vec<PathBuf>,
    unattended: bool,
    allows: Option<bool>,
    commands: RefCell<Vec<(String, String, Vec<String>)>>,
    /// what the browser says instead of doing it
    refusal: Option<String>,
    asked: RefCell<Vec<(Vec<String>, KeysCard)>>,
    whys: RefCell<Vec<String>>,
    cookies: RefCell<Vec<(String, String, String, bool)>>,
    logins: RefCell<Vec<(String, String, String)>>,
    typed: RefCell<Vec<(String, String, bool, bool)>>,
}

impl<'a> Fake<'a> {
    pub(crate) fn new(store: &'a SecretStore) -> Self {
        Self {
            store,
            answer: None,
            roots: vec![],
            unattended: false,
            allows: None,
            commands: RefCell::default(),
            refusal: None,
            asked: RefCell::default(),
            whys: RefCell::default(),
            cookies: RefCell::default(),
            logins: RefCell::default(),
            typed: RefCell::default(),
        }
    }

    pub(crate) fn answering(mut self, answer: impl Fn(&SecretStore, &[String], &KeysCard) + 'a) -> Self {
        self.answer = Some(Box::new(answer));
        self
    }

    /// The user pastes these values for the names asked.
    fn giving(self, session: &'static str, values: &'static [(&'static str, &'static str)]) -> Self {
        self.answering(move |store, names, _| {
            let entries: Vec<SecretEntry> = names.iter().filter_map(|name| values.iter().find(|(given, _)| given == name).map(|(name, value)| entry(name, value))).collect();
            store.set(session, &entries);
        })
    }

    fn roots(mut self, root: &Path) -> Self {
        self.roots = vec![root.to_owned()];
        self
    }

    fn refusing(mut self, why: &str) -> Self {
        self.refusal = Some(why.to_owned());
        self
    }

    pub(crate) fn unattended(mut self) -> Self {
        self.unattended = true;
        self
    }

    pub(crate) fn attended(mut self) -> Self {
        self.unattended = false;
        self
    }

    #[cfg(unix)]
    pub(super) fn sandboxed(mut self, allows: bool) -> Self {
        self.allows = Some(allows);
        self
    }

    #[cfg(unix)]
    pub(super) fn commands(&self) -> Vec<(String, String, Vec<String>)> {
        self.commands.borrow().clone()
    }

    pub(crate) fn asked(&self) -> Vec<(Vec<String>, KeysCard)> {
        self.asked.borrow().clone()
    }

    fn done<T: 'static>(&self, value: T) -> LocalBoxFuture<'static, Result<T, String>> {
        let refusal = self.refusal.clone();
        Box::pin(async move { refusal.map_or(Ok(value), Err) })
    }
}

impl SecretsDeps for Fake<'_> {
    fn roots(&self) -> Vec<PathBuf> {
        self.roots.clone()
    }

    fn ask<'a>(&'a self, _session_id: &'a str, names: Vec<String>, why: &'a str, card: KeysCard) -> LocalBoxFuture<'a, Result<bool, String>> {
        self.whys.borrow_mut().push(why.to_owned());
        if let Some(answer) = &self.answer {
            self.asked.borrow_mut().push((names.clone(), card.clone()));
            answer(self.store, &names, &card);
        }
        self.done(self.answer.is_some())
    }

    fn unattended(&self, _session_id: &str) -> bool {
        self.unattended
    }

    fn sandboxed(&self, _session_id: &str) -> bool {
        self.allows.is_some()
    }

    fn allow_command<'a>(&'a self, _session_id: &'a str, command: String, cwd: &'a str, names: &'a [String]) -> LocalBoxFuture<'a, Result<bool, String>> {
        self.commands.borrow_mut().push((command, cwd.to_owned(), names.to_vec()));
        Box::pin(async { Ok(self.allows == Some(true)) })
    }

    fn clean_environment(&self, _session_id: &str) -> Environment {
        Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned())])
    }

    fn set_cookie(&self, _session_id: &str, cookie: Cookie, shared: bool) -> LocalBoxFuture<'_, Result<(), String>> {
        if self.refusal.is_none() {
            self.cookies.borrow_mut().push((cookie.name, cookie.value.expose().to_owned(), cookie.url, shared));
        }
        self.done(())
    }

    fn sign_in(&self, _session_id: &str, login: Login) -> LocalBoxFuture<'_, Result<(), String>> {
        if self.refusal.is_none() {
            self.logins.borrow_mut().push((login.url, login.username.expose().to_owned(), login.password.expose().to_owned()));
        }
        self.done(())
    }

    fn type_value(&self, _session_id: &str, input: TypeInput) -> LocalBoxFuture<'_, Result<String, String>> {
        if self.refusal.is_none() {
            self.typed.borrow_mut().push((input.value.expose().to_owned(), input.url, input.shared, input.any_field));
        }
        self.done("https://example.org/form".to_owned())
    }
}

/// A store with a vault, and sessions placed where each test says (named after the session when it gives no name).
pub(crate) fn store_with<const N: usize>(vault: Option<&Rc<Vault>>, places: [(&str, KeyPlace); N], accounts: &[AccountKey]) -> SecretStore {
    let places: HashMap<String, KeyPlace> =
        places.into_iter().map(|(id, place)| (id.to_owned(), if place.name.is_empty() { KeyPlace { name: id.to_owned(), ..place } } else { place })).collect();
    let accounts = accounts.to_vec();
    let options = StoreOptions { vault: vault.cloned(), place: Box::new(move |id| places.get(id).cloned()), accounts: Box::new(move || accounts.clone()) };
    SecretStore::new(Box::new(|_| {}), Box::new(|| 0), options)
}

pub(crate) fn text(reply: &SecretsReply) -> String {
    reply.text.expose().to_owned()
}

/// A store without vault, its clock and the sessions it told of a change.
type Changed = Rc<RefCell<Vec<String>>>;

fn plain() -> (SecretStore, Rc<Cell<i64>>, Changed) {
    let (now, changed) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let (clock, heard) = (now.clone(), changed.clone());
    let store = SecretStore::new(Box::new(move |id| heard.borrow_mut().push(id.to_owned())), Box::new(move || clock.get()), StoreOptions::default());
    (store, now, changed)
}

fn value(store: &SecretStore, session: &str, name: &str) -> Option<String> {
    store.get(session, name, false).map(|value| value.expose().to_owned())
}

fn form(fields: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new()).extend_pairs(fields).finish()
}

async fn answer(deps: &Fake<'_>, session: &str, action: &str, fields: &[(&str, &str)]) -> SecretsReply {
    answer_secrets(deps.store, deps, session, action, &form(fields)).await
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

fn path_text(path: &Path) -> &str {
    path.to_str().unwrap()
}

mod the_keys_given_to_a_session {
    use super::*;

    /// keeps them by session, gives back their names only, and forgets them
    #[test]
    fn keeps_them_by_session() {
        let (store, _, changed) = plain();
        let given = [entry("TOKEN", "one"), entry("bad name", "x"), entry("EMPTY", ""), entry("TOKEN", "two")];
        assert_eq!(store.set("a", &given), ["TOKEN"]);
        assert_eq!(value(&store, "a", "TOKEN").as_deref(), Some("two"), "the later one wins");
        assert_eq!(value(&store, "b", "TOKEN"), None, "another session has none");
        store.set("a", &[entry("API_KEY", "k")]);
        assert_eq!(store.names("a"), ["API_KEY", "TOKEN"]);
        store.drop_keys("a", Some("TOKEN"));
        assert_eq!(store.names("a"), ["API_KEY"]);
        store.drop_keys("a", None);
        assert!(store.names("a").is_empty());
        store.drop_keys("a", None);
        store.drop_keys("a", Some("TOKEN"));
        assert_eq!(*changed.borrow(), ["a", "a", "a", "a"]);
    }

    /// forgets them after their time
    #[test]
    fn forgets_them_after_their_time() {
        let (store, now, changed) = plain();
        store.set("a", &[entry("TOKEN", "one")]);
        now.set(SECRET_TTL_MS as i64);
        assert_eq!(value(&store, "a", "TOKEN"), None);
        assert!(store.names("a").is_empty());
        store.sweep();
        assert_eq!(*changed.borrow(), ["a", "a"], "the page is told when they go");
    }

    #[test]
    fn keeps_no_more_keys_nor_longer_values_than_the_limits() {
        let (store, _, _) = plain();
        let long = "é".repeat(MAX_SECRET_LENGTH);
        assert_eq!(store.set("a", &[entry("LONG", &long), entry("LONGER", &format!("{long}é"))]), ["LONG"]);
        for index in 1..MAX_SECRETS {
            store.set("a", &[entry(&format!("K{index}"), "v")]);
        }
        assert!(store.set("a", &[entry("ONE_MORE", "v")]).is_empty());
        assert_eq!(store.set("a", &[entry("K1", "w")]), ["K1"]);
        assert_eq!(store.values().len(), MAX_SECRETS);
    }

    /// reads a pasted .env block, and nothing else as one
    #[test]
    fn reads_a_pasted_env_block() {
        let read = |text: &str| parse_env_block(text).map(|entries| entries.iter().map(|entry| format!("{}={}", entry.name, entry.value.expose())).collect::<Vec<_>>());
        assert_eq!(read("# keys\nexport A=1\nB = \"two words\"\n\nC='x=y'"), Some(names(&["A=1", "B=two words", "C=x=y"])));
        assert_eq!(read("sk-abc123"), None, "a lone value");
        assert_eq!(read("A=1\nnot a line"), None);
    }
}

// not carried: accepts keys from the page, with valid names only
// because: checking what a page sends is web/messages/, to be carried there

mod a_key_written_into_a_env_file {
    use super::*;

    /// replaces its line where it is, keeps export, or adds it at the end
    #[test]
    fn replaces_its_line_where_it_is() {
        for (before, after) in [("A=1\nTOKEN=old\nB=2\n", "A=1\nTOKEN=new\nB=2\n"), ("export TOKEN=old", "export TOKEN=new"), ("A=1", "A=1\nTOKEN=new\n")] {
            assert_eq!(with_env_line(before, "TOKEN", "new").unwrap(), after);
        }
        assert_eq!(with_env_line("MY_TOKEN=keep\n", "TOKEN", "new").unwrap(), "MY_TOKEN=keep\nTOKEN=new\n", "another name ending the same is left alone");
        assert_eq!(env_value("sk-abc_1.2"), "sk-abc_1.2");
        assert_eq!(env_value("a b\"c\\"), "\"a b\\\"c\\\\\"");
    }

    // every expected value here was written by node 24
    #[test]
    fn writes_what_node_writes_around_odd_line_ends() {
        let said = "TOKEN=\"$1 $& new\"";
        for (before, after) in [
            ("A=1\r\nTOKEN=old\r\nB=2\r\n", format!("A=1\r\n{said}\r\nB=2\r\n")),
            ("\u{feff}TOKEN=old", format!("\u{feff}{said}")),
            ("A=1\u{2028}TOKEN=old\u{2028}B=2", format!("A=1\u{2028}{said}\u{2028}B=2")),
            ("\n\n  TOKEN =old", format!("\n\n  {said}")),
            ("TOKEN\n=old", said.to_owned()),
            ("x\rexport\tTOKEN=a\rb", format!("x\rexport\t{said}\rb")),
            ("TOKEN=1\nTOKEN=2", format!("{said}\nTOKEN=2")),
            ("", format!("{said}\n")),
        ] {
            assert_eq!(with_env_line(before, "TOKEN", "$1 $& new").unwrap(), after, "{before:?}");
        }
        for (value, written) in [("a\nb", "\"a\\nb\""), ("é", "\"é\""), ("a\rb", "\"a\rb\""), ("a=b", "\"a=b\""), ("", "")] {
            assert_eq!(env_value(value), written, "{value:?}");
        }
    }

    /// stays inside the folders sessions work in
    #[test]
    fn stays_inside_the_folders_sessions_work_in() {
        let (_folder, base) = temporary();
        let (root, app, elsewhere) = (base.join("projects"), base.join("projects/app"), base.join("elsewhere"));
        fs::create_dir_all(&app).unwrap();
        put(elsewhere.join(".env"), "");
        link(elsewhere.join(".env"), app.join(".env.link"));
        let roots = [root];
        let at = |file: &str| env_file_at(path_text(&app), file, &roots);
        assert_eq!(at(".env"), Some(app.join(".env")));
        assert_eq!(at("../../elsewhere/.env"), None);
        assert_eq!(at(".env.link"), None, "a link out");
        assert_eq!(at("missing/.env"), None, "its folder must exist");
        assert_eq!(at(""), None);
        assert_eq!(at(".env\0"), None);
        assert_eq!(env_file_at("app", ".env", &roots), None);
        fs::create_dir(app.join("folder")).unwrap();
        assert_eq!(at("folder"), None);
    }

    #[test]
    fn replaces_its_line_in_a_large_file() {
        let (_folder, base) = temporary();
        let file = base.join(".env");
        // many lines above the key, then one very long line: neither may make the line go unseen
        for above in ["A=1\n".repeat(300_000), format!("LONG={}\n", "x".repeat(3_000_000))] {
            fs::write(&file, format!("{above}TOKEN=old\nB=2\n")).unwrap();
            write_env_file(&file, "TOKEN", &secret("new")).unwrap();
            let written = fs::read_to_string(&file).unwrap();
            assert!(written == format!("{above}TOKEN=new\nB=2\n"), "ends with {:?}", &written[written.len() - 40..]);
        }
    }

    #[test]
    fn never_writes_through_a_link_to_nothing() {
        let (_folder, base) = temporary();
        let (root, outside) = (base.join("root"), base.join("outside"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        link(outside.join("not-yet"), root.join(".env"));
        assert_eq!(env_file_at(path_text(&root), ".env", std::slice::from_ref(&root)), None);
        #[cfg(unix)]
        {
            // a link put there after the file was found
            assert!(write_env_file(&root.join(".env"), "TOKEN", &secret("tok-123456")).is_err());
            assert!(!outside.join("not-yet").exists());
        }
    }
}

mod what_os_secret_asks_for {
    use super::*;

    /// asks with the whole reason, however long
    #[tokio::test]
    async fn asks_with_the_whole_reason() {
        let (store, _, _) = plain();
        let why = format!("{}end", "because ".repeat(200));
        let fake = Fake::new(&store);
        answer(&fake, "s", "ask", &[("names", "NEW"), ("why", &why)]).await;
        assert_eq!(*fake.whys.borrow(), [why]);
    }

    /// asks the user only for the keys missing, and says when they refuse
    #[tokio::test]
    async fn asks_only_for_the_keys_missing() {
        let (store, _, _) = plain();
        store.set("s", &[entry("HELD", "h")]);
        let fake = Fake::new(&store).giving("s", &[("NEW", "n")]);
        let reply = answer(&fake, "s", "ask", &[("names", " HELD\u{feff},NEW NEW")]).await;
        assert_eq!(reply.status, 200);
        assert_eq!(fake.asked().iter().map(|(names, _)| names.clone()).collect::<Vec<_>>(), [names(&["NEW"])]);
        assert_eq!(text(&reply), "Ready: HELD (pasted), NEW (pasted). Other keys given: none.");
        let refused = answer(&Fake::new(&store), "s", "ask", &[("names", "OTHER")]).await;
        assert_eq!((refused.status, text(&refused).as_str()), (409, "The user did not give the keys."));
        for refused in ["not-a-name", ""] {
            assert_eq!(answer(&fake, "s", "ask", &[("names", refused)]).await.status, 400);
        }
        let busy = Fake::new(&store).answering(|_, _, _| {}).refusing("This session already has a box open.");
        let reply = answer(&busy, "s", "ask", &[("names", "OTHER")]).await;
        assert_eq!((reply.status, text(&reply).as_str()), (409, "This session already has a box open."));
    }

    /// writes, sets as a cookie and forgets a key, never telling its value
    #[tokio::test]
    async fn writes_sets_and_forgets_a_key() {
        let (_folder, base) = temporary();
        let (store, _, _) = plain();
        store.set("s", &[entry("TOKEN", "tok-123456")]);
        let fake = Fake::new(&store).roots(&base);
        let env = answer(&fake, "s", "env", &[("name", "TOKEN"), ("cwd", path_text(&base)), ("file", ".env.local"), ("as", "APP_TOKEN")]).await;
        assert_eq!(env.status, 200, "{}", text(&env));
        assert!(!text(&env).contains("tok-123456"));
        assert_eq!(fs::read_to_string(base.join(".env.local")).unwrap(), "APP_TOKEN=tok-123456\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(base.join(".env.local")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let cookie = answer(&fake, "s", "cookie", &[("name", "TOKEN"), ("url", "https://example.com"), ("as", "sid")]).await;
        assert_eq!((cookie.status, text(&cookie).as_str()), (200, "Cookie sid set for https://example.com in your browser."));
        assert_eq!(*fake.cookies.borrow(), [("sid".to_owned(), "tok-123456".to_owned(), "https://example.com".to_owned(), false)]);
        for url in ["file:///etc", "https://", "HTTPS://example.com", ""] {
            assert_eq!(answer(&fake, "s", "cookie", &[("name", "TOKEN"), ("url", url)]).await.status, 400, "{url}");
        }
        assert_eq!(text(&answer(&fake, "s", "list", &[]).await), "TOKEN");
        assert_eq!(answer(&fake, "s", "value", &[("name", "TOKEN")]).await.status, 404, "no way to read it back");
        assert_eq!(answer(&fake, "s", "forget", &[("name", "TOKEN")]).await.status, 200);
        let missing = answer(&fake, "s", "env", &[("name", "TOKEN"), ("cwd", path_text(&base))]).await;
        assert_eq!((missing.status, text(&missing).as_str()), (404, "No key named TOKEN: ask the user for it with `os-secret ask TOKEN`."));
        for action in ["value", "cookie", "forget"] {
            assert_eq!(answer(&fake, "s", action, &[("name", "TOKEN")]).await.status, 404, "{action}");
        }
        assert_eq!(answer(&fake, "s", "other", &[]).await.status, 404);
        assert_eq!(text(&answer(&fake, "s", "list", &[]).await), "No key yet.");
    }

    #[tokio::test]
    async fn refuses_an_env_file_it_cannot_take() {
        let (_folder, base) = temporary();
        let (store, _, _) = plain();
        store.set("s", &[entry("TOKEN", "tok-123456")]);
        let fake = Fake::new(&store).roots(&base);
        let bad = answer(&fake, "s", "env", &[("name", "TOKEN"), ("cwd", path_text(&base)), ("as", "a b")]).await;
        assert_eq!((bad.status, text(&bad).as_str()), (400, "a b is not a valid variable name."));
        let outside = answer(&fake, "s", "env", &[("name", "TOKEN"), ("cwd", path_text(&base)), ("file", "../x/.env")]).await;
        assert_eq!(outside.status, 400);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            put(base.join("closed/.env"), "A=1\n");
            fs::set_permissions(base.join("closed/.env"), fs::Permissions::from_mode(0o000)).unwrap();
            // root reads it all the same
            if fs::read(base.join("closed/.env")).is_err() {
                let unreadable = answer(&fake, "s", "env", &[("name", "TOKEN"), ("cwd", path_text(&base)), ("file", "closed/.env")]).await;
                assert_eq!(unreadable.status, 500);
                assert!(!text(&unreadable).contains("tok-123456"), "{}", text(&unreadable));
            }
        }
    }

    #[tokio::test]
    async fn refuses_a_file_named_like_an_option_that_git_does_not_ignore() {
        let (_folder, base) = temporary();
        std::process::Command::new("git").arg("-C").arg(&base).args(["init", "-q"]).status().unwrap();
        for name in ["--no-index", "--stdin", "-q", ".env"] {
            assert_eq!(git_ignores(base.join(name)).await, Some(false), "{name}");
        }
        put(base.join(".gitignore"), ".env\n");
        assert_eq!(git_ignores(base.join(".env")).await, Some(true));
        let (_outside, loose) = temporary();
        assert_eq!(git_ignores(loose.join(".env")).await, None);
    }

    #[tokio::test]
    async fn hides_the_keys_in_the_texts_of_the_browser_without_giving_them() {
        let (store, now, _) = plain();
        let fake = Fake::new(&store);
        let hide = async |session: &str, texts: &[&str]| text(&answer_secrets(&store, &fake, session, "hide", &json::stringify(&texts)).await);
        assert_eq!(hide("s", &["tok-123456"]).await, "null", "no key: nothing to hide");
        store.set("s", &[entry("TOKEN", "tok-123456"), entry("LONGER", "tok-123456-long"), entry("GREETING", "say \"hi\""), entry("PIN", "abc")]);
        let hidden = hide("s", &["a tok-123456, tok-123456-long", "abc", "say \\\"hi\\\""]).await;
        assert_eq!(hidden, r#"["a <secret>TOKEN</secret>, <secret>LONGER</secret>","abc","<secret>GREETING</secret>"]"#);
        assert_eq!(hide("other", &["tok-123456"]).await, "null");
        assert_eq!(answer_secrets(&store, &fake, "s", "hide", "tok-123456").await.status, 400);
        store.drop_keys("s", None);
        assert_eq!(hide("s", &["tok-123456"]).await, r#"["<secret>TOKEN</secret>"]"#, "a page may still show it");
        now.set(SECRET_TTL_MS as i64);
        store.sweep();
        assert_eq!(hide("s", &[]).await, "null", "nothing is kept past a key's time");
        store.set("s", &[entry("TOKEN", "tok-123456")]);
        hide("s", &[]).await;
        store.let_go("s");
        assert_eq!(hide("s", &["tok-123456"]).await, "null");
    }
}

mod os_secret_in_the_browser {
    use super::*;

    fn login(value: &str, user: Option<&str>) -> Option<(String, String)> {
        login_of(value, user).map(|(username, password)| (username.expose().to_owned(), password.expose().to_owned()))
    }

    fn pair(username: &str, password: &str) -> Option<(String, String)> {
        Some((username.to_owned(), password.to_owned()))
    }

    /// reads a login as user:password, or as the password alone with a user
    #[test]
    fn reads_a_login() {
        assert_eq!(login("qa:p@ss:w/rd", None), pair("qa", "p@ss:w/rd"));
        assert_eq!(login("dev:", None), pair("dev", ""));
        assert_eq!(login("p@ss:w/rd", Some("qa")), pair("qa", "p@ss:w/rd"));
        assert_eq!(login("no-colon", None), None);
        assert_eq!(login("pw", Some("a:b")), None);
    }

    /// signs a browser in to a site, never telling the login
    #[tokio::test]
    async fn signs_a_browser_in() {
        let (store, _, _) = plain();
        store.set("s", &[entry("STAGING_LOGIN", "qa:pw-123456"), entry("STAGING_PASSWORD", "pw:123456"), entry("TOKEN", "tok-123456")]);
        let fake = Fake::new(&store);
        let auth = async |fields: &[(&str, &str)]| answer(&fake, "s", "auth", fields).await;
        let signed = auth(&[("name", "STAGING_LOGIN"), ("url", "https://staging.example.org/en")]).await;
        assert_eq!(signed.status, 200);
        assert_eq!(text(&signed), "Signed in to https://staging.example.org in your browser: its pages send the login by themselves until that browser closes.");
        assert_eq!(auth(&[("name", "STAGING_PASSWORD"), ("url", "https://staging.example.org"), ("user", "qa")]).await.status, 200);
        let sent = |url: &str, password: &str| (url.to_owned(), "qa".to_owned(), password.to_owned());
        assert_eq!(*fake.logins.borrow(), [sent("https://staging.example.org/en", "pw-123456"), sent("https://staging.example.org", "pw:123456")]);
        // Chrome keeps a login until it closes: in the shared browser, it would stay after the session
        let shared = auth(&[("name", "STAGING_LOGIN"), ("url", "https://staging.example.org"), ("shared", "1")]).await;
        assert_eq!(shared.status, 400);
        assert!(text(&shared).contains("your own browser only"));
        assert_eq!(auth(&[("name", "TOKEN"), ("url", "https://staging.example.org")]).await.status, 400);
        let colon = auth(&[("name", "TOKEN"), ("url", "https://staging.example.org"), ("user", "a:b")]).await;
        assert_eq!((colon.status, text(&colon).as_str()), (400, "A user name has no colon."));
        assert_eq!(auth(&[("name", "STAGING_LOGIN"), ("url", "file:///etc")]).await.status, 400);
        assert_eq!(auth(&[("name", "MISSING"), ("url", "https://staging.example.org")]).await.status, 404);
        let refusing = Fake::new(&store).refusing("the site refused this user and password");
        let refused = answer(&refusing, "s", "auth", &[("name", "STAGING_LOGIN"), ("url", "https://staging.example.org")]).await;
        assert_eq!(refused.status, 409);
        assert_eq!(text(&refused), "Cannot sign in: the site refused this user and password");
        assert_eq!(fake.logins.borrow().len(), 2);
    }

    /// types a key into a tab, telling the tab and never the key
    #[tokio::test]
    async fn types_a_key_into_a_tab() {
        let (store, _, _) = plain();
        store.set("s", &[entry("API_KEY", "ak-123456")]);
        let fake = Fake::new(&store);
        let typing = async |fields: &[(&str, &str)]| answer(&fake, "s", "type", fields).await;
        let done = typing(&[("name", "API_KEY"), ("url", "https://example.org/"), ("shared", "1")]).await;
        assert_eq!(done.status, 200);
        assert_eq!(text(&done), "API_KEY typed into the field that has focus in https://example.org/form.");
        assert_eq!(typing(&[("name", "API_KEY"), ("any", "1")]).await.status, 200);
        let sent = |url: &str, shared, any| ("ak-123456".to_owned(), url.to_owned(), shared, any);
        assert_eq!(*fake.typed.borrow(), [sent("https://example.org/", true, false), sent("", false, true)]);
        assert_eq!(typing(&[("name", "API_KEY"), ("url", "javascript:alert(1)")]).await.status, 400);
        assert_eq!(typing(&[("name", "MISSING")]).await.status, 404);
        let unfocused = Fake::new(&store).refusing("no field to type in has focus in https://example.org/form: click in it first");
        let refused = answer(&unfocused, "s", "type", &[("name", "API_KEY")]).await;
        assert_eq!(refused.status, 409);
        assert!(text(&refused).contains("no field to type in has focus") && !text(&refused).contains("ak-123456"));
    }
}

/// No key in a Debug print nor in an error, whatever the browser says back.
#[tokio::test]
async fn says_no_value_in_a_debug_print_nor_an_error() {
    let (store, _, _) = plain();
    store.set("s", &[entry("TOKEN", "tok-123456"), entry("LOGIN", "qa-user-1:pw-654321")]);
    let fake = Fake::new(&store);
    let mut said = String::new();
    for (action, name) in [("value", "TOKEN"), ("list", ""), ("env", "TOKEN"), ("forget", "NONE")] {
        said += &format!("{:?}", answer(&fake, "s", action, &[("name", name)]).await);
    }
    // a browser that echoes what it was given
    let echoes = [
        ("cookie", "TOKEN", "cannot take tok-123456"),
        ("type", "TOKEN", "no field for tok-123456"),
        ("cookie", "LOGIN", "bad qa-user-1:pw-654321"),
        ("auth", "LOGIN", "cannot take qa-user-1:pw-654321, user qa-user-1, password pw-654321"),
    ];
    for (action, name, echo) in echoes {
        let echoing = Fake::new(&store).refusing(echo);
        let reply = answer(&echoing, "s", action, &[("name", name), ("url", "https://example.org")]).await;
        assert_eq!(reply.status, 409);
        said += &text(&reply);
    }
    said += &format!("{:?}", Cookie { name: "sid".to_owned(), value: secret("tok-123456"), url: String::new() });
    said += &format!("{:?}", Login { url: String::new(), username: secret("qa-user-1"), password: secret("pw-654321") });
    said += &format!("{:?}", TypeInput { value: secret("tok-123456"), url: String::new(), shared: false, any_field: false });
    said += &format!("{:?}", store.give("s", &[entry("MORE", "tok-123456")], &KeyConsent::default()));
    said += &format!("{:?}", entry("TOKEN", "tok-123456"));
    for value in ["tok-123456", "pw-654321", "qa-user-1"] {
        // the login's answer names the key, never what it holds
        assert!(!said.contains(value), "{value} in {said}");
    }
}

/// The script is bash: macOS, Linux, and Git Bash under Windows, where these cannot run.
#[cfg(unix)]
mod the_os_secret_command {
    use super::*;
    use http_body_util::{BodyExt, Full};
    use hyper::body::{Bytes, Incoming};
    use hyper::service::service_fn;
    use hyper_util::rt::TokioIo;
    use tokio::net::TcpListener;
    use tokio::task::{LocalSet, spawn_local};

    /// What the browser was asked: cookies, logins, typing.
    #[derive(Default)]
    struct Calls {
        cookies: Vec<(String, String, String, bool)>,
        logins: Vec<(String, String, String)>,
        typed: Vec<(String, String, bool, bool)>,
    }

    /// The store behind a server on a port of its own, and the script installed.
    struct Office {
        store: Rc<SecretStore>,
        url: String,
        bin: PathBuf,
        base: PathBuf,
        _folder: tempfile::TempDir,
        calls: Rc<RefCell<Calls>>,
    }

    async fn office() -> Office {
        let (folder, base) = temporary();
        let store = Rc::new(plain().0);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://127.0.0.1:{}/secrets/s/key", listener.local_addr().unwrap().port());
        let calls: Rc<RefCell<Calls>> = Rc::default();
        let (served, root, recorded) = (store.clone(), base.clone(), calls.clone());
        spawn_local(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let (store, root, recorded) = (served.clone(), root.clone(), recorded.clone());
                spawn_local(async move {
                    let service = service_fn(move |request: hyper::Request<Incoming>| {
                        let (store, root, recorded) = (store.clone(), root.clone(), recorded.clone());
                        async move {
                            let action = request.uri().path().rsplit('/').next().unwrap_or_default().to_owned();
                            let body = String::from_utf8(request.into_body().collect().await?.to_bytes().to_vec()).unwrap();
                            let fake = Fake::new(&store).giving("s", &[("GEMINI_KEY", "gm-secret-value")]).roots(&root);
                            let reply = answer_secrets(&store, &fake, "s", &action, &body).await;
                            let mut calls = recorded.borrow_mut();
                            calls.cookies.append(&mut fake.cookies.borrow_mut());
                            calls.logins.append(&mut fake.logins.borrow_mut());
                            calls.typed.append(&mut fake.typed.borrow_mut());
                            Ok::<_, hyper::Error>(hyper::Response::builder().status(reply.status).body(Full::new(Bytes::from(reply.text.expose().to_owned()))).unwrap())
                        }
                    });
                    let _ = hyper::server::conn::http1::Builder::new().serve_connection(TokioIo::new(stream), service).await;
                });
            }
        });
        let bin = install_script(&base.join("office"), Path::new("/nowhere/snowkite-server")).unwrap().join("os-secret");
        Office { store, url, bin, base, _folder: folder, calls }
    }

    impl Office {
        async fn run_in(&self, args: &[&str], cwd: &Path) -> (i32, String, String) {
            // handed to bash: run directly, a script just written is now and then "Text file busy" on Linux
            let mut command = tokio::process::Command::new("bash");
            command.arg(&self.bin).args(args).current_dir(cwd).env_clear().env("PATH", std::env::var_os("PATH").unwrap()).env("OPEN_SPACE_SECRETS", &self.url);
            let done = command.output().await.unwrap();
            (done.status.code().unwrap(), String::from_utf8_lossy(&done.stdout).into_owned(), String::from_utf8_lossy(&done.stderr).into_owned())
        }

        async fn run(&self, args: &[&str]) -> (i32, String, String) {
            self.run_in(args, &self.base).await
        }
    }

    async fn local<F: Future>(test: F) -> F::Output {
        LocalSet::new().run_until(test).await
    }

    /// asks, lists, and writes a key into a .env file of the folder it runs in
    #[tokio::test]
    async fn asks_lists_and_writes() {
        local(async {
            let office = office().await;
            let (code, out, err) = office.run(&["ask", "GEMINI_KEY", "--why", "the Gemini API"]).await;
            assert_eq!(code, 0, "{err}");
            assert!(out.contains("Ready: GEMINI_KEY"), "{out}");
            assert_eq!(office.run(&["list"]).await.1.trim(), "GEMINI_KEY");
            let web = office.base.join("web");
            fs::create_dir(&web).unwrap();
            let (code, _, err) = office.run_in(&["env", "GEMINI_KEY", "--as", "GEMINI_API_KEY"], &web).await;
            assert_eq!(code, 0, "{err}");
            assert_eq!(fs::read_to_string(web.join(".env")).unwrap(), "GEMINI_API_KEY=gm-secret-value\n");
        })
        .await;
    }

    #[tokio::test]
    async fn hands_run_and_file_to_the_program() {
        local(async {
            let mut office = office().await;
            let program = office.base.join("it's here");
            fs::write(&program, "#!/bin/sh\nfor each; do printf '%s|' \"$each\"; done\nexit 5\n").unwrap();
            fs::set_permissions(&program, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            office.bin = install_script(&office.base.join("office"), &program).unwrap().join("os-secret");
            let (code, out, err) = office.run(&["run", "ONE", "TWO", "--", "sh", "-c", "echo \"$ONE\" *"]).await;
            assert_eq!(code, 5, "{err}");
            let given: Vec<&str> = out.split('|').collect();
            assert_eq!((given[0], given[1], &given[3..]), ("os-secret", "run", &["ONE", "TWO", "--", "sh", "-c", "echo \"$ONE\" *", ""][..]));
            assert!(given[2].ends_with("/bash"), "{out}");
            for short in [&["run", "ONE"][..], &["run", "--", "true"], &["file", "ONE"], &["file"]] {
                assert_eq!(office.run(short).await.0, 2, "{short:?}");
            }
        })
        .await;
    }

    /// refuses to write a key into a .env git does not ignore
    #[tokio::test]
    async fn refuses_a_env_git_does_not_ignore() {
        local(async {
            let office = office().await;
            office.store.set("s", &[entry("GEMINI_KEY", "gm-secret-value")]);
            let repo = office.base.join("repo-env");
            fs::create_dir(&repo).unwrap();
            std::process::Command::new("git").arg("-C").arg(&repo).args(["init", "-q"]).status().unwrap();
            let (code, out, _) = office.run_in(&["env", "GEMINI_KEY"], &repo).await;
            assert_eq!(code, 1);
            assert!(out.contains("not ignored by git"), "{out}");
            assert!(!repo.join(".env").exists());
            fs::write(repo.join(".gitignore"), ".env\n").unwrap();
            assert_eq!(office.run_in(&["env", "GEMINI_KEY"], &repo).await.0, 0);
        })
        .await;
    }

    /// passes the browser commands their flags, in any order
    #[tokio::test]
    async fn passes_the_browser_commands_their_flags() {
        local(async {
            let office = office().await;
            office.store.set("s", &[entry("STAGING_LOGIN", "qa:pw-123456"), entry("STAGING_PASSWORD", "pw-123456")]);
            let (code, _, err) = office.run(&["auth", "STAGING_LOGIN", "https://staging.example.org"]).await;
            assert_eq!(code, 0, "{err}");
            assert_eq!(office.run(&["auth", "STAGING_PASSWORD", "--user", "qa", "https://staging.example.org"]).await.0, 0);
            let login = ("https://staging.example.org".to_owned(), "qa".to_owned(), "pw-123456".to_owned());
            assert_eq!(office.calls.borrow().logins, [login.clone(), login]);
            assert_eq!(office.run(&["auth", "STAGING_LOGIN", "https://staging.example.org", "--shared"]).await.0, 1);
            assert_eq!(office.run(&["cookie", "STAGING_PASSWORD", "--shared", "https://staging.example.org", "--as", "sid"]).await.0, 0);
            assert_eq!(office.calls.borrow().cookies, [("sid".to_owned(), "pw-123456".to_owned(), "https://staging.example.org".to_owned(), true)]);
            let (code, out, err) = office.run(&["type", "STAGING_PASSWORD", "--shared"]).await;
            assert_eq!(code, 0, "{err}");
            assert!(out.contains("typed into the field that has focus in https://example.org/form"), "{out}");
            assert_eq!(office.run(&["type", "--any-field", "STAGING_PASSWORD", "https://example.org/"]).await.0, 0);
            let typed = |url: &str, shared, any| ("pw-123456".to_owned(), url.to_owned(), shared, any);
            assert_eq!(office.calls.borrow().typed, [typed("", true, false), typed("https://example.org/", false, true)]);
        })
        .await;
    }

    /// fails outside Snowkite and on a refused request
    #[tokio::test]
    async fn fails_outside_snowkite() {
        local(async {
            let office = office().await;
            let outside = tokio::process::Command::new("bash").arg(&office.bin).arg("list").env_clear().env("PATH", std::env::var_os("PATH").unwrap()).output().await.unwrap();
            assert_eq!(outside.status.code(), Some(2));
            assert_eq!(office.run(&["forget", "MISSING"]).await.0, 1);
        })
        .await;
    }
}

#[test]
fn writes_the_command_over_at_each_start() {
    let folder = tempfile::tempdir().unwrap();
    let program = Path::new("/nowhere/snowkite-server");
    let bin = install_script(folder.path(), program).unwrap();
    assert_eq!(bin, folder.path().join("bin"));
    let written = fs::read_to_string(bin.join("os-secret")).unwrap();
    assert!(written.starts_with("#!/usr/bin/env bash\n"));
    // written over, and runnable again
    fs::write(bin.join("os-secret"), "older").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(bin.join("os-secret"), fs::Permissions::from_mode(0o600)).unwrap();
        install_script(folder.path(), program).unwrap();
        assert_eq!(fs::metadata(bin.join("os-secret")).unwrap().permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read_to_string(bin.join("os-secret")).unwrap(), written);
    }
}

#[test]
fn tells_a_change_after_letting_go_so_that_the_names_can_be_read() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let store: Rc<RefCell<Option<std::rc::Weak<SecretStore>>>> = Rc::default();
    let (heard, inside) = (seen.clone(), store.clone());
    let whole = Rc::new(SecretStore::new(
        Box::new(move |id| {
            let store = inside.borrow().as_ref().and_then(std::rc::Weak::upgrade).unwrap();
            heard.borrow_mut().push((store.names(id), store.given(id)));
        }),
        Box::new(|| 0),
        StoreOptions::default(),
    ));
    *store.borrow_mut() = Some(Rc::downgrade(&whole));
    whole.set("s", &[entry("A", "a")]);
    whole.drop_keys("s", None);
    whole.set("s", &[entry("B", "b")]);
    whole.sweep();
    assert_eq!(seen.borrow().len(), 3);
}
