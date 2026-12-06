//! End-to-end acceptance (part 1, no hardware): wizard → project on disk →
//! reopen → build → artifacts.
//!
//! Runs the real `madarforge` binary. When an AVR toolchain is present the
//! build stage compiles real firmware and the test asserts on real ELF/HEX and
//! real memory numbers; otherwise it asserts on the honest failure mode
//! (structured "tool missing" diagnostics, no fake artifacts).

use std::path::Path;
use std::process::Command;

fn bin() -> std::path::PathBuf {
    // `CARGO_BIN_EXE_<name>` is set by cargo for integration tests when the
    // package defines binaries, and resolves to the real artifact path.
    if let Some(path) = option_env!("CARGO_BIN_EXE_madarforge") {
        let p = std::path::PathBuf::from(path);
        if p.is_file() {
            return p;
        }
    }
    let mut path = std::env::current_exe().expect("test exe path");
    path.pop(); // deps/
    if path.ends_with("deps") {
        path.pop();
    }
    path.join("madarforge")
}

fn run(args: &[&str], cwd: &Path) -> (i32, String, String) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run madarforge");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn have_avr_gcc() -> bool {
    which("avr-gcc").is_some()
}

fn which(program: &str) -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|p| p.join(program))
        .find(|p| p.is_file())
}

#[test]
fn devices_command_lists_verified_mcus() {
    let dir = tempfile::tempdir().unwrap();
    let (code, stdout, _) = run(&["devices"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("atmega328p"));
    assert!(stdout.contains("attiny85"));
    assert!(!stdout.contains("atmega9999"));
}

#[test]
fn templates_are_gated_per_device() {
    let dir = tempfile::tempdir().unwrap();
    let (code, stdout, _) = run(&["templates", "--device", "attiny85"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("[x] blink"));
    assert!(stdout.contains("[ ] uart"), "uart must not be offered on attiny85: {stdout}");
}

#[test]
fn wizard_creates_reopenable_project() {
    let dir = tempfile::tempdir().unwrap();
    let (code, stdout, stderr) = run(
        &["new", "blink", "--device", "atmega328p", "--template", "blink", "--dir", "."],
        dir.path(),
    );
    assert_eq!(code, 0, "stdout={stdout} stderr={stderr}");
    let project = dir.path().join("blink");
    assert!(project.join("madarforge.toml").is_file());
    assert!(project.join("src/main.c").is_file());
    assert!(project.join("build").is_dir());
    let main = std::fs::read_to_string(project.join("src/main.c")).unwrap();
    assert!(main.contains("DDB5"), "blink must toggle PB5: {main}");

    // The project must round-trip through the library loader too.
    let reopened = madarforge_core::Project::open(&project).unwrap();
    assert_eq!(reopened.file.project.name, "blink");
    assert_eq!(reopened.file.project.mcu, "atmega328p");
    assert_eq!(reopened.file.project.clock_hz, 16_000_000);
}

#[test]
fn doctor_never_claims_absent_tools() {
    let dir = tempfile::tempdir().unwrap();
    let (code, stdout, _) = run(&["doctor"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("avr-gcc"));
    // In this environment some tools may be missing; if avr-gcc is absent the
    // report must say missing, never "ready".
    if !have_avr_gcc() {
        assert!(stdout.contains("[missing] avr-gcc") || stdout.contains("[broken] avr-gcc"));
        assert!(stdout.contains("build: no"));
    }
}

#[test]
fn build_produces_real_artifacts_or_structured_missing_tool_error() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run(
        &["new", "blink", "--device", "atmega328p", "--template", "blink", "--dir", "."],
        dir.path(),
    );
    assert_eq!(code, 0, "{stderr}");
    let project = dir.path().join("blink");
    let (code, stdout, stderr) = run(&["build", "blink"], dir.path());
    if have_avr_gcc() {
        assert_eq!(code, 0, "build must succeed with real toolchain;\nstdout={stdout}\nstderr={stderr}");
        assert!(stdout.contains("status: OK"), "{stdout}");
        assert!(project.join("build/blink.hex").is_file());
        assert!(project.join("build/blink.elf").is_file());
        assert!(stdout.contains("flash:"), "memory report expected: {stdout}");
        let hex = std::fs::read_to_string(project.join("build/blink.hex")).unwrap();
        // Real Intel HEX from avr-objcopy
        assert!(hex.contains(":10000000"));
        assert!(hex.trim_end().ends_with(":00000001FF"));
    } else {
        assert_eq!(code, 1);
        let combined = format!("{stdout}{stderr}");
        assert!(
            combined.contains("avr-gcc") && combined.contains("not found"),
            "must explain the missing tool: {combined}"
        );
        assert!(!project.join("build/blink.hex").exists());
    }
}

#[test]
fn invalid_device_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run(
        &["new", "x", "--device", "stm32f103", "--dir", "."],
        dir.path(),
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("unknown device") || stderr.contains("unsupported"));
    assert!(!dir.path().join("x").exists());
}

#[test]
fn unsupported_template_for_device_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (code, _, stderr) = run(
        &["new", "x", "--device", "attiny85", "--template", "uart", "--dir", "."],
        dir.path(),
    );
    assert_eq!(code, 1);
    assert!(stderr.to_lowercase().contains("not supported") || stderr.contains("unsupported"));
}
