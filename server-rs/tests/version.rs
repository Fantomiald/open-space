use std::process::Command;

#[test]
fn prints_the_version_of_package_json() {
    let package: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
    let said = Command::new(env!("CARGO_BIN_EXE_atrium-server")).arg("--version").output().unwrap();
    assert!(said.status.success());
    assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), package["version"].as_str().unwrap());
}

#[test]
fn says_it_does_not_serve_yet_rather_than_pretending_to() {
    for args in [&[][..], &["--open"][..]] {
        let said = Command::new(env!("CARGO_BIN_EXE_atrium-server")).args(args).output().unwrap();
        assert!(!said.status.success(), "{args:?} passed");
        assert!(!said.stderr.is_empty());
    }
}
