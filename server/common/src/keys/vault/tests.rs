pub(crate) use super::testing::*;
use super::*;
use crate::keys::key_file::KeyFile;
use crate::keys::secrets::tests::{Fake, store_with, text};
use crate::keys::secrets::{AccountKey, KeyConsent, KeyPlace, SecretStore, StoreOptions};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use shared::accounts::secrets::MAX_SECRET_LENGTH;
use shared::types::{KeysCard, OfferScope, PasteScope, StoredOffer};
use std::cell::{Cell, RefCell};
use std::fs;
use tokio::sync::oneshot;
use tokio::task::{LocalSet, yield_now};

/// A keychain that refuses to seal.
struct Denied;

impl Cipher for Denied {
    fn seal(&self, _: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
        Box::pin(async { Err("denied".to_owned()) })
    }
    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
        Box::pin(async move { vec![None; sealed.len()] })
    }
}

/// The seals that wait for their answer, by value.
type Waiting = Vec<(Secret, oneshot::Sender<()>)>;

/// A keychain whose seals answer only when the test says so.
#[derive(Default)]
struct Held(RefCell<Waiting>);

impl Held {
    fn release(&self, value: &str) {
        let at = self.0.borrow().iter().position(|(held, _)| held.expose() == value).expect("a seal of this value waits");
        let (_, sender) = self.0.borrow_mut().remove(at);
        sender.send(()).unwrap();
    }
}

impl Cipher for Held {
    fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
        let (sender, answer) = oneshot::channel();
        self.0.borrow_mut().push((text.clone(), sender));
        Box::pin(async move {
            answer.await.map_err(|_| "gone".to_owned())?;
            Base64Cipher.seal(text).await
        })
    }
    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
        Base64Cipher.open(sealed)
    }
}

/// A vault in a folder of its own.
pub(crate) async fn fresh() -> (tempfile::TempDir, Rc<Vault>) {
    let folder = tempfile::tempdir().unwrap();
    let vault = open(&folder.path().join("vault.json")).await;
    (folder, vault)
}

fn found(vault: &Vault, name: &str, project: &str) -> Option<String> {
    vault.lookup(name, project).map(|found| found.value.expose().to_owned())
}

fn saved(file: &Path) -> Value {
    json::parse(&fs::read_to_string(file).unwrap()).unwrap()
}

async fn local<F: Future>(test: F) -> F::Output {
    LocalSet::new().run_until(test).await
}

/// keeps values sealed on disk, reads them back, and counts a value it cannot open as missing without losing it
#[tokio::test]
async fn keeps_values_sealed_on_disk() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let vault = open(&file).await;
        vault.set("TOKEN", all(), &secret("tok-123456"));
        vault.set("P8", project("/repo/app"), &secret("-----BEGIN PRIVATE KEY-----\nabc\n-----END PRIVATE KEY-----"));
        vault.flush().await.unwrap();
        assert!(!fs::read_to_string(&file).unwrap().contains("tok-123456"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let again = open(&file).await;
        assert_eq!(found(&again, "TOKEN", "/elsewhere").as_deref(), Some("tok-123456"));
        assert_eq!(found(&again, "P8", "/repo/app").unwrap().split('\n').count(), 3);
        let mut raw = saved(&file);
        raw["keys"][0]["sealed"] = json!("from another keychain");
        fs::write(&file, raw.to_string()).unwrap();
        let broken = open(&file).await;
        assert_eq!(found(&broken, "TOKEN", "/repo/app"), None, "missing: it will be asked again");
        let p8 = broken.list().into_iter().find(|key| key.name == "P8").unwrap().id;
        broken.allow(&p8, "/repo/other");
        broken.flush().await.unwrap();
        assert_eq!(saved(&file)["keys"][0]["sealed"], "from another keychain", "kept in the file");
        assert_eq!(broken.list().len(), 2, "the page still lists it, to replace or delete");
    })
    .await;
}

/// keeps the sign-in of a connected tool under the connection's own scope, out of the keys the page lists
#[tokio::test]
async fn keeps_a_tools_sign_in_under_its_connection() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let vault = open(&file).await;
        let shelf = super::VaultShelf::new(vault.clone(), super::ShelfKind::Tool);
        let entry = SecretEntry { name: "ACCESS_TOKEN".to_owned(), value: secret("tok-123456"), scope: None };
        assert_eq!(super::KeyShelf::set(&shelf, "0123456789abcdef", &[entry]).unwrap(), ["ACCESS_TOKEN"]);
        vault.flush().await.unwrap();
        assert_eq!(saved(&file)["keys"][0]["scope"], json!({ "kind": "tool", "id": "0123456789abcdef" }));
        assert!(vault.list().is_empty(), "the Tools page shows it, not Settings > Keys");
        let again = super::VaultShelf::new(open(&file).await, super::ShelfKind::Tool);
        assert_eq!(super::KeyShelf::names(&again, "0123456789abcdef"), ["ACCESS_TOKEN"]);
    })
    .await;
}

