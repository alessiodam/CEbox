use crate::disassembler::Kind;

const REGISTERS: [&str; 16] = [
    "r0", "r1", "r2", "r3", "r4", "r5", "r6", "r7", "r8", "r9", "r10", "r11", "r12", "sp", "lr",
    "pc",
];
const CONDITIONS: [&str; 14] = [
    "eq", "ne", "cs", "cc", "mi", "pl", "vs", "vc", "hi", "ls", "ge", "lt", "gt", "le",
];
const OPERATIONS: [&str; 16] = [
    "ands", "eors", "lsls", "lsrs", "asrs", "adcs", "sbcs", "rors", "tst", "rsbs", "cmp", "cmn",
    "orrs", "muls", "bics", "mvns",
];
const HINTS: [&str; 5] = ["nop", "yield", "wfe", "wfi", "sev"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArmInstruction {
    pub address: u32,
    pub length: u8,
    pub text: String,
    pub kind: Kind,
}

fn low(opcode: u32, shift: u32) -> &'static str {
    REGISTERS[(opcode >> shift & 7) as usize]
}

fn sign_extend(value: u32, bits: u32) -> u32 {
    let shift = 32 - bits;
    ((value << shift) as i32 >> shift) as u32
}

fn register_list(list: u32, extra: Option<&str>) -> String {
    let mut parts = Vec::new();
    let mut index = 0;
    while index < 8 {
        if list >> index & 1 == 0 {
            index += 1;
            continue;
        }
        let first = index;
        while index < 8 && list >> index & 1 != 0 {
            index += 1;
        }
        parts.push(if index - first > 1 {
            format!("r{first}-r{}", index - 1)
        } else {
            format!("r{first}")
        });
    }
    parts.extend(extra.map(str::to_string));
    format!("{{{}}}", parts.join(", "))
}

struct Decoder<'a> {
    read: &'a dyn Fn(u32) -> u16,
    address: u32,
}

