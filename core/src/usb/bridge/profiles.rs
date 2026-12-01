pub const SLOTS: usize = 8;
pub const SLOT_NONE: u8 = 0xFF;
pub const FLAG_ENABLED: u8 = 0x01;
pub const FLAG_HIDDEN: u8 = 0x02;
pub const FLAG_ACTIVE: u8 = 0x04;
pub const SECURITY_ENTERPRISE: u8 = 6;
pub const SSID_MAX: usize = 32;
pub const SECRET_MAX: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub ssid: Vec<u8>,
    pub password: Vec<u8>,
    pub username: Vec<u8>,
    pub security: u8,
    pub flags: u8,
    pub rank: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    BadRequest,
    NotFound,
    Full,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Profiles {
    pub slots: [Option<Profile>; SLOTS],
    pub next_rank: u32,
    pub active: Option<u8>,
}

pub struct Saved<'a> {
    pub slot: u8,
    pub security: u8,
    pub flags: u8,
    pub ssid: &'a [u8],
    pub password: &'a [u8],
    pub username: Option<&'a [u8]>,
}

impl Profiles {
    pub fn get(&self, slot: u8) -> Option<&Profile> {
        self.slots.get(usize::from(slot))?.as_ref()
    }

    pub fn count(&self) -> u8 {
        self.slots.iter().flatten().count() as u8
    }

    pub fn order(&self) -> Vec<u8> {
        let mut order: Vec<u8> = (0..SLOTS as u8)
            .filter(|slot| self.get(*slot).is_some())
            .collect();
        order.sort_by_key(|slot| std::cmp::Reverse(self.get(*slot).map_or(0, |p| p.rank)));
        order
    }

    fn take_rank(&mut self) -> u32 {
        let rank = self.next_rank;
        self.next_rank = self.next_rank.wrapping_add(1);
        rank
    }

    pub fn save(&mut self, request: &Saved) -> Result<u8, SaveError> {
        let valid = request.security <= SECURITY_ENTERPRISE
            && !request.ssid.is_empty()
            && request.ssid.len() <= SSID_MAX
            && request.password.len() <= SECRET_MAX
            && request.username.is_none_or(|name| name.len() <= SECRET_MAX);
        if !valid {
            return Err(SaveError::BadRequest);
        }
        let existing = if request.slot == SLOT_NONE {
            None
        } else {
            Some(self.get(request.slot).cloned().ok_or(SaveError::NotFound)?)
        };
        let mut password = request.password.to_vec();
        let mut username = request.username.unwrap_or_default().to_vec();
        if let Some(old) = &existing {
            if password.is_empty() {
                password = old.password.clone();
            }
            if username.is_empty() {
                username = old.username.clone();
            }
        }
        if request.security != SECURITY_ENTERPRISE {
            username.clear();
        } else if username.is_empty() {
            return Err(SaveError::BadRequest);
        }
        if existing.is_some_and(|old| old.ssid != request.ssid) {
            self.forget(request.slot);
        }
        let slot = (0..SLOTS as u8)
            .find(|slot| self.get(*slot).is_some_and(|p| p.ssid == request.ssid))
            .or_else(|| (0..SLOTS as u8).find(|slot| self.get(*slot).is_none()))
            .ok_or(SaveError::Full)?;
        let rank = self.take_rank();
        self.slots[usize::from(slot)] = Some(Profile {
            ssid: request.ssid.to_vec(),
            password,
            username,
            security: request.security,
            flags: request.flags & !FLAG_ACTIVE,
            rank,
        });
        Ok(slot)
    }

    pub fn forget(&mut self, slot: u8) -> bool {
        let Some(entry) = self.slots.get_mut(usize::from(slot)) else {
            return false;
        };
        let found = entry.take().is_some();
        if self.active == Some(slot) {
            self.active = None;
        }
        found
    }

