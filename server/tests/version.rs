use std::process::Command;

#[test]
fn prints_the_version_of_package_json() {
    let package: serde_json::Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
    let said = Command::new(env!("CARGO_BIN_EXE_snowkite-server")).arg("--version").output().unwrap();
    assert!(said.status.success());
    assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), package["version"].as_str().unwrap());
}
