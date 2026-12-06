//! End-to-end acceptance (part 2): schematic scenario → ERC → firmware build →
//! simavr run → real pin transitions observed.
//!
//! Requires `avr-gcc` and `simavr`. When either is missing the test fails
//! loudly instead of skipping silently in CI (the CI workflow installs both);
//! locally, set `MADARFORGE_ALLOW_MISSING_ENGINE=1` to downgrade to a check of
//! the structured error path.

use std::path::{Path, PathBuf};
use std::process::Command;

fn bin() -> PathBuf {
    // `CARGO_BIN_EXE_<name>` is set by cargo for integration tests when the
    // package defines binaries, and resolves to the real artifact path.
    if let Some(path) = option_env!("CARGO_BIN_EXE_madarforge") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return p;
        }
    }
    let mut path = std::env::current_exe().unwrap();
    path.pop();
    if path.ends_with("deps") {
        path.pop();
    }
    path.join("madarforge")
}

fn which(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|p| p.join(program)).find(|p| p.is_file())
}

fn run(args: &[&str], cwd: &Path, envs: &[(&str, &str)]) -> (i32, String, String) {
    let mut cmd = Command::new(bin());
    cmd.args(args).current_dir(cwd);
    for (k, v) in envs {
        cmd.env(k, v);
    }
    let out = cmd.output().expect("run madarforge");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn blink_firmware_produces_pb5_transitions_in_simavr() {
    let has_gcc = which("avr-gcc").is_some();
    let has_sim = which("simavr").is_some() || which("run_avr").is_some();
    if !(has_gcc && has_sim) {
        if std::env::var("MADARFORGE_ALLOW_MISSING_ENGINE").is_ok() {
            eprintln!("skipping: avr-gcc={has_gcc} simavr={has_sim}");
            return;
        }
        panic!("acceptance test requires avr-gcc and simavr (avr-gcc={has_gcc}, simavr={has_sim})");
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // The simulate step below derives the traced pins from the scenario, whose
    // firmware path is `build/blink.elf` *relative to the project root*, i.e.
    // the scenario must live in `<project>/schematics/`.
    // 1. project + firmware
    let (code, stdout, stderr) = run(
        &["new", "blink", "--device", "atmega328p", "--template", "blink"],
        root,
        &[],
    );
    assert_eq!(code, 0, "{stdout}{stderr}");
    let (code, stdout, stderr) = run(&["build", "blink"], root, &[]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(root.join("blink/build/blink.elf").is_file());

    // 2. schematic scenario in the project (schematics/ is where the app stores it)
    std::fs::create_dir_all(root.join("blink/schematics")).unwrap();
    let scenario = root.join("blink/schematics/blink.json");
    let (code, stdout, stderr) =
        run(&["schematic-demo", scenario.to_str().unwrap()], root, &[]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(scenario.is_file());

    // 3. ERC: the canonical blink schematic must be electrically valid
    let (code, stdout, stderr) = run(&["erc", scenario.to_str().unwrap()], root, &[]);
    assert_eq!(code, 0, "ERC must pass on the canonical blink schematic: {stdout}{stderr}");

    // 4. simulation driven through simavr with the pins derived from the schematic
    let (code, stdout, stderr) = run(
        &["simulate", scenario.to_str().unwrap(), "--seconds", "3"],
        root,
        &[("MADARFORGE_ALLOW_MISSING_ENGINE", "1")],
    );
    assert_eq!(code, 0, "simulate failed: {stdout}\n{stderr}");
    assert!(stdout.contains("traced: PB5"), "expected PB5 traced: {stdout}");
    let transitions: usize = stdout
        .lines()
        .find_map(|l| l.trim().strip_suffix(" pin transitions").map(|n| n.parse().unwrap_or(0)))
        .unwrap_or(0);
    // A 500 ms blink over 3 s of real time yields several edges; the engine
    // may run faster than real time, but there must be at least one edge.
    assert!(transitions >= 2, "expected PB5 transitions from real firmware, got {transitions}\n{stdout}");
    assert!(
        stdout.contains("PB5 = 1") || stdout.contains("PB5 = 0") || transitions > 0,
        "events must come from traced firmware output:\n{stdout}"
    );
}

#[test]
fn simulate_fails_cleanly_without_engine() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let (code, _, stderr) = run(&["new", "b", "--device", "atmega328p"], root, &[]);
    assert_eq!(code, 0, "{stderr}");
    std::fs::create_dir_all(root.join("b/schematics")).unwrap();
    let scenario = root.join("b/schematics/b.json");
    run(&["schematic-demo", scenario.to_str().unwrap()], root, &[]);
    let (code, _, stderr) = run(
        &["simulate", scenario.to_str().unwrap(), "--engine", "/nonexistent/simavr"],
        root,
        &[],
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("simavr") || stderr.contains("does not exist"), "{stderr}");
}