/// gives a project its own key before the one for every session, matched whole
#[tokio::test]
async fn gives_a_project_its_own_key_first() {
    local(async {
        let (_folder, vault) = fresh().await;
        vault.set("KEY", all(), &secret("everywhere"));
        vault.set("KEY", project("/repo/app"), &secret("for app"));
        assert_eq!(found(&vault, "KEY", "/repo/app").as_deref(), Some("for app"));
        assert_eq!(found(&vault, "KEY", "/repo/app-2").as_deref(), Some("everywhere"), "never by prefix");
        assert_eq!(found(&vault, "KEY", "/repo").as_deref(), Some("everywhere"));
    })
    .await;
}

#[tokio::test]
async fn keeps_what_this_server_does_not_know_and_reads_a_file_of_the_old_one() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let sealed = format!("sealed:{}", STANDARD.encode("tok-123456"));
        let written = json!({ "version": 1, "later": [1], "keys": [{ "id": "a1", "name": "TOKEN", "scope": { "kind": "all" }, "sealed": sealed, "allowed": ["/repo/app", 7], "usedIn": [], "lastUsed": { "at": 5, "by": "Ada" }, "note": "mine" }] });
        fs::write(&file, written.to_string()).unwrap();
        let vault = open(&file).await;
        assert_eq!(serde_json::to_value(vault.list()).unwrap(), json!([{ "id": "a1", "name": "TOKEN", "scope": "all", "usedIn": [], "lastUsed": { "at": 5, "by": "Ada" } }]));
        assert!(vault.lookup("TOKEN", "/repo/app").unwrap().allowed);
        vault.allow("a1", "/repo/web");
        let mut expected = written;
        expected["keys"][0]["allowed"] = json!(["/repo/web", "/repo/app"]);
        assert_eq!(saved(&file), json::parse(&json::stringify(&expected)).unwrap());
    })
    .await;
}

#[tokio::test]
async fn moves_an_unreadable_file_aside_rather_than_replace_it() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        fs::write(&file, "{\"version\":1,\"keys\":[").unwrap();
        let (vault, told) = open_as(&file, Rc::new(Base64Cipher), Rc::default()).await;
        assert!(vault.list().is_empty());
        assert!(told.borrow()[0].starts_with("vault.json is unreadable, moved to "), "{:?}", told.borrow());
        vault.set("A", all(), &secret("aaaa"));
        vault.flush().await.unwrap();
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    })
    .await;
}

#[tokio::test]
async fn keeps_the_value_before_until_the_new_one_is_sealed_whatever_the_order() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let held = Rc::new(Held::default());
        let (vault, _) = open_as(&file, held.clone(), Rc::default()).await;
        let id = vault.set("KEY", all(), &secret("first")).unwrap();
        yield_now().await;
        held.release("first");
        vault.flush().await.unwrap();
        vault.set("OTHER", all(), &secret("other"));
        assert!(vault.replace(&id, &secret("second")));
        assert!(vault.replace(&id, &secret("third")));
        yield_now().await;
        // a keychain that does not answer one seal holds up neither the next one nor a removal
        held.release("third");
        for _ in 0..3 {
            yield_now().await;
        }
        let sealed = |value: &str| format!("sealed:{}", STANDARD.encode(value));
        assert_eq!(saved(&file)["keys"][0]["sealed"], sealed("third"));
        held.release("second");
        for _ in 0..3 {
            yield_now().await;
        }
        assert_eq!(saved(&file)["keys"][0]["sealed"], sealed("third"), "an older seal never wins");
        assert!(vault.remove(&id));
        assert_eq!(saved(&file)["keys"], json!([]), "removed at once, a seal still waiting");
        held.release("other");
        vault.flush().await.unwrap();
        assert_eq!(saved(&file)["keys"][0]["name"], "OTHER");
    })
    .await;
}

#[tokio::test]
async fn says_which_key_it_could_not_keep_and_never_its_value() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let (vault, told) = open_as(&file, Rc::new(Denied), Rc::default()).await;
        vault.set("TOKEN", all(), &secret("tok-123456"));
        let failure = vault.flush().await.unwrap_err();
        assert_eq!(vault.flush().await, Ok(()), "said once");
        assert_eq!(told.borrow().as_slice(), ["the key TOKEN is kept in memory only: denied"]);
        assert!(!format!("{failure:?} {:?}", told.borrow()).contains("tok-123456"));
        assert_eq!(found(&vault, "TOKEN", "/repo/app").as_deref(), Some("tok-123456"), "usable all the same");

        // a file that cannot be written
        let (vault, told) = open_as(&folder.path().join("blocked/vault.json"), Rc::new(Base64Cipher), Rc::default()).await;
        fs::write(folder.path().join("blocked"), "").unwrap();
        vault.set("TOKEN", all(), &secret("tok-123456"));
        assert!(vault.flush().await.is_err());
        assert!(told.borrow()[0].starts_with("the keys vault cannot be written: ") && !told.borrow()[0].contains("tok-123456"), "{:?}", told.borrow());
    })
    .await;
}

