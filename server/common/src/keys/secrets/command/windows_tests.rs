use super::*;
use crate::keys::secrets::StoreOptions;
use shared::types::SecretEntry;

fn git_bash() -> String {
    std::env::var("CLAUDE_CODE_GIT_BASH_PATH").unwrap_or_else(|_| r"C:\Program Files\Git\bin\bash.exe".to_owned())
}

async fn ran(handing: Handing, command: &[&str]) -> (String, Option<Word>) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("body.json"), "not this").unwrap();
    let store = SecretStore::new(Box::new(|_| {}), Box::new(|| 0), StoreOptions::default());
    store.set("s", &[SecretEntry { name: "KEY".to_owned(), value: Secret::from("gm-secret-value".to_owned()), scope: None }]);
    let order = Order {
        handing,
        names: vec!["KEY".to_owned()],
        command: command.iter().map(|word| (*word).to_owned()).collect(),
        bash: git_bash(),
        cwd: folder.path().to_str().unwrap().to_owned(),
        env: std::env::vars().collect(),
        input: false,
    };
    let (_tell, told) = mpsc::unbounded_channel();
    let (say, mut said) = mpsc::channel(16);
    let listen = async {
        let (mut output, mut last) = (Vec::new(), None);
        while let Some(said) = said.recv().await {
            match said {
                Said::Output(bytes) => output.extend(bytes),
                Said::Word(word) => last = Some(word),
            }
        }
        (String::from_utf8(output).unwrap(), last)
    };
    let run = async { tokio::join!(run_with_keys(&store, "s", order, told, say), listen).1 };
    tokio::time::timeout(Duration::from_secs(60), run).await.expect("the command ends")
}

#[tokio::test]
async fn git_bash_hands_each_word_over_as_it_was_given() {
    let words = ["a b", "", r#"{"a":1}"#, r#"say "hi" now"#, "it's", "*.json", "~", "@body.json", "{a,b}", "a\nb", r"C:\Users\me"];
    let command: Vec<&str> = ["printf", "[%s]"].into_iter().chain(words).collect();
    let expected: String = words.iter().map(|word| format!("[{word}]")).collect();
    assert_eq!(ran(Handing::Variables, &command).await, (expected, Some(Word::Ended(0))));
}

#[tokio::test]
async fn git_bash_gets_the_key_and_its_exit_code_is_kept() {
    let script = r#"[ "$KEY" = gm-secret-value ] && echo "key=$KEY"; exit 3"#;
    assert_eq!(ran(Handing::Variables, &["sh", "-c", script]).await, ("key=[secret]\n".to_owned(), Some(Word::Ended(3))));
    let script = r#"[ "$(cat "$KEY_FILE")" = gm-secret-value ] && cat "$KEY_FILE""#;
    assert_eq!(ran(Handing::File, &["sh", "-c", script]).await, ("[secret]".to_owned(), Some(Word::Ended(0))));
}
