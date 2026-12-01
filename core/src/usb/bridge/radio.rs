use crate::usb::bridge::profiles::{
    FLAG_ACTIVE, FLAG_ENABLED, Profiles, SLOT_NONE, SaveError, Saved,
};

pub const FAKE_SSID: &[u8] = b"CEbox";
pub const STATUS_OK: u8 = 0;
pub const STATUS_BAD_REQUEST: u8 = 1;
pub const STATUS_NOT_FOUND: u8 = 2;
pub const STATUS_FULL: u8 = 3;
pub const STATUS_BUSY: u8 = 4;
const OP_STATUS: u8 = 1;
const OP_LIST: u8 = 2;
const OP_SCAN: u8 = 3;
const OP_SAVE: u8 = 4;
const OP_FORGET: u8 = 5;
const OP_ENABLE: u8 = 6;
const OP_PREFER: u8 = 7;
const OP_CONNECT: u8 = 8;
const OP_DISCONNECT: u8 = 9;
const OP_SERVICE: u8 = 18;
const SERVICE_OFF: u8 = 0;
const SERVICE_ON: u8 = 1;
const SERVICE_QUERY: u8 = 2;
const SERVICE_PASSWORD_LENGTH: usize = 12;
const SERVICE_ALPHABET: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
const SERVICE_ADDRESS: [u8; 4] = [192, 168, 4, 1];
const ACCESS_POINT_SUFFIX: [u8; 2] = [0xA7, 0x02];
const MIXER: u64 = 0x9E37_79B9_7F4A_7C15;
const FAKE_RSSI: i8 = -45;
const FAKE_CHANNEL: u8 = 6;
const FAKE_SECURITY: u8 = 3;
const FAKE_BSSID: [u8; 6] = [0x02, 0xCE, 0xB0, 0x0A, 0x00, 0x01];
const BSSID_SIZE: usize = 6;
const JOIN_FRAMES: u32 = 300;
const RETRY_FRAMES: u32 = 5000;
const REASON_NONE: u8 = 0;
const REASON_NOT_FOUND: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Radio {
    pub profiles: Profiles,
    pub connected: bool,
    pub joining: Option<(u8, u32)>,
    pub paused: bool,
    pub reason: u8,
    pub retry: u32,
    pub changed: bool,
    pub service: Option<Vec<u8>>,
    pub ticks: u64,
}

fn push_string(out: &mut Vec<u8>, text: &[u8]) {
    out.push(text.len() as u8);
    out.extend_from_slice(text);
}

fn take_string<'a>(input: &mut &'a [u8]) -> Option<&'a [u8]> {
    let (&length, rest) = input.split_first()?;
    let (text, rest) = rest.split_at_checked(usize::from(length))?;
    *input = rest;
    Some(text)
}

impl Radio {
    pub fn new(seeded: bool) -> Radio {
        let mut radio = Radio {
            profiles: Profiles::default(),
            connected: false,
            joining: None,
            paused: false,
            reason: REASON_NONE,
            retry: 0,
            changed: false,
            service: None,
            ticks: 0,
        };
        if seeded {
            let _ = radio.profiles.save(&Saved {
                slot: SLOT_NONE,
                security: FAKE_SECURITY,
                flags: FLAG_ENABLED,
                ssid: FAKE_SSID,
                password: b"",
                username: None,
            });
        }
        radio
    }