#[tokio::test]
async fn refuses_what_is_no_key_and_more_than_an_owner_may_have() {
    local(async {
        let (_folder, vault) = fresh().await;
        for (name, value) in [("not a name", "v"), ("A", ""), ("A", &"x".repeat(MAX_SECRET_LENGTH + 1))] {
            assert_eq!(vault.set(name, all(), &secret(value)), None, "{name}");
        }
        let trigger = VaultScope::Trigger { id: "t".to_owned() };
        for index in 0..MAX_SECRETS {
            assert!(vault.set(&format!("K{index}"), trigger.clone(), &secret("v")).is_some());
        }
        assert_eq!(vault.set("ONE_MORE", trigger.clone(), &secret("v")), None);
        assert!(vault.set("K0", trigger.clone(), &secret("w")).is_some(), "replacing is not adding");
        for index in MAX_SECRETS..MAX_KEYS {
            assert!(vault.set(&format!("K{index}"), all(), &secret("v")).is_some());
        }
        assert_eq!(vault.set("ONE_MORE", all(), &secret("v")), None);
    })
    .await;
}

#[tokio::test]
async fn tells_who_watches_it_once_per_change_and_lets_them_read_it() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let now = Rc::new(Cell::new(1000));
        let (vault, _) = open_as(&folder.path().join("vault.json"), Rc::new(Base64Cipher), now.clone()).await;
        let seen = Rc::new(RefCell::new(Vec::new()));
        let (heard, watched) = (seen.clone(), Rc::downgrade(&vault));
        vault.watch(Box::new(move || heard.borrow_mut().push(watched.upgrade().unwrap().list().len())));
        let id = vault.set("KEY", all(), &secret("k")).unwrap();
        vault.allow(&id, "/repo/app");
        vault.allow(&id, "/repo/app");
        vault.touch(&id, "Ada", Some("/repo/app"));
        now.set(2000);
        vault.touch(&id, "Ada", Some("/repo/app"));
        // a minute after the last use, not after the last one written down
        now.set(2000 + TOUCH_WRITE_MS);
        vault.touch_owner(&all(), "Ada");
        assert!(!vault.remove("none"));
        assert!(vault.remove(&id));
        assert!(!vault.has(&id));
        assert_eq!(*seen.borrow(), [1, 1, 1, 1, 0]);
        vault.flush().await.unwrap();
    })
    .await;
}

mod of_a_session {
    use super::*;
    use crate::keys::secrets::answer_secrets;

