use crate::usb::{controller::Controller, peripheral::Speed, registers::*};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortEvents {
    pub power: Option<bool>,
    pub reset: bool,
}

fn speed_bits(speed: Speed) -> u32 {
    match speed {
        Speed::Low => OTG_SPEED_LOW,
        Speed::Full => 0,
    }
}

fn line_state(speed: Speed) -> u32 {
    match speed {
        Speed::Low => PORT_LINE_K,
        Speed::Full => PORT_LINE_J,
    }
}

impl Controller {
    pub fn attach_peripheral(&mut self, speed: Speed) {
        self.peripheral = Some(speed);
        let otg = &mut self.words[OTG_CONTROL];
        *otg &= !(OTG_B_DEVICE | OTG_ROLE_DEVICE | OTG_SPEED_MASK);
        *otg |= speed_bits(speed);
        self.words[OTG_INTERRUPT_STATUS] |= OTG_ID_CHANGE_INTERRUPT | OTG_ROLE_CHANGE_INTERRUPT;
        self.words[SOF_FRAME] = 0;
        self.sync_bus_power();
    }

    pub fn detach_peripheral(&mut self) {
        if self.peripheral.take().is_none() {
            return;
        }
        self.powered = false;
        self.set_connection(None);
        let otg = &mut self.words[OTG_CONTROL];
        *otg |= OTG_B_DEVICE | OTG_ROLE_DEVICE | OTG_B_SESSION_END;
        *otg &= !(OTG_SESSION_VALID | OTG_SPEED_MASK);
        self.words[OTG_INTERRUPT_STATUS] |= OTG_A_PLUG_REMOVED_INTERRUPT
            | OTG_ID_CHANGE_INTERRUPT
            | OTG_ROLE_CHANGE_INTERRUPT
            | OTG_B_SESSION_END_INTERRUPT;
    }

    fn set_connection(&mut self, speed: Option<Speed>) {
        let old = self.words[PORT_STATUS];
        let mut port = old & !(PORT_CONNECTED | PORT_LINE_MASK);
        match speed {
            Some(speed) => port |= PORT_CONNECTED | line_state(speed),
            None => {
                if port & PORT_ENABLED != 0 {
                    port = (port & !PORT_ENABLED) | PORT_ENABLE_CHANGE;
                }
            }
        }
        if (old ^ port) & PORT_CONNECTED != 0 {
            port |= PORT_CONNECT_CHANGE;
        }
        let changes = PORT_CONNECT_CHANGE | PORT_ENABLE_CHANGE;
        if (port & !old) & changes != 0 {
            self.words[USB_STATUS] |= STATUS_PORT_CHANGE;
        }
        self.words[PORT_STATUS] = port;
    }

    pub(super) fn sync_bus_power(&mut self) {
        let Some(speed) = self.peripheral else {
            return;
        };
        let otg = self.words[OTG_CONTROL];
        let powered = otg & OTG_A_BUS_REQUEST != 0 && otg & OTG_A_BUS_DROP == 0;
        let otg = &mut self.words[OTG_CONTROL];
        if powered {
            *otg = (*otg | OTG_SESSION_VALID) & !OTG_B_SESSION_END;
        } else {
            *otg = (*otg & !OTG_SESSION_VALID) | OTG_B_SESSION_END;
        }
        self.set_connection(powered.then_some(speed));
        if powered != self.powered {
            self.powered = powered;
            self.events.power = Some(powered);
        }
    }

    pub(super) fn finish_host_reset(&mut self, completed: bool) {
        let Some(speed) = self.peripheral else {
            return;
        };
        if !completed {
            self.events.power = Some(self.powered);
            return;
        }
        self.events.reset = true;
        let port = self.words[PORT_STATUS];
        if port & PORT_CONNECTED != 0 && port & PORT_ENABLED == 0 {
            self.words[PORT_STATUS] = port | PORT_ENABLED | PORT_ENABLE_CHANGE;
            self.words[USB_STATUS] |= STATUS_PORT_CHANGE;
        }
        let otg = &mut self.words[OTG_CONTROL];
        *otg = (*otg & !OTG_SPEED_MASK) | speed_bits(speed);
    }

    pub fn take_events(&mut self) -> PortEvents {
        std::mem::take(&mut self.events)
    }

    pub fn host_running(&self) -> bool {
        let otg = self.words[OTG_CONTROL];
        self.peripheral.is_some()
            && otg & OTG_A_VBUS_VALID != 0
            && otg & OTG_ROLE_DEVICE == 0
            && self.words[USB_COMMAND] & COMMAND_RUN != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schedule::Schedule;

    fn powered() -> (Controller, Schedule) {
        let mut schedule = Schedule::new();
        let mut controller = Controller::new();
        controller.attach_peripheral(Speed::Full);
        controller.write(0x80, 0x10, &mut schedule);
        (controller, schedule)
    }

    #[test]
    fn plugging_a_device_makes_the_calculator_an_a_host() {
        let mut controller = Controller::new();
        controller.attach_peripheral(Speed::Full);
        let otg = controller.words[OTG_CONTROL];
        assert_eq!(otg & (OTG_B_DEVICE | OTG_ROLE_DEVICE), 0);
        assert_ne!(
            controller.words[OTG_INTERRUPT_STATUS] & OTG_ID_CHANGE_INTERRUPT,
            0
        );
        assert_eq!(controller.words[PORT_STATUS] & PORT_CONNECTED, 0);
    }

    #[test]
    fn bus_power_connects_the_port_and_reports_the_change() {
        let (mut controller, _) = powered();
        let port = controller.words[PORT_STATUS];
        assert_ne!(port & PORT_CONNECTED, 0);
        assert_ne!(port & PORT_CONNECT_CHANGE, 0);
        assert_eq!(port & PORT_LINE_MASK, PORT_LINE_J);
        assert_ne!(controller.words[USB_STATUS] & STATUS_PORT_CHANGE, 0);
        assert_eq!(controller.take_events().power, Some(true));
    }

    #[test]
    fn a_port_reset_enables_the_port_and_resets_the_device() {
        let (mut controller, mut schedule) = powered();
        controller.take_events();
        controller.write(0x31, 0x01, &mut schedule);
        controller.write(0x31, 0x00, &mut schedule);
        let port = controller.words[PORT_STATUS];
        assert_ne!(port & PORT_ENABLED, 0);
        assert_ne!(port & PORT_ENABLE_CHANGE, 0);
        assert!(controller.take_events().reset);
        assert_eq!(controller.words[OTG_CONTROL] & OTG_SPEED_MASK, 0);
    }

    #[test]
    fn unplugging_disables_the_port_and_restores_the_b_device() {
        let (mut controller, mut schedule) = powered();
        controller.write(0x31, 0x01, &mut schedule);
        controller.write(0x31, 0x00, &mut schedule);
        controller.words[PORT_STATUS] &= !(PORT_CONNECT_CHANGE | PORT_ENABLE_CHANGE);
        controller.detach_peripheral();
        let port = controller.words[PORT_STATUS];
        assert_eq!(port & (PORT_CONNECTED | PORT_ENABLED), 0);
        assert_ne!(port & PORT_ENABLE_CHANGE, 0);
        assert_ne!(port & PORT_CONNECT_CHANGE, 0);
        assert_eq!(controller.status(), 0x40);
    }
}
