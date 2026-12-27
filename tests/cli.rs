use std::process::Command;

#[test]
fn offline_rejects_network_commands_before_opening_a_profile() {
    for args in [vec!["add", "owner/tool"], vec!["collect", "--lang", "Rust"]] {
        let output = Command::new(env!("CARGO_BIN_EXE_tadash"))
            .arg("--offline")
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("require GitHub access"));
    }
}

#[test]
fn profile_allows_readers_but_only_one_writer() {
    let base = std::env::temp_dir().join(format!("tadash-lock-test-{}", std::process::id()));
    std::fs::create_dir(&base).unwrap();
    let dir = base.join("tadash");
    std::fs::create_dir(&dir).unwrap();
    let run = |arg: &str| {
        Command::new(env!("CARGO_BIN_EXE_tadash"))
            .env("XDG_DATA_HOME", &base)
            .arg(arg)
            .output()
            .unwrap()
    };
    let lock = std::fs::File::create(dir.join("writer.lock")).unwrap();
    lock.lock().unwrap();
    for arg in ["stats", "saved"] {
        assert!(run(arg).status.success());
    }
    for arg in ["--offline", "review"] {
        let output = run(arg);
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("another tadash session"));
    }
    drop(lock);
    assert!(!String::from_utf8_lossy(&run("review").stderr).contains("another tadash session"));
    std::fs::remove_dir_all(base).unwrap();
}
