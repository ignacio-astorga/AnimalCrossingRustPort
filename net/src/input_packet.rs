//! Bounded, transport-independent player input frame for future multiplayer.
//!
//! This module is intentionally not connected to the guest runtime or any socket.

use serde::{Deserialize, Serialize};

pub const MAX_PACKET_BYTES: usize = 64;
pub const SLOT_COUNT: u8 = 4;
pub const MAX_TICK_AHEAD: u64 = 6;
pub const MAX_TICK_AGE: u64 = 30;
pub const ALLOWED_BUTTON_MASK: u16 = 0x0fff;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputFrame {
    pub protocol_version: u16,
    pub slot_id: u8,
    pub sequence: u32,
    pub tick: u64,
    /// GameCube button state; bit assignments are documented in protocol docs.
    pub buttons: u16,
    /// Signed normalized stick X/Y and C-stick X/Y.
    pub axes: [i8; 4],
    /// Buttons pressed since the preceding frame.
    pub pressed: u16,
    /// Buttons released since the preceding frame.
    pub released: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Version,
    SlotOutOfRange,
    SlotNotAssigned,
    SequenceNotIncreasing,
    TickTooFarAhead,
    TickTooOld,
    AxisOutOfRange,
    UnknownButtonBits,
    ContradictoryEdges,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidationContext {
    pub protocol_version: u16,
    pub assigned_slot: u8,
    pub last_sequence: Option<u32>,
    pub authoritative_tick: u64,
}

impl InputFrame {
    pub fn validate(&self, context: ValidationContext) -> Result<(), Reject> {
        if self.protocol_version != context.protocol_version {
            return Err(Reject::Version);
        }
        if self.slot_id >= SLOT_COUNT {
            return Err(Reject::SlotOutOfRange);
        }
        if self.slot_id != context.assigned_slot {
            return Err(Reject::SlotNotAssigned);
        }
        if context
            .last_sequence
            .is_some_and(|last| self.sequence <= last)
        {
            return Err(Reject::SequenceNotIncreasing);
        }
        if self.tick > context.authoritative_tick.saturating_add(MAX_TICK_AHEAD) {
            return Err(Reject::TickTooFarAhead);
        }
        if context.authoritative_tick.saturating_sub(self.tick) > MAX_TICK_AGE {
            return Err(Reject::TickTooOld);
        }
        if self.axes.contains(&i8::MIN) {
            return Err(Reject::AxisOutOfRange);
        }
        let known = self.buttons | self.pressed | self.released;
        if known & !ALLOWED_BUTTON_MASK != 0 {
            return Err(Reject::UnknownButtonBits);
        }
        if self.pressed & self.released != 0 {
            return Err(Reject::ContradictoryEdges);
        }
        Ok(())
    }
}

/// Encodes to a fixed-size stack buffer; no peer-controlled allocation occurs.
pub fn encode(frame: &InputFrame) -> Result<Vec<u8>, postcard::Error> {
    let mut storage = [0u8; MAX_PACKET_BYTES];
    let bytes = postcard::to_slice(frame, &mut storage)?;
    Ok(bytes.to_vec())
}

/// Rejects oversized input before decoding and rejects trailing bytes.
pub fn decode(bytes: &[u8]) -> Result<InputFrame, DecodeError> {
    if bytes.is_empty() || bytes.len() > MAX_PACKET_BYTES {
        return Err(DecodeError::Length);
    }
    let (frame, rest) =
        postcard::take_from_bytes::<InputFrame>(bytes).map_err(|_| DecodeError::Malformed)?;
    if !rest.is_empty() {
        return Err(DecodeError::TrailingBytes);
    }
    Ok(frame)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    Length,
    Malformed,
    TrailingBytes,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> InputFrame {
        InputFrame {
            protocol_version: 1,
            slot_id: 0,
            sequence: 1,
            tick: 100,
            buttons: 1,
            axes: [0, 127, -127, 4],
            pressed: 1,
            released: 0,
        }
    }

    fn context() -> ValidationContext {
        ValidationContext {
            protocol_version: 1,
            assigned_slot: 0,
            last_sequence: Some(0),
            authoritative_tick: 100,
        }
    }

    #[test]
    fn bounded_packet_round_trips_and_validates() {
        let input = frame();
        let bytes = encode(&input).unwrap();
        assert!(bytes.len() <= MAX_PACKET_BYTES);
        assert_eq!(decode(&bytes), Ok(input));
        assert_eq!(input.validate(context()), Ok(()));
    }

    #[test]
    fn rejects_unassigned_or_invalid_slots() {
        let mut input = frame();
        input.slot_id = 1;
        assert_eq!(input.validate(context()), Err(Reject::SlotNotAssigned));
        input.slot_id = SLOT_COUNT;
        assert_eq!(input.validate(context()), Err(Reject::SlotOutOfRange));
    }

    #[test]
    fn rejects_stale_future_duplicate_and_unknown_inputs() {
        let mut input = frame();
        let mut ctx = context();
        input.sequence = 2;
        input.tick += MAX_TICK_AHEAD + 1;
        assert_eq!(input.validate(ctx), Err(Reject::TickTooFarAhead));
        input.tick = 1;
        assert_eq!(input.validate(ctx), Err(Reject::TickTooOld));
        input.tick = 100;
        input.sequence = 0;
        assert_eq!(input.validate(ctx), Err(Reject::SequenceNotIncreasing));
        input.sequence = 2;
        input.buttons = 1 << 15;
        assert_eq!(input.validate(ctx), Err(Reject::UnknownButtonBits));
        input.buttons = 1;
        input.axes[0] = i8::MIN;
        assert_eq!(input.validate(ctx), Err(Reject::AxisOutOfRange));
        ctx.protocol_version = 2;
        input.axes[0] = 0;
        assert_eq!(input.validate(ctx), Err(Reject::Version));
    }

    #[test]
    fn rejects_contradictory_edges_and_bad_lengths() {
        let mut input = frame();
        input.pressed = 2;
        input.released = 2;
        assert_eq!(input.validate(context()), Err(Reject::ContradictoryEdges));
        assert_eq!(decode(&[]), Err(DecodeError::Length));
        assert_eq!(decode(&[0; MAX_PACKET_BYTES + 1]), Err(DecodeError::Length));
        let mut bytes = encode(&frame()).unwrap();
        bytes.push(0);
        assert_eq!(decode(&bytes), Err(DecodeError::TrailingBytes));
    }

    #[test]
    fn deterministic_malformed_input_campaign_never_panics() {
        // Small deterministic parser smoke campaign; cargo-fuzz remains a future CI job.
        let mut state = 0x9e37_79b9u32;
        for len in 0..=MAX_PACKET_BYTES + 8 {
            for _ in 0..128 {
                let mut bytes = vec![0; len];
                for byte in &mut bytes {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    *byte = state as u8;
                }
                let _ = decode(&bytes);
            }
        }
    }
}