    /// lists the saved keys a session may ask for, apart from those it holds, and none to a trigger
    #[tokio::test]
    async fn lists_the_saved_keys() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("ASC_ISSUER_ID", all(), &secret("issuer"));
            vault.set("APP_KEY", project("/repo/app"), &secret("for app"));
            vault.set("OTHER_KEY", project("/repo/other"), &secret("for other"));
            let store = store_with(Some(&vault), [("s", place()), ("run", trigger())], &[]);
            let fake = Fake::new(&store);
            let list = async |session: &str| text(&answer_secrets(&store, &fake, session, "list", "").await);
            assert_eq!(list("s").await, "Saved, yours with `os-secret ask NAME`:\nAPP_KEY\nASC_ISSUER_ID");
            store.grant("s", &["ASC_ISSUER_ID".to_owned()]);
            assert_eq!(list("s").await, "ASC_ISSUER_ID\nSaved, yours with `os-secret ask NAME`:\nAPP_KEY");
            assert_eq!(list("run").await, "No key yet.");
        })
        .await;
    }

    pub(crate) fn place() -> KeyPlace {
        KeyPlace { name: String::new(), project: "/repo/app".to_owned(), trigger: false, untrusted: false }
    }

    fn trigger() -> KeyPlace {
        KeyPlace { trigger: true, ..place() }
    }

    fn untrusted() -> KeyPlace {
        KeyPlace { untrusted: true, ..place() }
    }

    fn at(project: &str) -> KeyPlace {
        KeyPlace { project: project.to_owned(), ..place() }
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn value(store: &SecretStore, session: &str, name: &str) -> Option<String> {
        store.get(session, name, false).map(|value| value.expose().to_owned())
    }

    fn offer(name: &str, scope: OfferScope) -> StoredOffer {
        StoredOffer { name: name.to_owned(), scope, account: None }
    }

    fn consent(stored: &[&str], always: bool) -> KeyConsent {
        KeyConsent { stored: names(stored), always }
    }

    fn scoped(name: &str, value: &str, scope: PasteScope) -> SecretEntry {
        SecretEntry { scope: Some(scope), ..entry(name, value) }
    }

    /// prefers its own copy, then its project, then every session
    #[tokio::test]
    async fn prefers_its_own_copy() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("KEY", all(), &secret("everywhere"));
            vault.set("KEY", project("/repo/app"), &secret("for app"));
            let store = store_with(Some(&vault), [("s", place()), ("t", at("/repo/other"))], &[]);
            store.grant("s", &names(&["KEY"]));
            store.grant("t", &names(&["KEY"]));
            assert_eq!(value(&store, "s", "KEY").as_deref(), Some("for app"));
            assert_eq!(value(&store, "t", "KEY").as_deref(), Some("everywhere"));
            store.set("s", &[entry("KEY", "pasted")]);
            assert_eq!(value(&store, "s", "KEY").as_deref(), Some("pasted"));
            assert_eq!(store.scope_of("s", "KEY"), Some(PasteScope::Session));
            assert_eq!(store.inherited("t"), ["KEY"]);
            assert!(store.given("t").is_empty());
        })
        .await;
    }

    /// saves a key pasted for its project or everywhere, allowed in its project, and only a copy without a vault
    #[tokio::test]
    async fn saves_a_pasted_key_where_the_user_chose() {
        local(async {
            let (_folder, vault) = fresh().await;
            let store = store_with(Some(&vault), [("s", place()), ("other", at("/repo/other")), ("wild", untrusted())], &[]);
            let given = [scoped("A", "aaaa", PasteScope::Project), scoped("B", "bbbb", PasteScope::All), entry("C", "cccc")];
            assert_eq!(store.give("s", &given, &KeyConsent::default()), ["A", "B", "C"]);
            let mut listed: Vec<String> = vault.list().iter().map(|key| format!("{}:{}:{}", key.name, key.scope.as_str(), key.owner.as_deref().unwrap_or(""))).collect();
            listed.sort();
            assert_eq!(listed, ["A:project:/repo/app", "B:all:"]);
            assert_eq!(store.scope_of("s", "C"), Some(PasteScope::Session));
            let offered = store.offer("other", &names(&["A", "B"]));
            assert_eq!(
                (offered.silent, offered.stored, offered.missing),
                (vec![], vec![offer("B", OfferScope::All)], names(&["A"])),
                "another project is asked, and has no key of app"
            );
            store.give("wild", &[scoped("D", "dddd", PasteScope::All)], &KeyConsent::default());
            assert!(!vault.lookup("D", "/repo/app").unwrap().allowed, "saved from a folder not trusted: its project is not allowed");

            let memory = store_with(None, [("s", place())], &[]);
            assert_eq!(memory.give("s", &[scoped("A", "aaaa", PasteScope::Project)], &KeyConsent::default()), ["A"]);
            assert_eq!(memory.scope_of("s", "A"), Some(PasteScope::Session), "no vault: kept in memory, as before");
        })
        .await;
    }

    /// hands a saved key without asking only once its project is allowed, never to a folder not trusted nor by scope to a trigger’s run
    #[tokio::test]
    async fn hands_a_saved_key_without_asking_only_once_allowed() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("KEY", all(), &secret("k-123456"));
            let store = store_with(Some(&vault), [("s", place()), ("s2", place()), ("wild", untrusted()), ("run", trigger())], &[]);
            let offered = store.offer("s", &names(&["KEY"]));
            assert_eq!((offered.silent, offered.stored, offered.missing), (vec![], vec![offer("KEY", OfferScope::All)], vec![]));
            store.give("s", &[], &consent(&["KEY"], false));
            assert_eq!(value(&store, "s", "KEY").as_deref(), Some("k-123456"), "this time");
            assert_eq!(store.offer("s2", &names(&["KEY"])).stored.len(), 1, "still asked: this time only");
            store.give("s2", &[], &consent(&["KEY"], true));
            assert_eq!(store.offer("s", &names(&["OTHER", "KEY"])).missing, ["OTHER"]);
            let fresh = store_with(Some(&vault), [("s3", place())], &[]);
            assert_eq!(fresh.offer("s3", &names(&["KEY"])).silent, ["KEY"], "always for this project");
            let wild = store_with(Some(&vault), [("wild", untrusted())], &[]);
            let offered = wild.offer("wild", &names(&["KEY"]));
            assert_eq!((offered.silent, offered.stored), (vec![], vec![offer("KEY", OfferScope::All)]), "a folder not trusted always sees the box, even in an allowed project");
            let elsewhere = store_with(Some(&vault), [("wild", KeyPlace { project: "/repo/wild".to_owned(), ..untrusted() })], &[]);
            elsewhere.give("wild", &[], &consent(&["KEY"], true));
            assert_eq!(value(&elsewhere, "wild", "KEY").as_deref(), Some("k-123456"), "given this time");
            assert!(!vault.lookup("KEY", "/repo/wild").unwrap().allowed, "\"always\" is never kept for it");
            let run = store_with(Some(&vault), [("run", trigger())], &[]);
            let offered = run.offer("run", &names(&["KEY"]));
            assert_eq!((offered.silent, offered.stored, offered.missing), (vec![], vec![], names(&["KEY"])), "a run gets its trigger’s keys only");
            run.give("run", &[scoped("NEW", "nnnn", PasteScope::All)], &consent(&["KEY"], true));
            assert_eq!(value(&run, "run", "KEY"), None);
            assert_eq!(found(&vault, "NEW", "/repo/app"), None, "a run saves nothing in the vault");
        })
        .await;
    }

    /// binds what was handed to the vault’s entry: the key for every session never opens another project’s key of that name
    #[tokio::test]
    async fn binds_what_was_handed_to_the_entry() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("KEY", all(), &secret("everywhere"));
            vault.set("KEY", project("/repo/other"), &secret("for other"));
            let moved = Rc::new(Cell::new(false));
            let worktree = moved.clone();
            let store = SecretStore::new(
                Box::new(|_| {}),
                Box::new(|| 0),
                StoreOptions {
                    vault: Some(vault.clone()),
                    place: Box::new(move |_| Some(at(if worktree.get() { "/repo/other" } else { "/repo/app" }))),
                    ..StoreOptions::default()
                },
            );
            store.give("s", &[], &consent(&["KEY"], true));
            assert_eq!(value(&store, "s", "KEY").as_deref(), Some("everywhere"));
            moved.set(true);
            assert_eq!(value(&store, "s", "KEY").as_deref(), Some("everywhere"), "still the entry consented to");
            assert!(!vault.lookup("KEY", "/repo/other").unwrap().allowed, "\"always\" stayed on the key for every session");
        })
        .await;
    }

    /// lets an agent forget its copy, never the vault’s key
    #[tokio::test]
    async fn lets_an_agent_forget_its_copy_only() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("KEY", all(), &secret("k-123456"));
            let store = store_with(Some(&vault), [("s", place())], &[]);
            store.grant("s", &names(&["KEY"]));
            assert_eq!(answer_secrets(&store, &Fake::new(&store), "s", "forget", "name=KEY").await.status, 200);
            assert_eq!(value(&store, "s", "KEY"), None);
            assert_eq!(found(&vault, "KEY", "/repo/app").as_deref(), Some("k-123456"));
        })
        .await;
    }

    /// writes down who used a key and where, for the settings
    #[tokio::test]
    async fn writes_down_who_used_a_key() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let now = Rc::new(Cell::new(1000));
            let (vault, _) = open_as(&folder.path().join("vault.json"), Rc::new(Base64Cipher), now.clone()).await;
            vault.set("KEY", all(), &secret("k-123456"));
            let store = store_with(Some(&vault), [("Morgane", KeyPlace { name: "Morgane".to_owned(), ..place() })], &[]);
            store.grant("Morgane", &names(&["KEY"]));
            store.get("Morgane", "KEY", false);
            assert_eq!(vault.list()[0].last_used, None, "reading for the Playwright filter is not a use");
            now.set(5000);
            store.get("Morgane", "KEY", true);
            assert_eq!(vault.list()[0].last_used, Some(LastUsed { at: Num(5000.0), by: "Morgane".to_owned() }));
            assert_eq!(vault.list()[0].used_in, ["/repo/app"]);
            vault.flush().await.unwrap();
        })
        .await;
    }

    /// takes allowed keys at once, offers the others with the missing ones, and says where each came from
    #[tokio::test]
    async fn takes_allowed_keys_and_offers_the_others() {
        local(async {
            let (_folder, vault) = fresh().await;
            let allowed = vault.set("ALLOWED", all(), &secret("aaaa")).unwrap();
            vault.allow(&allowed, "/repo/app");
            vault.set("SAVED", project("/repo/app"), &secret("ssss"));
            let store = store_with(Some(&vault), [("s", place())], &[]);
            let fake = Fake::new(&store).answering(|store, _, _| {
                store.give("s", &[entry("NEW", "nnnn")], &consent(&["SAVED"], false));
            });
            let reply = answer_secrets(&store, &fake, "s", "ask", "names=ALLOWED+SAVED+NEW").await;
            assert_eq!(reply.status, 200);
            let card = KeysCard {
                stored: vec![offer("SAVED", OfferScope::Project)],
                again: false,
                scopes: None,
                can_always: false,
                can_save: true,
                project: Some("/repo/app".to_owned()),
            };
            assert_eq!(fake.asked(), [(names(&["NEW"]), card)], "mixed: no \"always\"");
            assert!(text(&reply).contains("Ready: ALLOWED (saved), SAVED (saved), NEW (pasted)"), "{}", text(&reply));
            assert_eq!(answer_secrets(&store, &fake, "s", "ask", "names=ALLOWED").await.status, 200);
            assert_eq!(fake.asked().len(), 1, "nothing asked for a key held");
        })
        .await;
    }

    /// offers "always" when every key is saved, but not to a folder not trusted
    #[tokio::test]
    async fn offers_always_when_every_key_is_saved() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("SAVED", all(), &secret("ssss"));
            for (place, offered) in [(place(), true), (untrusted(), false)] {
                let store = store_with(Some(&vault), [("s", place)], &[]);
                let fake = Fake::new(&store).answering(|_, _, _| {});
                answer_secrets(&store, &fake, "s", "ask", "names=SAVED").await;
                assert_eq!(fake.asked()[0].1.can_always, offered);
            }
        })
        .await;
    }

    /// asks again for a key that fails, to replace it where it is kept
    #[tokio::test]
    async fn asks_again_for_a_key_that_fails() {
        local(async {
            let (_folder, vault) = fresh().await;
            vault.set("SAVED", project("/repo/app"), &secret("old-value"));
            let store = store_with(Some(&vault), [("s", place())], &[]);
            store.grant("s", &names(&["SAVED"]));
            let fake = Fake::new(&store).answering(|store, _, _| {
                store.give("s", &[scoped("SAVED", "new-value", PasteScope::Project)], &KeyConsent::default());
            });
            let reply = answer_secrets(&store, &fake, "s", "ask", "names=SAVED&again=1&why=401+from+the+API").await;
            assert_eq!(reply.status, 200);
            let scopes = [("SAVED".to_owned(), PasteScope::Project)].into_iter().collect();
            let card = KeysCard { stored: vec![], again: true, scopes: Some(scopes), can_always: false, can_save: true, project: Some("/repo/app".to_owned()) };
            assert_eq!(fake.asked()[0], (names(&["SAVED"]), card));
            assert_eq!(found(&vault, "SAVED", "/repo/app").as_deref(), Some("new-value"), "replaced in the vault, for every session");
        })
        .await;
    }

    /// fails at once in a run nobody can answer, and waits when a chat bot follows it
    #[tokio::test]
    async fn fails_at_once_in_a_run_nobody_can_answer() {
        local(async {
            let store = store_with(None, [("run", trigger())], &[]);
            let fake = Fake::new(&store).answering(|store, _, _| {
                store.set("run", &[entry("KEY", "kkkk")]);
            });
            let fake = fake.unattended();
            let alone = answer_secrets(&store, &fake, "run", "ask", "names=KEY").await;
            assert_eq!(alone.status, 409);
            assert!(text(&alone).contains("automatic run"));
            assert!(fake.asked().is_empty());
            let followed = fake.attended();
            assert_eq!(answer_secrets(&store, &followed, "run", "ask", "names=KEY").await.status, 200);
            assert_eq!(followed.asked().len(), 1);
        })
        .await;
    }
}