    pub fn enable(&mut self, slot: u8, enabled: bool) -> bool {
        let Some(Some(profile)) = self.slots.get_mut(usize::from(slot)) else {
            return false;
        };
        if enabled {
            profile.flags |= FLAG_ENABLED;
        } else {
            profile.flags &= !FLAG_ENABLED;
        }
        true
    }

    pub fn prefer(&mut self, slot: u8) -> bool {
        if self.get(slot).is_none() {
            return false;
        }
        let rank = self.take_rank();
        if let Some(Some(profile)) = self.slots.get_mut(usize::from(slot)) {
            profile.rank = rank;
        }
        true
    }

    pub fn pick(&self, visible: &[u8]) -> Option<u8> {
        let order = self.order();
        let enabled = |slot: &u8| self.get(*slot).is_some_and(|p| p.flags & FLAG_ENABLED != 0);
        order
            .iter()
            .copied()
            .filter(enabled)
            .find(|slot| self.get(*slot).is_some_and(|p| p.ssid == visible))
            .or_else(|| {
                order
                    .iter()
                    .copied()
                    .filter(enabled)
                    .find(|slot| self.get(*slot).is_some_and(|p| p.flags & FLAG_HIDDEN != 0))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(slot: u8, ssid: &'a [u8]) -> Saved<'a> {
        Saved {
            slot,
            security: 3,
            flags: FLAG_ENABLED | FLAG_ACTIVE,
            ssid,
            password: b"secret",
            username: None,
        }
    }

    #[test]
    fn saving_the_same_network_reuses_its_slot_and_moves_it_to_the_top() {
        let mut profiles = Profiles::default();
        assert_eq!(profiles.save(&request(SLOT_NONE, b"one")), Ok(0));
        assert_eq!(profiles.save(&request(SLOT_NONE, b"two")), Ok(1));
        assert_eq!(profiles.order(), vec![1, 0]);
        assert_eq!(profiles.save(&request(SLOT_NONE, b"one")), Ok(0));
        assert_eq!(profiles.order(), vec![0, 1]);
        assert_eq!(profiles.get(0).unwrap().flags, FLAG_ENABLED);
    }

    #[test]
    fn empty_secrets_keep_the_stored_ones_and_enterprise_needs_a_username() {
        let mut profiles = Profiles::default();
        profiles.save(&request(SLOT_NONE, b"net")).unwrap();
        let mut update = request(0, b"net");
        update.password = b"";
        profiles.save(&update).unwrap();
        assert_eq!(profiles.get(0).unwrap().password, b"secret");
        let mut enterprise = request(SLOT_NONE, b"corp");
        enterprise.security = SECURITY_ENTERPRISE;
        assert_eq!(profiles.save(&enterprise), Err(SaveError::BadRequest));
        assert_eq!(profiles.save(&request(5, b"x")), Err(SaveError::NotFound));
    }

    #[test]
    fn the_store_fills_up_at_eight_profiles() {
        let mut profiles = Profiles::default();
        for index in 0..SLOTS {
            let name = [b'a' + index as u8];
            profiles.save(&request(SLOT_NONE, &name)).unwrap();
        }
        assert_eq!(
            profiles.save(&request(SLOT_NONE, b"z")),
            Err(SaveError::Full)
        );
    }

    #[test]
    fn picking_prefers_visible_enabled_profiles_then_hidden_ones() {
        let mut profiles = Profiles::default();
        profiles.save(&request(SLOT_NONE, b"far")).unwrap();
        profiles.save(&request(SLOT_NONE, b"near")).unwrap();
        assert_eq!(profiles.pick(b"near"), Some(1));
        profiles.enable(1, false);
        assert_eq!(profiles.pick(b"near"), None);
        let mut hidden = request(SLOT_NONE, b"ghost");
        hidden.flags = FLAG_ENABLED | FLAG_HIDDEN;
        profiles.save(&hidden).unwrap();
        assert_eq!(profiles.pick(b"near"), Some(2));
    }
}
