//! Controller state shared between the Bevy input system and the guest `PADRead` HLE.

use std::sync::Mutex;

pub const BUTTON_LEFT: u16 = 0x0001;
pub const BUTTON_RIGHT: u16 = 0x0002;
pub const BUTTON_DOWN: u16 = 0x0004;
pub const BUTTON_UP: u16 = 0x0008;
pub const TRIGGER_Z: u16 = 0x0010;
pub const TRIGGER_R: u16 = 0x0020;
pub const TRIGGER_L: u16 = 0x0040;
pub const BUTTON_A: u16 = 0x0100;
pub const BUTTON_B: u16 = 0x0200;
pub const BUTTON_X: u16 = 0x0400;
pub const BUTTON_Y: u16 = 0x0800;
pub const BUTTON_START: u16 = 0x1000;

/// Mirrors the guest `PADStatus` struct (12 bytes).
#[derive(Clone, Copy, Default, Debug)]
pub struct PadStatus {
    pub button: u16,
    pub stick_x: i8,
    pub stick_y: i8,
    pub substick_x: i8,
    pub substick_y: i8,
    pub trigger_l: u8,
    pub trigger_r: u8,
    pub analog_a: u8,
    pub analog_b: u8,
    pub connected: bool,
}

impl PadStatus {
    pub fn to_bytes(self) -> [u8; 12] {
        let b = self.button.to_be_bytes();
        [
            b[0], b[1],
            self.stick_x as u8, self.stick_y as u8,
            self.substick_x as u8, self.substick_y as u8,
            self.trigger_l, self.trigger_r,
            self.analog_a, self.analog_b,
            if self.connected { 0 } else { 0xFF }, // err: PAD_ERR_NONE / PAD_ERR_NO_CONTROLLER
            0,
        ]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputDevice {
    #[default]
    None,
    /// Compatibility mode: keyboard and the first available controller.
    Auto,
    Keyboard,
    /// Zero-based connected-controller ordinal for the current session.
    Gamepad(u32),
    Network,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InputState {
    pub status: PadStatus,
    pub pressed: u16,
    pub released: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct PlayerSlot {
    pub slot_id: u8,
    pub input_device: InputDevice,
    pub input_state: InputState,
    pub is_local: bool,
}

impl PlayerSlot {
    fn new(slot_id: u8) -> Self {
        Self { slot_id, input_device: if slot_id == 0 { InputDevice::Auto } else { InputDevice::None }, input_state: InputState::default(), is_local: true }
    }
    pub fn update(&mut self, status: PadStatus) {
        let previous = self.input_state.status.button;
        self.input_state = InputState { status, pressed: status.button & !previous, released: previous & !status.button };
    }
}

pub struct PadShared {
    pub slots: Mutex<[PlayerSlot; 4]>,
}

impl Default for PadShared {
    fn default() -> Self { Self { slots: Mutex::new(std::array::from_fn(|i| PlayerSlot::new(i as u8))) } }
}

impl PadShared {
    pub fn statuses(&self) -> [PadStatus; 4] { self.slots.lock().unwrap().map(|s| s.input_state.status) }
    pub fn assign(&self, slot: usize, device: InputDevice) {
        if let Some(s) = self.slots.lock().unwrap().get_mut(slot) {
            if s.input_device != device {
                s.update(PadStatus::default());
            }
            s.input_device = device;
            s.is_local = device != InputDevice::Network;
        }
    }
    pub fn set_local(&self, slot: usize, status: PadStatus) {
        if let Some(s) = self.slots.lock().unwrap().get_mut(slot) {
            if s.is_local && s.input_device != InputDevice::None { s.update(status); }
        }
    }
    pub fn set_remote(&self, slot: usize, status: PadStatus) {
        if let Some(s) = self.slots.lock().unwrap().get_mut(slot) {
            if s.input_device == InputDevice::Network && !s.is_local { s.update(status); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slots_are_isolated_and_unassigned_is_neutral() {
        let p = PadShared::default();
        p.set_local(0, PadStatus { button: BUTTON_A, connected: true, ..Default::default() });
        assert_eq!(p.statuses()[0].button, BUTTON_A);
        assert_eq!(p.statuses()[1].button, 0);
        assert!(!p.statuses()[1].connected);
        p.set_local(1, PadStatus { button: BUTTON_B, connected: true, ..Default::default() });
        assert_eq!(p.statuses()[1].button, 0);
        assert_eq!(p.slots.lock().unwrap()[0].input_state.pressed, BUTTON_A);
    }
    #[test]
    fn disconnect_reconnect_and_remote_slot() {
        let p = PadShared::default();
        p.assign(1, InputDevice::Gamepad(0));
        p.set_local(1, PadStatus { button: BUTTON_B, connected: true, ..Default::default() });
        p.set_local(1, PadStatus::default());
        assert!(!p.statuses()[1].connected);
        assert_eq!(p.slots.lock().unwrap()[1].input_state.released, BUTTON_B);
        p.set_local(1, PadStatus { button: BUTTON_A, connected: true, ..Default::default() });
        assert_eq!(p.statuses()[1].button, BUTTON_A);
        p.assign(2, InputDevice::Network);
        p.set_local(2, PadStatus { button: BUTTON_B, connected: true, ..Default::default() });
        assert_eq!(p.statuses()[2].button, 0);
        p.set_remote(2, PadStatus { button: BUTTON_X, connected: true, ..Default::default() });
        assert_eq!(p.statuses()[2].button, BUTTON_X);
    }
}