mod of_triggers_and_mods {
    use super::*;

    fn shelf(vault: &Rc<Vault>, kind: ShelfKind) -> VaultShelf {
        VaultShelf::new(vault.clone(), kind)
    }

    fn sorted(mut entries: Vec<SecretEntry>) -> Vec<SecretEntry> {
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        entries
    }

    fn owners(list: &[(&str, &[&str])]) -> Record<Vec<String>> {
        list.iter().map(|(owner, names)| ((*owner).to_owned(), names.iter().map(|name| (*name).to_owned()).collect())).collect()
    }

    /// move from their file into the vault, the file removed once the vault is written
    #[tokio::test]
    async fn move_from_their_file_into_the_vault() {
        local(async {
            let (folder, vault) = fresh().await;
            let file = folder.path().join("trigger-keys.json");
            KeyFile::new(&file, |_| {}).set("t1", &[entry("TOKEN", "tok-1"), entry("API", "api-1")]).unwrap();
            let shelf = shelf(&vault, ShelfKind::Trigger);
            migrate_shelf(&file, &KeyFile::new(&file, |_| {}), &shelf, &vault).await.unwrap();
            assert!(!file.exists());
            assert_eq!(shelf.all(), owners(&[("t1", &["API", "TOKEN"])]));
            assert_eq!(pairs(&sorted(shelf.entries("t1"))), [("API", "api-1"), ("TOKEN", "tok-1")]);
            assert_eq!(found(&vault, "TOKEN", "/repo/app"), None, "a trigger’s key is no session’s");
            shelf.drop_keys("t1", Some("API")).unwrap();
            assert_eq!(shelf.names("t1"), ["TOKEN"]);
        })
        .await;
    }

