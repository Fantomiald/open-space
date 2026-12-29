use std::cell::Cell;
use std::path::PathBuf;

use futures_util::future::LocalBoxFuture;

use super::*;

#[derive(Default)]
struct Keychain {
    refuses_to_seal: Cell<bool>,
    refuses_to_open: Cell<bool>,
    opens_another: Cell<bool>,
}

impl Cipher for Keychain {
    fn seal(&self, text: Secret) -> LocalBoxFuture<'static, Result<String, String>> {
        let sealed = if self.refuses_to_seal.get() { Err("refused".to_owned()) } else { Ok(text.expose().chars().rev().collect()) };
        Box::pin(async move { sealed })
    }

    fn open(&self, sealed: Vec<String>) -> LocalBoxFuture<'static, Vec<Option<Secret>>> {
        let (refuses, another) = (self.refuses_to_open.get(), self.opens_another.get());
        let open = |text: String| if another { create_secret() } else { Secret::from(text.chars().rev().collect::<String>()) };
        let opened = sealed.into_iter().map(|text| (!refuses).then(|| open(text))).collect();
        Box::pin(async move { opened })
    }
}

struct Office {
    folder: tempfile::TempDir,
    keychain: Keychain,
}

impl Office {
    fn new(before: Option<&Secret>) -> Self {
        let office = Self { folder: tempfile::tempdir().unwrap(), keychain: Keychain::default() };
        if let Some(before) = before {
            fs::write(office.file(), format!("{}\n", before.expose())).unwrap();
        }
        office
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join(SECRET_FILE)
    }

    fn sealed(&self) -> PathBuf {
        self.folder.path().join(SEALED_FILE)
    }

    async fn in_the_app(&self) -> (Secret, Kept) {
        keep_secret(self.folder.path(), Keeper::App(Some(&self.keychain))).await.unwrap()
    }

    async fn without_a_keyring(&self) -> (Secret, Kept) {
        keep_secret(self.folder.path(), Keeper::App(None)).await.unwrap()
    }

    async fn alone(&self) -> (Secret, Kept) {
        keep_secret(self.folder.path(), Keeper::Alone).await.unwrap()
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.folder.path()).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }
}

#[tokio::test]
async fn takes_over_the_secret_of_before_then_removes_its_file() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    for _ in 0..2 {
        assert_eq!(office.in_the_app().await, (before.clone(), Kept::Sealed));
        assert_eq!(office.names(), [SEALED_FILE]);
    }
    assert!(!fs::read_to_string(office.sealed()).unwrap().contains(before.expose()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(office.sealed()).unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[tokio::test]
async fn a_first_start_in_the_app_leaves_no_secret_in_clear() {
    let office = Office::new(None);
    let (made, kept) = office.in_the_app().await;
    assert_eq!((kept, office.names()), (Kept::Sealed, vec![SEALED_FILE.to_owned()]));
    assert_eq!(office.in_the_app().await.0, made);
}

#[tokio::test]
async fn keeps_the_file_when_the_secret_is_not_sealed_or_does_not_open_again() {
    for refuse in [
        |keychain: &Keychain| keychain.refuses_to_seal.set(true),
        |keychain: &Keychain| keychain.refuses_to_open.set(true),
        |keychain: &Keychain| {
            keychain.opens_another.set(true);
        },
    ] {
        let before = create_secret();
        let mut office = Office::new(Some(&before));
        refuse(&office.keychain);
        assert_eq!(office.in_the_app().await, (before.clone(), Kept::Refused));
        assert_eq!(office.names(), [SECRET_FILE]);
        office.keychain = Keychain::default();
        assert_eq!(office.in_the_app().await, (before, Kept::Sealed), "taken at the next start");
    }
}

#[tokio::test]
async fn keeps_the_file_when_the_sealed_one_cannot_be_written() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    let mut temporary = office.sealed().into_os_string();
    temporary.push(format!(".{}.tmp", std::process::id()));
    fs::create_dir(&temporary).unwrap();
    assert_eq!(office.in_the_app().await, (before.clone(), Kept::Refused));
    assert_eq!(stored_secret(&office.file()), Some(before));
}

#[tokio::test]
async fn a_keychain_that_does_not_open_never_replaces_the_secret() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    office.in_the_app().await;
    let sealed = fs::read(office.sealed()).unwrap();
    office.keychain.refuses_to_open.set(true);
    let (first, kept) = office.in_the_app().await;
    assert_eq!(kept, Kept::Closed);
    let (second, kept) = office.without_a_keyring().await;
    assert_eq!(kept, Kept::Closed);
    assert!(first != before && second != before && first != second, "temporary: written nowhere");
    assert_eq!((office.names(), fs::read(office.sealed()).unwrap()), (vec![SEALED_FILE.to_owned()], sealed));
    office.keychain.refuses_to_open.set(false);
    assert_eq!(office.in_the_app().await, (before, Kept::Sealed));
}

#[tokio::test]
async fn stays_in_its_file_without_the_app_or_a_keyring() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    assert_eq!(office.alone().await, (before.clone(), Kept::File));
    assert_eq!(office.without_a_keyring().await, (before, Kept::File));
    assert_eq!(office.names(), [SECRET_FILE]);
}

#[tokio::test]
async fn a_server_alone_beside_the_sealed_one_keeps_its_own_and_leaves_it_alone() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    office.in_the_app().await;
    let (own, kept) = office.alone().await;
    assert_eq!(kept, Kept::Apart);
    assert!(own != before);
    assert_eq!(office.alone().await, (own.clone(), Kept::Apart), "the same each time");
    assert_eq!(office.in_the_app().await, (before, Kept::Sealed));
    assert_eq!(stored_secret(&office.file()), Some(own.clone()));
    office.keychain.refuses_to_open.set(true);
    assert_eq!(office.in_the_app().await, (own, Kept::ClosedBesideFile));
}

#[tokio::test]
async fn removes_the_file_a_cut_left_beside_the_sealed_one() {
    let before = create_secret();
    let office = Office::new(Some(&before));
    office.in_the_app().await;
    fs::write(office.file(), before.expose()).unwrap();
    assert_eq!(office.in_the_app().await, (before, Kept::Sealed));
    assert_eq!(office.names(), [SEALED_FILE]);
}
