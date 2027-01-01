use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use serde_json::{Value, json};

const ROM_SIZE: usize = 0x40_0000;
const IDLE_LOOP: [u8; 2] = [0x18, 0xFE];
const CERTIFICATE: [u8; 8] = [0x03, 0x3D, 0x05, 0x04, 0x31, 0x50, 0x04, 0x10];
const CERTIFICATE_START: usize = 0x3B_0001;
const STACK_TOP: u32 = 0x2000_8000;
const ENTRY: u32 = 0x2101;
const VECTORS_BYTES: usize = 0x100;
const COUNTER: u32 = 0x2000_0100;
const COUNTING_CODE: [u16; 6] = [0x2000, 0x4902, 0x3001, 0x6008, 0xE7FC, 0xBF00];

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let folder = env::temp_dir().join(format!("cebox-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let mut rom = vec![0xFF; ROM_SIZE];
        rom[..IDLE_LOOP.len()].copy_from_slice(&IDLE_LOOP);
        fs::write(folder.join("plain.rom"), &rom).unwrap();
        rom[CERTIFICATE_START..][..CERTIFICATE.len()].copy_from_slice(&CERTIFICATE);
        fs::write(folder.join("python.rom"), &rom).unwrap();
        let mut firmware = vec![0xFF; VECTORS_BYTES];
        firmware[..4].copy_from_slice(&STACK_TOP.to_le_bytes());
        firmware[4..8].copy_from_slice(&ENTRY.to_le_bytes());
        firmware.extend(COUNTING_CODE.iter().flat_map(|code| code.to_le_bytes()));
        firmware.extend(COUNTER.to_le_bytes());
        fs::write(folder.join("firmware.bin"), firmware).unwrap();
        Folder(folder)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn serve(folder: &Path, commands: &[(&str, Value)]) -> Vec<Value> {
    let mut server = Command::new(env!("CARGO_BIN_EXE_cebox"))
        .arg("serve")
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    for (id, (command, arguments)) in commands.iter().enumerate() {
        let request = json!({ "id": id, "command": command, "arguments": arguments });
        writeln!(input, "{request}").unwrap();
    }
    drop(input);
    let output = server.wait_with_output().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_arm_tools_debug_a_running_firmware() {
    let folder = Folder::new("arm-tools");
    let replies = serve(
        folder.path(),
        &[
            (
                "open",
                json!({ "rom": "python.rom", "no_boot": true, "arm_firmware": "firmware.bin" }),
            ),
            (
                "arm_add_breakpoint",
                json!({ "address": "$20000100", "write": true, "condition": "value == 5" }),
            ),
            ("run", json!({ "frames": 1 })),
            (
                "arm_read_memory",
                json!({ "address": "$20000100", "length": 4 }),
            ),
            ("arm_step", json!({ "count": 2 })),
            (
                "evaluate",
                json!({ "expressions": ["arm_r0", "arml[$20000100]"] }),
            ),
            ("arm_save_flash", json!({ "path": "flash.bin" })),
            ("arm_load_firmware", json!({ "path": "flash.bin" })),
            ("arm_set_register", json!({ "name": "r99", "value": 1 })),
        ],
    );
    let results: Vec<&Value> = replies.iter().map(|reply| &reply["result"]).collect();
    assert_eq!(results[0]["coprocessor"]["mode"], "running", "{replies:?}");
    assert_eq!(results[2]["stopped"], "arm_watchpoint", "{replies:?}");
    assert_eq!(results[2]["address"], "20000100");
    assert_eq!(results[3]["hex"], "05000000");
    assert_eq!(results[4]["stopped"], "arm_step");
    assert_eq!(results[5]["results"][0]["value"], 6);
    assert_eq!(results[5]["results"][1]["value"], 5);
    assert_eq!(results[7]["firmware"], true, "{replies:?}");
    assert!(replies[8]["error"].is_string(), "{replies:?}");
}

#[test]
fn other_calculators_report_that_there_is_no_coprocessor() {
    let folder = Folder::new("arm-absent");
    let replies = serve(
        folder.path(),
        &[
            ("open", json!({ "rom": "plain.rom", "no_boot": true })),
            ("arm_status", json!({})),
            ("arm_step", json!({})),
            ("arm_load_firmware", json!({ "path": "firmware.bin" })),
        ],
    );
    assert!(replies[0]["result"]["coprocessor"].is_null());
    for reply in &replies[1..] {
        let error = reply["error"].as_str().unwrap();
        assert!(error.contains("coprocessor"), "{error}");
    }
}

#[test]
fn lua_scripts_reach_the_coprocessor() {
    let folder = Folder::new("arm-lua");
    let script = r#"
local calc = cebox.open{rom = "python.rom", boot = false}
assert(calc:has_arm() and not calc:arm_status().firmware)
calc:arm_load_firmware("firmware.bin")
local id = calc:arm_breakpoint{address = 0x2106, condition = "arm_r0 == 3"}
assert(calc:run{frames = 1}.reason == "arm_breakpoint")
assert(calc:arm_registers().pc == 0x2106)
assert(calc:arm_remove_breakpoint(id))
calc:arm_set_register("r0", 100)
calc:arm_step("into", 2)
assert(string.unpack("<I4", calc:arm_memory(0x20000100, 4)) == 100)
calc:arm_poke(0x2106, "\0\222")
calc:arm_stop_on{fault = true}
assert(calc:run{frames = 1}.reason == "arm_fault")
assert(calc:arm_status().faults == 1)
print("done")
"#;
    fs::write(folder.path().join("arm.lua"), script).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cebox"))
        .current_dir(folder.path())
        .args(["script", "arm.lua", "--rom", "python.rom"])
        .output()
        .unwrap();
    assert!(
        output.status.success() && output.stdout.ends_with(b"done\n"),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
