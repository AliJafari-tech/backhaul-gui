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

#[test]
fn inspects_private_link_files_without_printing_credentials() {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_str().unwrap();
    let payload = serde_json::json!({"version":1,"name":"edge","remote_addr":"[2001:db8::1]:443","transport":"wss","token":"very-secret","preset":"fast"});
    for (field, replacement) in [
        ("version", serde_json::json!(1)),
        ("version", serde_json::json!("very-secret")),
        ("token", serde_json::json!("very-secret\u{0}")),
        ("token", serde_json::json!(" ")),
        ("name", serde_json::json!("../very-secret")),
    ] {
        let mut data = payload.clone();
        data[field] = replacement;
        let encoded = URL_SAFE_NO_PAD.encode(data.to_string());
        let text = format!("│jfr-tunnel://{}│\n│{}│\n", &encoded[..20], &encoded[20..]);
        fs::write(path, &text).unwrap();
        let valid = data == payload;
        for args in [
            vec!["inspect-link", path],
            vec!["inspect-link", path, "--json"],
        ] {
            let out = cli(&args);
            assert_eq!(out.status.code(), Some(if valid { 0 } else { 1 }));
            for stream in [&out.stdout, &out.stderr] {
                let output = String::from_utf8_lossy(stream);
                assert!(
                    !output.contains("very-secret")
                        && !output.contains("jfr-tunnel://")
                        && !output.contains(&encoded)
                );
            }
            if args.len() == 3 {
                let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
                assert_eq!(result["valid"], valid);
                if valid {
                    assert_eq!(result["endpoint"], "[2001:db8::1]:443");
                    assert!(result.get("token").is_none());
                }
            }
        }
        assert_eq!(fs::read_to_string(path).unwrap(), text);
    }
}

#[test]
fn rejects_public_oversize_and_non_regular_setup_files() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let dir = tempfile::tempdir().unwrap();
    let file = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let alias = dir.path().join("alias");
    symlink(file.path(), &alias).unwrap();
    let reject = |path: &std::path::Path, reason: &str| {
        let out = cli(&["inspect-link", path.to_str().unwrap(), "--json"]);
        assert_eq!(out.status.code(), Some(1));
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(report["error"].as_str().unwrap().contains(reason));
    };
    reject(&alias, "symbolic link");
    reject(dir.path(), "regular");
    fs::write(file.path(), vec![b' '; 65537]).unwrap();
    reject(file.path(), "64 KiB");
    fs::set_permissions(file.path(), fs::Permissions::from_mode(0o644)).unwrap();
    reject(file.path(), "0600");
}

#[test]
fn checks_peer_files_offline_and_distinguishes_findings_from_read_errors() {
    let dir = tempfile::tempdir().unwrap();
    let server = dir.path().join("server.toml");
    let client = dir.path().join("client.toml");
    let server = server.to_str().unwrap();
    let client = client.to_str().unwrap();
    let base = "[client]\nremote_addr='example.org:443'\ntransport='tcp'\ntoken='very-secret'";
    fs::write(
        server,
        "[server]\nbind_addr=':31460'\ntransport='tcp'\ntoken='very-secret'",
    )
    .unwrap();
    for (data, code) in [
        (None, 1),
        (Some(base.to_owned()), 0),
        (Some(base.replace("very-secret", "other-secret")), 2),
        (Some("[client]\ntoken='very-secret".into()), 2),
    ] {
        if let Some(text) = &data {
            fs::write(client, text).unwrap();
        }
        let out = cli(&["check-pair", server, client, "--json"]);
        assert_eq!(out.status.code(), Some(code));
        let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["ok"], code == 0);
        if code == 0 {
            assert!(result["warnings"][0].as_str().unwrap().contains("NAT"));
        }
        for stream in [&out.stdout, &out.stderr] {
            let text = String::from_utf8_lossy(stream);
            assert!(!text.contains("secret") && !text.contains("example.org"));
        }
        assert_eq!(fs::read_to_string(client).ok(), data);
    }
}

#[test]
fn command_help_precedes_any_service_or_file_access() {
    for topic in ["restart", "logs", "import-archive", "watch", "completion"] {
        let direct = cli(&[topic, "--help"]);
        let help = cli(&["help", topic]);
        assert!(direct.status.success() && help.status.success());
        assert_eq!(direct.stdout, help.stdout);
        let text = String::from_utf8(direct.stdout).unwrap();
        assert!(text.contains(&format!("Usage: jafar-tunnel {topic}")));
    }
    assert!(String::from_utf8(cli(&["logs", "-h"]).stdout)
        .unwrap()
        .contains("--since-minutes"));
    assert_eq!(cli(&["help", "unknown"]).status.code(), Some(1));
}