    /// never replace a value the vault holds when an older file is moved again
    #[tokio::test]
    async fn never_replace_a_value_the_vault_holds() {
        local(async {
            let (folder, vault) = fresh().await;
            let file = folder.path().join("trigger-keys.json");
            KeyFile::new(&file, |_| {}).set("t1", &[entry("TOKEN", "typed-without-the-app"), entry("NEW", "new-1")]).unwrap();
            let shelf = shelf(&vault, ShelfKind::Trigger);
            shelf.set("t1", &[entry("TOKEN", "in-the-vault")]).unwrap();
            migrate_shelf(&file, &KeyFile::new(&file, |_| {}), &shelf, &vault).await.unwrap();
            assert_eq!(pairs(&sorted(shelf.entries("t1"))), [("NEW", "new-1"), ("TOKEN", "in-the-vault")]);
        })
        .await;
    }

    /// leave their names beside the data, for Snowkite started without its app
    #[tokio::test]
    async fn leave_their_names_beside_the_data() {
        local(async {
            let (folder, vault) = fresh().await;
            shelf(&vault, ShelfKind::Trigger).set("t1", &[entry("TOKEN", "tok-1")]).unwrap();
            shelf(&vault, ShelfKind::Mod).set("my-mod", &[entry("API", "api-1")]).unwrap();
            let file = folder.path().join("vault-keys.json");
            write_vault_owners(&file, &vault).unwrap();
            let written = fs::read_to_string(&file).unwrap();
            assert!(!written.contains("tok-1") && !written.contains("api-1"), "names only");
            assert_eq!(written, "{\"triggers\":{\"t1\":[\"TOKEN\"]},\"mods\":{\"my-mod\":[\"API\"]}}\n");
            assert_eq!(read_vault_owners(&file), Some(Unreachable { triggers: owners(&[("t1", &["TOKEN"])]), mods: owners(&[("my-mod", &["API"])]) }));
            assert_eq!(read_vault_owners(&folder.path().join("none.json")), None);
            fs::write(&file, "{\"triggers\":{\"a\":[1],\"b\":[\"B\",2]},\"mods\":7}").unwrap();
            assert_eq!(read_vault_owners(&file), Some(Unreachable { triggers: owners(&[("b", &["B"])]), mods: owners(&[]) }));
        })
        .await;
    }

