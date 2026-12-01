use std::{env, path::PathBuf, process::Command};

const DEFAULT_ROM: &str = "/home/alessio/Projects/TI84PlusCE/ROM/rom_5.4.0034.rom";

#[test]
fn example_tests_pass_against_the_real_rom() {
    let rom = env::var("CEBOX_ROM").unwrap_or_else(|_| DEFAULT_ROM.to_string());
    if !PathBuf::from(&rom).exists() {
        eprintln!("skipped: no rom at {rom}");
        return;
    }
    let artifacts = env::temp_dir().join(format!("cebox-examples-{}", std::process::id()));
    let report = artifacts.join("report.json");
    let output = Command::new(env!("CARGO_BIN_EXE_cebox"))
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
        .args(["test", "examples/tests", "--rom", &rom, "--artifacts"])
        .arg(&artifacts)
        .arg("--json")
        .arg(&report)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = std::fs::read_to_string(&report).unwrap();
    assert!(report.contains("\"failed\": 0"), "{report}");
    assert!(!report.contains("\"passed\": 0"), "{report}");
}
