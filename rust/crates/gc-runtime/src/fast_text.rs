//! Optional fast-dialogue adapter for the GAFE01 revision 0 message cursor.
//!
//! Behaviour follows the inspected Nookery implementation at
//! `src/game/m_msg_cursol.c_inc::mMsg_Main_Cursol_ControlCursol`: enable its existing
//! FAST_TEXT status bit for ordinary dialogue, retain the original title-demo exclusion,
//! and leave the vanilla cursor function responsible for timing, pauses, and clearing flags.
//! No sibling source code is copied.

use crate::{Ctx, RAM_SIZE};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const HOOKS: &[(u32, &str)] = &[(0x8185_5088, "mMsg_Main_Cursol_ControlCursol")];

static ALWAYS_FAST_TEXT: AtomicBool = AtomicBool::new(false);

/// Toggle automatic 2× text speed for ordinary dialogue. Manual B-button fast text remains
/// controlled by the original game in either setting.
pub fn set_always_fast_text(enabled: bool) {
    ALWAYS_FAST_TEXT.store(enabled, Relaxed);
}

const MESSAGE_STATUS_FLAGS: u32 = 0x40C;
const MESSAGE_FAST_TEXT: u32 = 1 << 8;
const MESSAGE_CURSOR_JUSTIFICATION: u32 = 1 << 14;
// `ac-recomp/src/table.rs` maps this GAFE01 rev. 0 address to mEv_CheckTitleDemo.
// `ac-decomp/include/m_event.h` defines mEv_IsTitleDemo() as CheckTitleDemo() > 0.
const CHECK_TITLE_DEMO: u32 = 0x8182_ADE0;

/// Return `Some(true)` only for the audited message-cursor hook; run the original function
/// after applying the small status-bit override so its normal timing and cleanup remain intact.
pub fn call(c: &mut Ctx, address: u32) -> Option<bool> {
    if address != HOOKS[0].0 {
        return None;
    }
    if ALWAYS_FAST_TEXT.load(Relaxed) {
        apply_dialogue_override(c);
    }
    c.call_orig(address);
    Some(true)
}

fn apply_dialogue_override(c: &mut Ctx) {
    let message = c.gpr(3);
    let Some(flags_address) = message.checked_add(MESSAGE_STATUS_FLAGS) else {
        return;
    };
    if !valid_guest_span(flags_address, 4) {
        return;
    }

    let flags = c.ld(flags_address.into(), 4) as u32;
    // The original Nookery hook uses the same predicate before setting FAST_TEXT. The
    // function returns its result in r3, so restore the message `this` pointer afterwards.
    let title_demo = c.call_guest(CHECK_TITLE_DEMO, &[]) > 0;
    if let Some(updated) = fast_text_override(flags, true, title_demo) {
        c.st(flags_address.into(), 4, updated.into());
    }
    c.set_gpr(3, message);
}

fn valid_guest_span(address: u32, size: usize) -> bool {
    address & 3 == 0
        && (0x8000_0000..0x8400_0000).contains(&address)
        && gc_core::ram_off(address).is_some_and(|offset| offset + size <= RAM_SIZE)
}

fn fast_text_override(flags: u32, enabled: bool, title_demo: bool) -> Option<u32> {
    (enabled && !title_demo && flags & MESSAGE_CURSOR_JUSTIFICATION == 0)
        .then_some(flags | MESSAGE_FAST_TEXT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_option_leaves_original_status_flags_untouched() {
        assert_eq!(fast_text_override(0x200, false, false), None);
    }

    #[test]
    fn enabled_option_only_sets_fast_text_for_regular_dialogue() {
        assert_eq!(fast_text_override(0x200, true, false), Some(0x300));
        assert_eq!(fast_text_override(0x200, true, true), None);
        assert_eq!(
            fast_text_override(MESSAGE_CURSOR_JUSTIFICATION, true, false),
            None
        );
        assert_eq!(MESSAGE_FAST_TEXT & MESSAGE_CURSOR_JUSTIFICATION, 0);
    }

    #[test]
    fn audited_hook_and_title_demo_addresses_match_generated_gafe01_symbols() {
        assert_eq!(HOOKS, &[(0x8185_5088, "mMsg_Main_Cursol_ControlCursol")]);
        assert_eq!(CHECK_TITLE_DEMO, 0x8182_ADE0);
        assert_eq!(MESSAGE_STATUS_FLAGS, 0x40C);
    }
}