    /// go with their trigger once it is deleted
    #[tokio::test]
    async fn go_with_their_trigger() {
        local(async {
            let (_folder, vault) = fresh().await;
            let shelf = shelf(&vault, ShelfKind::Trigger);
            shelf.set("kept", &[entry("A", "aaaa")]).unwrap();
            shelf.set("deleted", &[entry("B", "bbbb")]).unwrap();
            prune_shelf(&shelf, |id| id == "kept").unwrap();
            assert_eq!(shelf.all(), owners(&[("kept", &["A"])]));
            assert_eq!(vault.list().into_iter().map(|key| key.owner.unwrap()).collect::<Vec<_>>(), ["kept"]);
        })
        .await;
    }

    /// keep their file when the vault cannot be written
    #[tokio::test]
    async fn keep_their_file_when_the_vault_cannot_be_written() {
        local(async {
            let folder = tempfile::tempdir().unwrap();
            let file = folder.path().join("mods-env.json");
            KeyFile::new(&file, |_| {}).set("my-mod", &[entry("KEY", "k-1")]).unwrap();
            let (vault, _) = open_as(&folder.path().join("vault.json"), Rc::new(Denied), Rc::default()).await;
            assert!(migrate_shelf(&file, &KeyFile::new(&file, |_| {}), &shelf(&vault, ShelfKind::Mod), &vault).await.is_err());
            assert!(file.exists());
        })
        .await;
    }

    #[tokio::test]
    async fn keep_their_file_when_the_vault_is_full() {
        local(async {
            let (folder, vault) = fresh().await;
            for index in 0..MAX_KEYS {
                vault.set(&format!("K{index}"), all(), &secret("v"));
            }
            let file = folder.path().join("mods-env.json");
            KeyFile::new(&file, |_| {}).set("my-mod", &[entry("KEY", "k-123456")]).unwrap();
            let refused = migrate_shelf(&file, &KeyFile::new(&file, |_| {}), &shelf(&vault, ShelfKind::Mod), &vault).await.unwrap_err();
            assert!(file.exists() && !refused.contains("k-123456"), "{refused}");
        })
        .await;
    }
}

mod of_an_api_account {
    use super::*;
    use crate::keys::secrets::answer_secrets;

    fn deepseek() -> AccountKey {
        AccountKey { env_name: "DEEPSEEK_API_KEY".to_owned(), account: "ds".to_owned(), name: "My DeepSeek".to_owned() }
    }

    async fn with_account() -> (tempfile::TempDir, Rc<Vault>) {
        let (folder, vault) = fresh().await;
        VaultShelf::new(vault.clone(), ShelfKind::Account).set("ds", &[entry(ACCOUNT_KEY, "sk-one")]).unwrap();
        (folder, vault)
    }

    const ASK: &str = "names=DEEPSEEK_API_KEY";

    fn place() -> KeyPlace {
        super::of_a_session::place()
    }

    fn value(store: &SecretStore, session: &str) -> Option<String> {
        store.get(session, "DEEPSEEK_API_KEY", false).map(|value| value.expose().to_owned())
    }

    fn handed(always: bool) -> KeyConsent {
        KeyConsent { stored: vec!["DEEPSEEK_API_KEY".to_owned()], always }
    }

    /// is offered under its provider's variable, handed with the user's consent, and read from the account at each use
    #[tokio::test]
    async fn is_offered_under_its_providers_variable() {
        local(async {
            let (_folder, vault) = with_account().await;
            let store = store_with(Some(&vault), [("s", place())], &[deepseek()]);
            let fake = Fake::new(&store).answering(|store, _, _| {
                store.give("s", &[], &handed(false));
            });
            assert_eq!(answer_secrets(&store, &fake, "s", "ask", ASK).await.status, 200);
            let card = &fake.asked()[0].1;
            assert_eq!(card.stored, [StoredOffer { name: "DEEPSEEK_API_KEY".to_owned(), scope: OfferScope::Account, account: Some("My DeepSeek".to_owned()) }]);
            assert!(card.can_always);
            assert_eq!(value(&store, "s").as_deref(), Some("sk-one"));
            VaultShelf::new(vault.clone(), ShelfKind::Account).set("ds", &[entry(ACCOUNT_KEY, "sk-two")]).unwrap();
            assert_eq!(value(&store, "s").as_deref(), Some("sk-two"), "a key replaced in Settings > Accounts is replaced for the session too");
            assert!(vault.list().is_empty(), "the account key stays out of Settings > Keys");
            assert_eq!(store.scope_of("s", "DEEPSEEK_API_KEY"), None);
        })
        .await;
    }

