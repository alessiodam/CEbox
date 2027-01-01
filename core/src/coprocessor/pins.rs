const DIRECTION: usize = 0;
const OUTPUT: usize = 4;
const INPUT: u32 = 0x20;
const CONTROL: usize = 9;
const WRITE_CONFIGURATION: u32 = 0x28;
const MULTIPLEX: usize = 12;
const CONFIGURATION: usize = 16;
const PINS: usize = 32;
const PULL_ENABLE: u8 = 1 << 2;
const WRITE_MULTIPLEX: u32 = 1 << 28;
const WRITE_PINS: u32 = 1 << 30;
const UPPER_HALF: u32 = 1 << 31;

fn configuration(words: &[u32], pin: usize) -> u8 {
    (words[CONFIGURATION + pin / 4] >> (pin % 4 * 8)) as u8
}

pub fn read(words: &[u32], offset: u32) -> Option<u32> {
    Some(match offset {
        0x00..=0x0C => words[DIRECTION],
        0x10..=0x1C => words[OUTPUT],
        INPUT => {
            let pulled = (0..PINS)
                .filter(|pin| configuration(words, *pin) & PULL_ENABLE != 0)
                .fold(0, |mask, pin| mask | 1u32 << pin);
            words[OUTPUT] & (words[DIRECTION] | pulled)
        }
        WRITE_CONFIGURATION => 0,
        0x24 | 0x30..=0x5C => words[offset as usize / 4],
        _ => return None,
    })
}

fn change(word: &mut u32, offset: u32, value: u32, mask: u32) {
    *word = match offset >> 2 & 3 {
        0 => *word & !mask | value & mask,
        1 => *word & !(value & mask),
        2 => *word | value & mask,
        _ => *word ^ value & mask,
    };
}

fn set_byte(word: &mut u32, byte: usize, value: u8) {
    let shift = byte * 8;
    *word = *word & !(0xFF << shift) | u32::from(value) << shift;
}

fn write_configuration(words: &mut [u32], value: u32) {
    let base = if value & UPPER_HALF != 0 { 16 } else { 0 };
    for pin in (0..16).filter(|pin| value >> pin & 1 != 0) {
        let pin = base + pin;
        if value & WRITE_PINS != 0 {
            let settings = (value >> 16 & 0x47) as u8;
            set_byte(&mut words[CONFIGURATION + pin / 4], pin % 4, settings);
        }
        if value & WRITE_MULTIPLEX != 0 {
            let function = (value >> 24 & 0xF) as u8;
            let word = &mut words[MULTIPLEX + pin / 8];
            let byte = pin / 2 % 4;
            let old = (*word >> (byte * 8)) as u8;
            let new = if pin % 2 == 0 {
                old & 0xF0 | function
            } else {
                old & 0x0F | function << 4
            };
            set_byte(word, byte, new);
        }
    }
}

pub fn write(words: &mut [u32], offset: u32, value: u32, mask: u32) -> bool {
    match offset {
        0x00..=0x0C => change(&mut words[DIRECTION], offset, value, mask),
        0x10..=0x1C => change(&mut words[OUTPUT], offset, value, mask),
        INPUT => {}
        0x24 => words[CONTROL] = words[CONTROL] & !mask | value & mask,
        WRITE_CONFIGURATION => write_configuration(words, value & mask),
        0x30..=0x5C => {
            let word = &mut words[offset as usize / 4];
            *word = *word & !mask | value & mask;
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_clear_and_toggle_change_single_pins() {
        let mut words = [0; 32];
        write(&mut words, 0x08, 0xFF, u32::MAX);
        write(&mut words, 0x18, 0x0F, u32::MAX);
        write(&mut words, 0x14, 0x01, u32::MAX);
        write(&mut words, 0x1C, 0x30, u32::MAX);
        assert_eq!(read(&words, INPUT), Some(0x3E));
    }

    #[test]
    fn bulk_configuration_reaches_the_chosen_pins() {
        let mut words = [0; 32];
        let value = UPPER_HALF | WRITE_PINS | WRITE_MULTIPLEX | 3 << 24 | 1 << 18 | 0b11;
        write(&mut words, WRITE_CONFIGURATION, value, u32::MAX);
        assert_eq!(configuration(&words, 17), PULL_ENABLE);
        assert_eq!(configuration(&words, 1), 0);
        assert_eq!(words[MULTIPLEX + 2] & 0xFF, 0x33);
        write(&mut words, 0x10, 1 << 16, u32::MAX);
        assert_eq!(read(&words, INPUT), Some(1 << 16));
    }
}