impl Decoder<'_> {
    fn base(&self) -> u32 {
        self.address.wrapping_add(4)
    }

    fn decode(&self, opcode: u32) -> Option<(String, Kind)> {
        let normal = |text: String| Some((text, Kind::Normal));
        match opcode >> 12 {
            0x0 | 0x1 => normal(shift_or_add(opcode)),
            0x2 | 0x3 => {
                let name = ["movs", "cmp", "adds", "subs"][(opcode >> 11 & 3) as usize];
                normal(format!("{name} {}, #{}", low(opcode, 8), opcode & 0xFF))
            }
            0x4 => self.register_group(opcode),
            0x5 => {
                let name = [
                    "str", "strh", "strb", "ldrsb", "ldr", "ldrh", "ldrb", "ldrsh",
                ][(opcode >> 9 & 7) as usize];
                normal(format!(
                    "{name} {}, [{}, {}]",
                    low(opcode, 0),
                    low(opcode, 3),
                    low(opcode, 6)
                ))
            }
            0x6..=0x8 => {
                let (suffix, size) = match opcode >> 12 {
                    0x6 => ("", 4),
                    0x7 => ("b", 1),
                    _ => ("h", 2),
                };
                let name = if opcode & 0x800 == 0 { "str" } else { "ldr" };
                normal(format!(
                    "{name}{suffix} {}, [{}, #{}]",
                    low(opcode, 0),
                    low(opcode, 3),
                    (opcode >> 6 & 0x1F) * size
                ))
            }
            0x9 => {
                let name = if opcode & 0x800 == 0 { "str" } else { "ldr" };
                let offset = (opcode & 0xFF) * 4;
                normal(format!("{name} {}, [sp, #{offset}]", low(opcode, 8)))
            }
            0xA => {
                let offset = (opcode & 0xFF) * 4;
                normal(if opcode & 0x800 == 0 {
                    let target = (self.base() & !3).wrapping_add(offset);
                    format!("adr {}, {target:08X}", low(opcode, 8))
                } else {
                    format!("add {}, sp, #{offset}", low(opcode, 8))
                })
            }
            0xB => miscellaneous(opcode),
            0xC => {
                let base = opcode >> 8 & 7;
                let list = opcode & 0xFF;
                let loading = opcode & 0x800 != 0;
                let name = if loading { "ldmia" } else { "stmia" };
                let mark = if loading && list >> base & 1 != 0 {
                    ""
                } else {
                    "!"
                };
                normal(format!(
                    "{name} r{base}{mark}, {}",
                    register_list(list, None)
                ))
            }
            0xD => match opcode >> 8 & 0xF {
                0xE => None,
                0xF => normal(format!("svc #{}", opcode & 0xFF)),
                condition => {
                    let offset = sign_extend((opcode & 0xFF) << 1, 9);
                    let target = self.base().wrapping_add(offset);
                    let name = CONDITIONS[condition as usize];
                    Some((format!("b{name} {target:08X}"), Kind::Jump(Some(target))))
                }
            },
            0xE if opcode & 0x800 == 0 => {
                let offset = sign_extend((opcode & 0x7FF) << 1, 12);
                let target = self.base().wrapping_add(offset);
                Some((format!("b {target:08X}"), Kind::Jump(Some(target))))
            }
            _ => None,
        }
    }

    fn register_group(&self, opcode: u32) -> Option<(String, Kind)> {
        if opcode & 0x800 != 0 {
            let address = (self.base() & !3).wrapping_add((opcode & 0xFF) * 4);
            let value = u32::from((self.read)(address))
                | u32::from((self.read)(address.wrapping_add(2))) << 16;
            let text = format!("ldr {}, [{address:08X}] ; {value:08X}", low(opcode, 8));
            return Some((text, Kind::Normal));
        }
        if opcode & 0x400 == 0 {
            let name = OPERATIONS[(opcode >> 6 & 0xF) as usize];
            let end = if name == "rsbs" { ", #0" } else { "" };
            let text = format!("{name} {}, {}{end}", low(opcode, 0), low(opcode, 3));
            return Some((text, Kind::Normal));
        }
        let source = REGISTERS[(opcode >> 3 & 0xF) as usize];
        let target = REGISTERS[(opcode & 7 | opcode >> 4 & 8) as usize];
        let name = match opcode >> 8 & 3 {
            0 => "add",
            1 => "cmp",
            2 => "mov",
            _ if opcode & 7 != 0 => return None,
            _ if opcode & 0x80 != 0 => return Some((format!("blx {source}"), Kind::Call(None))),
            _ if source == "lr" => return Some(("bx lr".to_string(), Kind::Return)),
            _ => return Some((format!("bx {source}"), Kind::Jump(None))),
        };
        let kind = if target == "pc" && name != "cmp" {
            Kind::Jump(None)
        } else {
            Kind::Normal
        };
        Some((format!("{name} {target}, {source}"), kind))
    }

    fn wide(&self, first: u32, second: u32) -> Option<(String, Kind)> {
        if second & 0xD000 == 0xD000 {
            let sign = first >> 10 & 1;
            let high = !(second >> 13 ^ sign) & 1;
            let middle = !(second >> 11 ^ sign) & 1;
            let offset = sign_extend(
                sign << 24
                    | high << 23
                    | middle << 22
                    | (first & 0x3FF) << 12
                    | (second & 0x7FF) << 1,
                25,
            );
            let target = self.base().wrapping_add(offset);
            return Some((format!("bl {target:08X}"), Kind::Call(Some(target))));
        }
        let special = match second & 0xFF {
            0 => "apsr",
            1 => "iapsr",
            2 => "eapsr",
            3 => "xpsr",
            5 => "ipsr",
            6 => "epsr",
            7 => "iepsr",
            8 => "msp",
            9 => "psp",
            16 => "primask",
            20 => "control",
            _ => "?",
        };
        let text = match (first, second >> 12) {
            (0xF380..=0xF38F, 0x8) => {
                format!("msr {special}, {}", REGISTERS[(first & 0xF) as usize])
            }
            (0xF3EF, 0x8) => format!("mrs {}, {special}", REGISTERS[(second >> 8 & 0xF) as usize]),
            (0xF3BF, 0x8) => match second >> 4 & 0xF {
                4 => "dsb".to_string(),
                5 => "dmb".to_string(),
                6 => "isb".to_string(),
                _ => return None,
            },
            _ => return None,
        };
        Some((text, Kind::Normal))
    }
}