    /// goes without asking to a project the user allowed, never to a trigger's run, and a saved key of that name wins
    #[tokio::test]
    async fn goes_without_asking_to_an_allowed_project() {
        local(async {
            let (_folder, vault) = with_account().await;
            let store = store_with(Some(&vault), [("s", place()), ("t", place()), ("run", KeyPlace { trigger: true, ..place() })], &[deepseek()]);
            let fake = Fake::new(&store).answering(|store, _, _| {
                store.give("s", &[], &handed(true));
            });
            answer_secrets(&store, &fake, "s", "ask", ASK).await;
            assert_eq!(answer_secrets(&store, &fake, "t", "ask", ASK).await.status, 200, "\"always\" covers the next session of the project");
            assert_eq!(fake.asked().len(), 1);
            assert_eq!(value(&store, "t").as_deref(), Some("sk-one"));
            let offered = store.offer("run", &["DEEPSEEK_API_KEY".to_owned()]);
            assert_eq!((offered.silent, offered.stored, offered.missing), (vec![], vec![], vec!["DEEPSEEK_API_KEY".to_owned()]));
            vault.set("DEEPSEEK_API_KEY", all(), &secret("sk-saved"));
            let other = store_with(Some(&vault), [("u", KeyPlace { project: "/repo/other".to_owned(), ..place() })], &[deepseek()]);
            assert_eq!(other.offer("u", &["DEEPSEEK_API_KEY".to_owned()]).stored, [StoredOffer { name: "DEEPSEEK_API_KEY".to_owned(), scope: OfferScope::All, account: None }]);
        })
        .await;
    }

    /// is listed as one to ask for, and nothing is offered for an account without a key
    #[tokio::test]
    async fn is_listed_as_one_to_ask_for() {
        local(async {
            let (_folder, vault) = with_account().await;
            let router = AccountKey { env_name: "OPENROUTER_API_KEY".to_owned(), account: "or".to_owned(), name: "Router".to_owned() };
            let store = store_with(Some(&vault), [("s", place())], &[deepseek(), router]);
            let list = answer_secrets(&store, &Fake::new(&store), "s", "list", "").await;
            assert_eq!(text(&list), "Saved, yours with `os-secret ask NAME`:\nDEEPSEEK_API_KEY");
            assert_eq!(store.offer("s", &["OPENROUTER_API_KEY".to_owned()]).missing, ["OPENROUTER_API_KEY"]);
        })
        .await;
    }
}

// not carried: takes a scope per key, keys of the vault handed over, and the settings’ changes, nothing else
// because: checking what a page sends is web/messages/, to be carried there

/// keeps the key of a connection to a tool through a save, and never lists it for the page
#[tokio::test]
async fn keeps_the_key_of_a_connection_to_a_tool() {
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let vault = open(&file).await;
        vault.set("TOKEN", VaultScope::Tool { id: "0123456789abcdef".to_owned() }, &secret("made-up"));
        vault.flush().await.unwrap();
        let again = open(&file).await;
        assert!(again.list().is_empty(), "not one of the user's keys");
        again.set("OTHER", all(), &secret("made-up-too"));
        again.flush().await.unwrap();
        assert_eq!(saved(&file)["keys"].as_array().unwrap().len(), 2);
        assert_eq!(saved(&file)["keys"][0]["scope"], json!({ "kind": "tool", "id": "0123456789abcdef" }));
    })
    .await;
}

/// a key the keychain refuses is told, marked, and the value it replaced does not come back at the next start
#[tokio::test]
async fn a_refused_key_is_told_and_the_old_value_does_not_come_back() {
    struct OpensOnly;
    impl Cipher for OpensOnly {
        fn seal(&self, _: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
            Box::pin(async { Err("denied".to_owned()) })
        }
        fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
            Base64Cipher.open(sealed)
        }
    }
    local(async {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("vault.json");
        let (vault, _) = open_as(&file, Rc::new(Base64Cipher), Rc::default()).await;
        vault.set("TOKEN", all(), &secret("old-value"));
        vault.set("OTHER", all(), &secret("other-value"));
        vault.flush().await.unwrap();
        let (vault, _) = open_as(&file, Rc::new(OpensOnly), Rc::default()).await;
        let refused: Rc<RefCell<Vec<String>>> = Rc::default();
        let heard = refused.clone();
        vault.watch_refusals(Box::new(move |name| heard.borrow_mut().push(name.to_owned())));
        let id = vault.list().into_iter().find(|key| key.name == "TOKEN").unwrap().id;
        assert!(vault.replace(&id, &secret("new-value")));
        assert!(vault.flush().await.is_err());
        assert_eq!(*refused.borrow(), ["TOKEN"]);
        assert_eq!(found(&vault, "TOKEN", "/a").as_deref(), Some("new-value"));
        assert!(vault.list().iter().all(|key| key.unsaved == (key.name == "TOKEN")));
        let (again, _) = open_as(&file, Rc::new(Base64Cipher), Rc::default()).await;
        assert_eq!(found(&again, "TOKEN", "/a"), None);
        assert_eq!(found(&again, "OTHER", "/a").as_deref(), Some("other-value"));
    })
    .await;
}
