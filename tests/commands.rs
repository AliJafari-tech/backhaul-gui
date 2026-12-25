use std::{
    fs,
    process::{Command, Output},
};

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_jafar-tunnel"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_and_version_are_noninteractive() {
    let output = cli(&["--help"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("doctor"));
    let output = cli(&["--version"]);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("jafar-tunnel {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_commands_and_malformed_configs_return_one_and_hide_secrets() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap();
    fs::write(path, "[server]\ntoken='very-secret").unwrap();
    for args in [
        &["unknown"][..],
        &["validate", path],
        &["status", "../invalid"],
        &["logs", "name", "--lines", "-1"],
    ] {
        let out = cli(args);
        assert_eq!(out.status.code(), Some(1));
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("very-secret"));
    }
}

#[test]
fn validates_without_touching_input_or_requiring_systemd() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap();
    let data = "[client]\nremote_addr='[::1]:31460'\ntransport='tcp'\ntoken='secret'";
    fs::write(path, data).unwrap();
    let output = cli(&["validate", path]);
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stdout).contains("secret"));
    assert_eq!(fs::read_to_string(path).unwrap(), data);
}

#[test]
fn address_discovery_is_local_by_default_and_can_disable_external_queries() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("queried");
    for (name, script) in [
        (
            "ip",
            r#"echo '[{"ifname":"enp4s0","flags":["UP"],"addr_info":[{"local":"10.0.0.2","scope":"global"}]}]'"#,
        ),
        (
            "curl",
            r#"echo queried > "$MARKER"
echo 8.8.8.8"#,
        ),
    ] {
        let path = dir.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    for (public, disabled) in [(false, false), (true, true), (true, false)] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_jafar-tunnel"));
        command
            .env("PATH", dir.path())
            .env("MARKER", &marker)
            .env_remove("JFR_NO_PUBLIC_IP")
            .arg("addresses");
        if disabled {
            command.env("JFR_NO_PUBLIC_IP", "1");
        }
        if public {
            command.arg("--public");
        }
        let result = command.arg("--json").output().unwrap();
        assert!(result.status.success());
        let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(data["local"][0], "10.0.0.2");
        assert_eq!(marker.exists(), public && !disabled);
        assert_eq!(
            data["public_ipv4"].as_str(),
            (public && !disabled).then_some("8.8.8.8")
        );
    }
}

#[test]
fn validation_json_distinguishes_warnings_from_errors_without_leaking_input() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap();
    let base = "[client]\nremote_addr='host:31460'\ntransport='tcp'\ntoken='very-secret'\n";
    for (field, valid) in [
        ("connection_pool=0", true),
        ("heartbeat=40", true),
        ("connection_pool='very-secret'", false),
        ("web_port=65536", false),
        ("bad='very-secret", false),
    ] {
        fs::write(path, format!("{base}{field}")).unwrap();
        let result = cli(&["validate", path, "--json"]);
        assert_eq!(result.status.code(), Some(if valid { 0 } else { 1 }));
        for data in [&result.stdout, &result.stderr] {
            assert!(!String::from_utf8_lossy(data).contains("very-secret"));
        }
        let data: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(data["valid"], valid);
        if valid {
            assert_eq!(data["warnings"].as_array().unwrap().len(), 1);
        } else {
            assert!(data["error"].is_string());
        }
    }
}

#[test]
fn checks_server_forwarding_before_install_and_omits_raw_mappings() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap();
    for (rules, expected) in [
        ("'443','8000-8100=9000','127.0.0.1:808=8080'", None),
        ("'8080','8070-8090'", Some("overlap")),
        ("'31000-32000'", Some("server listen port")),
        ("'443=private-secret:0'", Some("rule 1")),
        ("'443',42", Some("array of strings")),
    ] {
        let text = format!("[server]\nbind_addr='[::]:31460'\ntransport='tcp'\nports=[{rules}]\n");
        fs::write(path, &text).unwrap();
        let result = cli(&["validate", path, "--json"]);
        let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(json["valid"], expected.is_none());
        assert_eq!(result.status.success(), expected.is_none());
        if let Some(reason) = expected {
            assert!(json["error"].as_str().unwrap().contains(reason));
        }
        assert!(!json.to_string().contains("private-secret"));
        assert!(!String::from_utf8_lossy(&result.stderr).contains("private-secret"));
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
}