    fn drop_link(&mut self) {
        if self.connected {
            self.connected = false;
            self.profiles.active = None;
            self.changed = true;
        }
    }

    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if let Some((slot, left)) = self.joining {
            if left > 1 {
                self.joining = Some((slot, left - 1));
                return;
            }
            self.joining = None;
            self.changed = true;
            if self.profiles.get(slot).is_some_and(|p| p.ssid == FAKE_SSID) {
                self.connected = true;
                self.reason = REASON_NONE;
                self.profiles.active = Some(slot);
            } else {
                self.reason = REASON_NOT_FOUND;
                self.retry = RETRY_FRAMES;
            }
            return;
        }
        if self.connected || self.paused {
            return;
        }
        if self.retry > 0 {
            self.retry -= 1;
            return;
        }
        match self.profiles.pick(FAKE_SSID) {
            Some(slot) => self.joining = Some((slot, JOIN_FRAMES)),
            None => self.retry = RETRY_FRAMES,
        }
    }

    pub fn status_body(&self) -> Vec<u8> {
        let mut body = Vec::new();
        match self.profiles.active.filter(|_| self.connected) {
            Some(slot) => {
                body.extend_from_slice(&[1, slot, FAKE_RSSI as u8, FAKE_CHANNEL]);
                body.extend_from_slice(&FAKE_BSSID);
                body.push(self.profiles.count());
                push_string(&mut body, FAKE_SSID);
            }
            None => {
                body.extend_from_slice(&[0, SLOT_NONE, 0, 0]);
                body.extend_from_slice(&[0; BSSID_SIZE]);
                body.push(self.profiles.count());
                push_string(&mut body, b"");
            }
        }
        body.push(self.reason);
        body
    }

    fn list_body(&self) -> Vec<u8> {
        let order = self.profiles.order();
        let mut body = vec![order.len() as u8];
        for slot in order {
            let Some(profile) = self.profiles.get(slot) else {
                continue;
            };
            let active = self.connected && self.profiles.active == Some(slot);
            let flags = profile.flags | if active { FLAG_ACTIVE } else { 0 };
            body.extend_from_slice(&[slot, flags, profile.security]);
            push_string(&mut body, &profile.ssid);
        }
        body
    }

    fn save(&mut self, body: &[u8]) -> (u8, Vec<u8>) {
        let Some((header, mut rest)) = body.split_at_checked(3) else {
            return (STATUS_BAD_REQUEST, Vec::new());
        };
        let (Some(ssid), Some(password)) = (take_string(&mut rest), take_string(&mut rest)) else {
            return (STATUS_BAD_REQUEST, Vec::new());
        };
        let username = if rest.is_empty() {
            None
        } else {
            match take_string(&mut rest) {
                Some(name) => Some(name),
                None => return (STATUS_BAD_REQUEST, Vec::new()),
            }
        };
        let request = Saved {
            slot: header[0],
            security: header[1],
            flags: header[2],
            ssid,
            password,
            username,
        };
        match self.profiles.save(&request) {
            Ok(slot) => (STATUS_OK, vec![slot]),
            Err(SaveError::BadRequest) => (STATUS_BAD_REQUEST, Vec::new()),
            Err(SaveError::NotFound) => (STATUS_NOT_FOUND, Vec::new()),
            Err(SaveError::Full) => (STATUS_FULL, Vec::new()),
        }
    }

    fn found(found: bool) -> (u8, Vec<u8>) {
        (if found { STATUS_OK } else { STATUS_NOT_FOUND }, Vec::new())
    }

    fn connect(&mut self, slot: u8) -> (u8, Vec<u8>) {
        if slot != SLOT_NONE && self.profiles.get(slot).is_none() {
            return (STATUS_NOT_FOUND, Vec::new());
        }
        self.reason = REASON_NONE;
        self.paused = false;
        self.retry = 0;
        self.drop_link();
        self.joining = (slot != SLOT_NONE).then_some((slot, JOIN_FRAMES));
        (STATUS_OK, Vec::new())
    }

    fn service(&mut self, body: &[u8]) -> (u8, Vec<u8>) {
        let Some(&mode) = body.first().filter(|mode| **mode <= SERVICE_QUERY) else {
            return (STATUS_BAD_REQUEST, Vec::new());
        };
        if mode == SERVICE_ON && self.service.is_none() {
            let mut state = self.ticks.wrapping_mul(MIXER) ^ self.profiles.next_rank as u64;
            let password = (0..SERVICE_PASSWORD_LENGTH)
                .map(|_| {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    SERVICE_ALPHABET[(state & 31) as usize]
                })
                .collect();
            self.service = Some(password);
        } else if mode == SERVICE_OFF {
            self.service = None;
        }
        let mut reply = vec![u8::from(self.service.is_some())];
        match &self.service {
            Some(password) => {
                let ssid = format!(
                    "lwip-bridge-{:02x}{:02x}",
                    ACCESS_POINT_SUFFIX[0], ACCESS_POINT_SUFFIX[1]
                );
                push_string(&mut reply, ssid.as_bytes());
                push_string(&mut reply, password);
                reply.extend_from_slice(&SERVICE_ADDRESS);
            }
            None => {
                push_string(&mut reply, b"");
                push_string(&mut reply, b"");
                reply.extend_from_slice(&[0; 4]);
            }
        }
        (STATUS_OK, reply)
    }

    pub fn handle(&mut self, op: u8, body: &[u8]) -> (u8, Vec<u8>) {
        match op {
            OP_STATUS => (STATUS_OK, self.status_body()),
            OP_LIST => (STATUS_OK, self.list_body()),
            OP_SCAN if self.joining.is_some() => (STATUS_BUSY, Vec::new()),
            OP_SCAN => {
                let mut list = vec![1, FAKE_RSSI as u8, FAKE_CHANNEL, FAKE_SECURITY];
                push_string(&mut list, FAKE_SSID);
                (STATUS_OK, list)
            }
            OP_SAVE => self.save(body),
            OP_FORGET => {
                let slot = body.first().copied().unwrap_or(SLOT_NONE);
                if self.profiles.active == Some(slot) {
                    self.drop_link();
                }
                Radio::found(self.profiles.forget(slot))
            }
            OP_ENABLE => {
                let found = body.len() >= 2 && self.profiles.enable(body[0], body[1] != 0);
                if found {
                    self.retry = 0;
                }
                Radio::found(found)
            }
            OP_PREFER => Radio::found(body.first().is_some_and(|slot| self.profiles.prefer(*slot))),
            OP_CONNECT => match body.first() {
                Some(slot) => self.connect(*slot),
                None => (STATUS_BAD_REQUEST, Vec::new()),
            },
            OP_DISCONNECT => {
                self.paused = true;
                self.joining = None;
                self.reason = REASON_NONE;
                self.drop_link();
                (STATUS_OK, Vec::new())
            }
            OP_SERVICE => self.service(body),
            _ => (STATUS_BAD_REQUEST, Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(radio: &mut Radio, frames: u32) {
        for _ in 0..frames {
            radio.tick();
        }
    }

    #[test]
    fn a_seeded_bridge_joins_the_fake_network_by_itself() {
        let mut radio = Radio::new(true);
        run(&mut radio, JOIN_FRAMES + 1);
        assert!(radio.connected && radio.changed);
        let status = radio.status_body();
        assert_eq!(&status[..2], &[1, 0]);
        assert_eq!(&status[12..12 + FAKE_SSID.len()], FAKE_SSID);
    }

    #[test]
    fn disconnect_pauses_and_connect_resumes() {
        let mut radio = Radio::new(true);
        run(&mut radio, JOIN_FRAMES + 1);
        radio.handle(OP_DISCONNECT, &[]);
        run(&mut radio, RETRY_FRAMES * 2);
        assert!(!radio.connected);
        assert_eq!(radio.handle(OP_CONNECT, &[SLOT_NONE]).0, STATUS_OK);
        run(&mut radio, JOIN_FRAMES + 2);
        assert!(radio.connected);
    }

    #[test]
    fn an_unknown_network_fails_with_not_found() {
        let mut radio = Radio::new(false);
        let mut save = vec![SLOT_NONE, 3, FLAG_ENABLED];
        push_string(&mut save, b"Elsewhere");
        push_string(&mut save, b"password");
        let (status, slot) = radio.handle(OP_SAVE, &save);
        assert_eq!((status, slot.as_slice()), (STATUS_OK, [0].as_slice()));
        radio.handle(OP_CONNECT, &[0]);
        run(&mut radio, JOIN_FRAMES);
        assert!(!radio.connected);
        assert_eq!(*radio.status_body().last().unwrap(), REASON_NOT_FOUND);
    }

    #[test]
    fn service_mode_reports_an_access_point_until_turned_off() {
        let mut radio = Radio::new(true);
        run(&mut radio, 7);
        let (status, on) = radio.handle(OP_SERVICE, &[SERVICE_ON]);
        assert_eq!((status, on[0]), (STATUS_OK, 1));
        assert_eq!(&on[2..2 + usize::from(on[1])], b"lwip-bridge-a702");
        let password = &on[19..19 + usize::from(on[18])];
        assert_eq!(password.len(), SERVICE_PASSWORD_LENGTH);
        assert!(password.iter().all(|byte| SERVICE_ALPHABET.contains(byte)));
        assert_eq!(&on[on.len() - 4..], &SERVICE_ADDRESS);
        assert_eq!(radio.handle(OP_SERVICE, &[SERVICE_QUERY]).1, on);
        let off = radio.handle(OP_SERVICE, &[SERVICE_OFF]).1;
        assert_eq!(off, vec![0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(radio.handle(OP_SERVICE, &[3]).0, STATUS_BAD_REQUEST);
    }

    #[test]
    fn malformed_requests_are_refused_without_panicking() {
        let mut radio = Radio::new(true);
        for op in 0..=255u8 {
            for length in 0..6 {
                let body = vec![0xFF; length];
                let _ = radio.handle(op, &body);
            }
        }
        assert_eq!(
            radio.handle(OP_SAVE, &[0xFF, 3, 1, 40]).0,
            STATUS_BAD_REQUEST
        );
        assert_eq!(radio.handle(OP_CONNECT, &[]).0, STATUS_BAD_REQUEST);
        assert_eq!(radio.handle(OP_SCAN, &[]).1[4..].to_vec(), {
            let mut name = vec![FAKE_SSID.len() as u8];
            name.extend_from_slice(FAKE_SSID);
            name
        });
    }
}