fn shift_or_add(opcode: u32) -> String {
    let target = low(opcode, 0);
    let source = low(opcode, 3);
    let amount = opcode >> 6 & 0x1F;
    let right_amount = if amount == 0 { 32 } else { amount };
    match opcode >> 11 {
        0 if amount == 0 => format!("movs {target}, {source}"),
        0 => format!("lsls {target}, {source}, #{amount}"),
        1 => format!("lsrs {target}, {source}, #{right_amount}"),
        2 => format!("asrs {target}, {source}, #{right_amount}"),
        _ => {
            let name = if opcode & 0x200 == 0 { "adds" } else { "subs" };
            if opcode & 0x400 == 0 {
                format!("{name} {target}, {source}, {}", low(opcode, 6))
            } else {
                format!("{name} {target}, {source}, #{}", opcode >> 6 & 7)
            }
        }
    }
}

fn miscellaneous(opcode: u32) -> Option<(String, Kind)> {
    let pair = |name: &str| format!("{name} {}, {}", low(opcode, 0), low(opcode, 3));
    let text = match opcode >> 6 & 0x3F {
        0x00..=0x01 => format!("add sp, #{}", (opcode & 0x7F) * 4),
        0x02..=0x03 => format!("sub sp, #{}", (opcode & 0x7F) * 4),
        0x08 => pair("sxth"),
        0x09 => pair("sxtb"),
        0x0A => pair("uxth"),
        0x0B => pair("uxtb"),
        0x10..=0x17 => {
            let link = (opcode & 0x100 != 0).then_some("lr");
            format!("push {}", register_list(opcode & 0xFF, link))
        }
        0x19 if opcode == 0xB662 => "cpsie i".to_string(),
        0x19 if opcode == 0xB672 => "cpsid i".to_string(),
        0x28 => pair("rev"),
        0x29 => pair("rev16"),
        0x2B => pair("revsh"),
        0x30..=0x37 => {
            let returns = opcode & 0x100 != 0;
            let list = register_list(opcode & 0xFF, returns.then_some("pc"));
            let kind = if returns { Kind::Return } else { Kind::Normal };
            return Some((format!("pop {list}"), kind));
        }
        0x38..=0x3B => return Some((format!("bkpt #{}", opcode & 0xFF), Kind::Trap)),
        0x3C..=0x3F if opcode & 0xF == 0 => HINTS.get((opcode >> 4 & 0xF) as usize)?.to_string(),
        _ => return None,
    };
    Some((text, Kind::Normal))
}

pub fn disassemble_arm(read: &dyn Fn(u32) -> u16, address: u32) -> ArmInstruction {
    let address = address & !1;
    let opcode = u32::from(read(address));
    let decoder = Decoder { read, address };
    let wide = opcode >> 11 == 0x1E;
    let decoded = if wide {
        decoder.wide(opcode, u32::from(read(address.wrapping_add(2))))
    } else {
        decoder.decode(opcode)
    };
    let length = if wide && decoded.is_some() { 4 } else { 2 };
    let (text, kind) = decoded.unwrap_or_else(|| (format!(".hword {opcode:04X}"), Kind::Trap));
    ArmInstruction {
        address,
        length,
        text,
        kind,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &[u16]) -> String {
        let read = |address: u32| words.get(address as usize / 2).copied().unwrap_or(0);
        disassemble_arm(&read, 0).text
    }

    #[test]
    fn common_instructions_read_like_assembly() {
        assert_eq!(text(&[0x2005]), "movs r0, #5");
        assert_eq!(text(&[0xB5F0]), "push {r4-r7, lr}");
        assert_eq!(text(&[0xBD13]), "pop {r0-r1, r4, pc}");
        assert_eq!(text(&[0x4770]), "bx lr");
        assert_eq!(text(&[0xD1FE]), "bne 00000000");
        assert_eq!(text(&[0xF000, 0xF801]), "bl 00000006");
        assert_eq!(
            text(&[0x4801, 0, 0, 0, 0x5678, 0x1234]),
            "ldr r0, [00000008] ; 12345678"
        );
        assert_eq!(text(&[0xF3EF, 0x8310]), "mrs r3, primask");
        assert_eq!(text(&[0xDE00]), ".hword DE00");
    }

    #[test]
    fn every_halfword_pair_decodes() {
        for first in 0..=u16::MAX {
            for second in [0, 0x8000, 0x8F4F, 0xD000, 0xF800, u16::MAX] {
                let read = |address: u32| if address & 2 == 0 { first } else { second };
                assert!(!disassemble_arm(&read, 0).text.is_empty());
            }
        }
    }
}