#[test]
fn generated_bash_completion_handles_names_options_and_files_without_services() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let output = cli(&["completion", "bash"]);
    assert!(output.status.success());
    let script = String::from_utf8(output.stdout)
        .unwrap()
        .replace("/opt/jafar-tunnel/configs/", "./");
    fs::write(root.join("completion.bash"), script).unwrap();
    fs::write(root.join("edge-one.toml"), "token='secret'").unwrap();
    fs::write(root.join("invalid--name.toml"), "").unwrap();
    fs::write(root.join("two words.link"), "").unwrap();
    symlink("edge-one.toml", root.join("alias.toml")).unwrap();
    let bash = Command::new("bash")
        .args([
            "--noprofile",
            "--norc",
            "-c",
            r#"
        set -eu
        source ./completion.bash
        PATH=/nonexistent
        check() {
            local expected=$1
            shift
            COMP_WORDS=(jafar-tunnel "$@")
            COMP_CWORD=$(( ${#COMP_WORDS[@]} - 1 ))
            _jafar_tunnel_complete
            [[ "${COMPREPLY[*]}" == "$expected" ]] || {
                printf 'Expected %s, got %s\n' "$expected" "${COMPREPLY[*]}" >&2
                exit 1
            }
        }
        check 'backup-all' backup-a
        check 'edge-one' restart ''
        check 'warning' logs edge-one --priority w
        check '' logs edge-one --boot --b
        check 'fast' export-link edge-one host : 443 f
        check 'two words.link' inspect-link two
        check '--dry-run' restore edge-one 123 --
        check '--json' restore-archive edge-one backup.tar.gz --dry-run --
        check 'udp' suggest-port u
        check '' addresses --json --
        check '--json' addresses --public --
        check '--json' --help --j
        check 'bash' completion ''
    "#,
        ])
        .current_dir(root)
        .env_remove("BASH_ENV")
        .output()
        .unwrap();
    assert!(
        bash.status.success(),
        "{}",
        String::from_utf8_lossy(&bash.stderr)
    );
}

#[test]
fn failed_configuration_previews_emit_one_json_error_and_never_echo_inputs() {
    for command in ["apply", "restore", "restore-archive", "import-archive"] {
        for args in [
            vec![
                command,
                "../secret-name",
                "private-input",
                "--dry-run",
                "--json",
            ],
            vec![command, "edge", "--dry-run", "--json"],
            vec![command, "edge", "private-input", "--json"],
            vec![command, "edge", "private-input", "--json", "--dry-run"],
            vec![command, "--json"],
        ] {
            let output = cli(&args);
            assert_eq!(output.status.code(), Some(1));
            let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(report["ok"], false);
            assert!(report["error"].as_str().is_some_and(|s| !s.is_empty()));
            for stream in [&output.stdout, &output.stderr] {
                let text = String::from_utf8_lossy(stream);
                assert!(!text.contains("secret-name") && !text.contains("private-input"));
            }
        }
        let output = cli(&[command, "edge", "--dry-run"]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("before options"));
    }
}

#[test]
fn json_help_describes_the_installed_commands_without_external_tools() {
    let out = Command::new(env!("CARGO_BIN_EXE_jafar-tunnel"))
        .args(["--help", "--json"])
        .env("PATH", "/nonexistent")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(out.stderr.is_empty());
    assert_eq!(out.stdout, cli(&["help", "--json"]).stdout);
    let catalog: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(catalog["schema"], 1);
    assert_eq!(catalog["manager"], "jafar-tunnel");
    assert_eq!(catalog["version"], env!("CARGO_PKG_VERSION"));
    let commands = catalog["commands"].as_object().unwrap();
    for name in [
        "apply",
        "restore-archive",
        "watch",
        "doctor",
        "check-pair",
        "completion",
    ] {
        assert!(commands.contains_key(name));
    }
    for (name, topic) in commands {
        assert!(!name.starts_with('-'));
        let help = cli(&[name, "--help"]);
        assert!(help.status.success());
        let text = String::from_utf8(help.stdout).unwrap();
        for field in ["usage", "summary", "details"] {
            assert!(
                text.contains(topic[field].as_str().unwrap()),
                "{name} {field}"
            );
        }
    }
}
