//! Presentation adapters for the GAFE01 revision 0 guest. The original field
//! scheduler, DMA, actor lifecycle, and transition state machines keep ownership.

use crate::{Ctx, RAM_SIZE};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const HOOKS: &[(u32, &str)] = &[
    (0x8180_EA0C, "Camera2_ChangeCameraPos_inBlock"),
    (0x8180_497C, "Actor_cull_check"),
    (0x8180_49CC, "Actor_delete_check"),
    (0x8183_6C74, "mFI_BGDisplayListRefresh"),
    (0x8183_08FC, "fbdemo_triforce_startup"),
    (0x8183_1024, "fbdemo_wipe1_startup"),
];

const AREA_INFO: u32 = 0x8272_5908;
const ACTOR_CAMERA_POS: u32 = 0x124;
const ORIGINAL_AREAS: [f32; 6] = [280.0, 360.0, 640.0, 380.0, 400.0, 640.0];
const EARLY_AREAS: [f32; 6] = [316.0, 324.0, 640.0, 390.0, 390.0, 640.0];

// Two normalized scales and one flag are published together by the renderer.
// Bit 63 is free because both scales are nonnegative.
static OPTIONS: AtomicU64 =
    AtomicU64::new((1.0f32.to_bits() as u64) << 32 | 1.0f32.to_bits() as u64);

pub fn set_projection([x, y]: [f32; 2], smooth_acres: bool) {
    OPTIONS.store(
        (u64::from(smooth_acres) << 63) | ((y.to_bits() as u64) << 32) | x.to_bits() as u64,
        Relaxed,
    );
}

fn transition_aspect_scale() -> f32 {
    let options = OPTIONS.load(Relaxed);
    let x = f32::from_bits(options as u32);
    let y = f32::from_bits((options >> 32) as u32 & 0x7fff_ffff);
    if x.is_finite() && y.is_finite() && x > 0.0 && y > 0.0 {
        (y / x).clamp(1.0, 1.875)
    } else {
        1.0
    }
}

/// Scale the first element of a libultra fixed-point `Mtx` (16.16). `guMtxF2L`
/// stores integer halves in the first 32 bytes and fractional halves in the next 32.
fn scale_mtx_x_words(integer_word: u32, fraction_word: u32, scale: f32) -> (u32, u32) {
    let fixed = (integer_word & 0xffff_0000) | (fraction_word >> 16);
    let scaled =
        ((fixed as i32 as f64 / 65536.0) * f64::from(scale) * 65536.0).round() as i32 as u32;
    (
        (integer_word & 0x0000_ffff) | (scaled & 0xffff_0000),
        (fraction_word & 0x0000_ffff) | ((scaled & 0x0000_ffff) << 16),
    )
}

fn scale_transition_projection(c: &mut Ctx, matrix: u32, scale: f32) -> bool {
    if !memory_span(matrix, 64)
        || !scale.is_finite()
        || !(1.0..=1.875).contains(&scale)
        || scale <= 1.0
    {
        return false;
    }
    let (integer_word, fraction_word) = (
        c.ld(matrix.into(), 4) as u32,
        c.ld((matrix + 32).into(), 4) as u32,
    );
    let (integer_word, fraction_word) = scale_mtx_x_words(integer_word, fraction_word, scale);
    c.st(matrix.into(), 4, integer_word.into());
    c.st((matrix + 32).into(), 4, fraction_word.into());
    true
}

fn memory_span(ptr: u32, size: usize) -> bool {
    ptr & 3 == 0
        && (0x8000_0000..0x8400_0000).contains(&ptr)
        && gc_core::ram_off(ptr).is_some_and(|offset| offset + size <= RAM_SIZE)
}

fn read_f32(c: &mut Ctx, ptr: u32) -> f32 {
    f32::from_bits(c.ld(ptr.into(), 4) as u32)
}

fn write_f32(c: &mut Ctx, ptr: u32, value: f32) {
    c.st(ptr.into(), 4, value.to_bits().into());
}

pub fn call(c: &mut Ctx, addr: u32) -> Option<bool> {
    let options = OPTIONS.load(Relaxed);
    let smooth = options >> 63 != 0;
    match addr {
        0x8180_EA0C => Some(smooth && ease_acre_camera(c, addr)),
        0x8180_497C => {
            let x = f32::from_bits(options as u32);
            let y = f32::from_bits((options >> 32) as u32 & 0x7fff_ffff);
            Some(projection_expands_visibility(x, y) && cull_with_projection(c, addr, x, y))
        }
        0x8180_49CC => {
            let x = f32::from_bits(options as u32);
            let y = f32::from_bits((options >> 32) as u32 & 0x7fff_ffff);
            let retained = projection_expands_visibility(x, y) && retain_neighbor_acre_actor(c);
            crate::acre_trace::log_actor_delete_check(c, retained);
            Some(retained)
        }
        0x8183_6C74 => {
            update_preload(c, smooth);
            crate::acre_trace::log_refresh(c);
            Some(false) // Let the original request and complete DMA through its normal path.
        }
        // The sibling PC renderer switches its aspect mode around these screen wipes. The
        // decomp references are ac-decomp `src/game/m_fbdemo_wipe1.c::fbdemo_wipe1_startup`
        // and `src/game/m_fbdemo_triforce.c::fbdemo_triforce_startup`; no C code is copied.
        // Their matrices are created once with fixed 4:3 perspective, so store the active
        // widescreen correction in the matrix itself; the GX queue then observes it in order.
        0x8183_08FC | 0x8183_1024 => {
            let this = c.gpr(3);
            c.call_orig(addr);
            let matrix_offset = if addr == 0x8183_08FC { 0x10 } else { 0x18 };
            if let Some(matrix) = this.checked_add(matrix_offset) {
                scale_transition_projection(c, matrix, transition_aspect_scale());
            }
            Some(true)
        }
        _ => None,
    }
}

/// Keep eligible NPC actors alive for the surrounding acre while the effective
/// projection reveals more than the game's native view. This mirrors the
/// retention rule in Nookery's `src/game/m_actor.c::Actor_delete_check` (keep
/// range 1); no source code is copied, and the game's original path handles all
/// actors outside that condition.
fn retain_neighbor_acre_actor(c: &mut Ctx) -> bool {
    const ACTOR_NPC_ID: u32 = 0x006;
    const ACTOR_BLOCK_X: u32 = 0x008;
    const ACTOR_BLOCK_Z: u32 = 0x009;
    const ACTOR_STATE: u32 = 0x020;
    const GAME_BLOCK_TABLE: u32 = 0x0E4;
    let actor = c.gpr(3);
    let game = c.gpr(4);
    let Some(npc_id) = actor.checked_add(ACTOR_NPC_ID) else {
        return false;
    };
    let Some(actor_x) = actor.checked_add(ACTOR_BLOCK_X) else {
        return false;
    };
    let Some(actor_z) = actor.checked_add(ACTOR_BLOCK_Z) else {
        return false;
    };
    let Some(state) = actor.checked_add(ACTOR_STATE) else {
        return false;
    };
    let Some(block_table) = game.checked_add(GAME_BLOCK_TABLE) else {
        return false;
    };
    if !memory_span_bytes(npc_id, 2)
        || !memory_span_bytes(actor_x, 1)
        || !memory_span_bytes(actor_z, 1)
        || !memory_span(state, 4)
        || !memory_span_bytes(block_table, 2)
    {
        return false;
    }

    let (actor_x, actor_z) = (
        c.ld(actor_x.into(), 1) as u8 as i8,
        c.ld(actor_z.into(), 1) as u8 as i8,
    );
    let (current_x, current_z) = (
        c.ld(block_table.into(), 1) as u8 as i8,
        c.ld((block_table + 1).into(), 1) as u8 as i8,
    );
    let npc = c.ld(npc_id.into(), 2) as u16;
    let flags = c.ld(state.into(), 4) as u32;
    should_retain_neighbor_actor(npc, flags, actor_x, actor_z, current_x, current_z)
}

fn memory_span_bytes(ptr: u32, size: usize) -> bool {
    (0x8000_0000..0x8400_0000).contains(&ptr)
        && gc_core::ram_off(ptr).is_some_and(|offset| offset + size <= RAM_SIZE)
}

fn should_retain_neighbor_actor(
    npc_id: u16,
    state: u32,
    actor_x: i8,
    actor_z: i8,
    current_x: i8,
    current_z: i8,
) -> bool {
    const NO_DELETE_WHILE_CULLED: u32 = (1 << 4) | (1 << 5) | (1 << 6);
    npc_id != 0
        && state & NO_DELETE_WHILE_CULLED == 0
        && actor_x >= 0
        && actor_z >= 0
        && current_x >= 0
        && current_z >= 0
        && (i16::from(actor_x) - i16::from(current_x)).abs() <= 1
        && (i16::from(actor_z) - i16::from(current_z)).abs() <= 1
}

fn update_preload(c: &mut Ctx, enabled: bool) {
    // The recompiled mFI_InitAreaInfo initializes this flag and six floats.
    // Keep the existing four slots, including the game's eviction and DMA rules.
    if c.ld(AREA_INFO.into(), 4) != 1 {
        return;
    }
    let read_areas = std::array::from_fn(|i| read_f32(c, AREA_INFO + 8 + i as u32 * 4));
    let (from, to) = if enabled {
        (ORIGINAL_AREAS, EARLY_AREAS)
    } else {
        (EARLY_AREAS, ORIGINAL_AREAS)
    };
    if read_areas == from {
        for (i, value) in to.into_iter().enumerate() {
            write_f32(c, AREA_INFO + 8 + i as u32 * 4, value);
        }
    }
}

fn ease_acre_camera(c: &mut Ctx, addr: u32) -> bool {
    let (input, goal) = (c.gpr(4), c.gpr(5));
    if !memory_span(input, 12) || !memory_span(goal, 12) {
        return false;
    }
    let point = [read_f32(c, input), read_f32(c, input + 8)];
    c.call_orig(addr);
    // Reduce the acre-specific X/Z correction. The guest still owns the Y goal,
    // easing timer, player animation, and transition completion signals.
    for (offset, position) in [0, 8].into_iter().zip(point) {
        let original = read_f32(c, goal + offset);
        if original.is_finite() && position.is_finite() {
            write_f32(c, goal + offset, original + 0.65 * (position - original));
        }
    }
    true
}

fn cull_with_projection(c: &mut Ctx, addr: u32, x_scale: f32, y_scale: f32) -> bool {
    let Some(pos) = c.gpr(3).checked_add(ACTOR_CAMERA_POS) else {
        return false;
    };
    if !memory_span(pos, 12) {
        return false;
    }
    let (x, y) = (read_f32(c, pos), read_f32(c, pos + 4));
    if !x.is_finite() || !y.is_finite() {
        return false;
    }
    // Actor_cull_check reads the cached projection and updates its own flags.
    // Restore the guest coordinates so consumers of the original projection
    // continue to see the original position. Depth and W remain untouched.
    let [scaled_x, scaled_y] = scaled_cull_position([x, y], [x_scale, y_scale]);
    write_f32(c, pos, scaled_x);
    write_f32(c, pos + 4, scaled_y);
    c.call_orig(addr);
    write_f32(c, pos, x);
    write_f32(c, pos + 4, y);
    true
}

fn projection_expands_visibility(x_scale: f32, y_scale: f32) -> bool {
    x_scale.is_finite() && y_scale.is_finite() && (x_scale < 1.0 || y_scale < 1.0)
}

fn scaled_cull_position([x, y]: [f32; 2], [x_scale, y_scale]: [f32; 2]) -> [f32; 2] {
    [x * x_scale, y * y_scale]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_projection_scales_only_the_horizontal_fixed_point_element() {
        let original = (1.299_041_7f32 * 65536.0).round() as u32;
        let integer_word = (original & 0xffff_0000) | 0x1234;
        let fraction_word = ((original & 0xffff) << 16) | 0x5678;
        let (integer, fraction) = scale_mtx_x_words(integer_word, fraction_word, 4.0 / 3.0);
        let fixed = (integer & 0xffff_0000) | (fraction >> 16);
        let result = fixed as i32 as f32 / 65536.0;
        assert!((result - 1.732_055_7).abs() < 0.000_02);
        assert_eq!(integer & 0xffff, 0x1234);
        assert_eq!(fraction & 0xffff, 0x5678);
    }

    #[test]
    fn expanded_projection_retains_npcs_in_adjacent_acres_only() {
        assert!(should_retain_neighbor_actor(1, 0, 4, 6, 5, 6));
        assert!(should_retain_neighbor_actor(1, 0, 4, 5, 5, 6));
        assert!(!should_retain_neighbor_actor(1, 0, 3, 6, 5, 6));
        assert!(!should_retain_neighbor_actor(0, 0, 5, 6, 5, 6));
        assert!(!should_retain_neighbor_actor(1, 1 << 4, 5, 6, 5, 6));
        assert!(!should_retain_neighbor_actor(1, 0, -1, 6, 5, 6));
    }

    #[test]
    fn culling_uses_the_effective_wide_fov_and_zoom_scale() {
        // A point outside the native horizontal clip range enters it after the
        // 75% zoom/wide-FOV scale used by camera_clip_scale in gxrender.rs.
        let point = [1.1, 0.4];
        let zoom_75 = [0.75, 0.75];
        assert!(projection_expands_visibility(zoom_75[0], zoom_75[1]));
        let scaled = scaled_cull_position(point, zoom_75);
        assert!(point[0].abs() > 1.0);
        assert!(scaled[0].abs() <= 1.0);
        assert!(scaled[1].abs() <= 1.0);
        assert!(!projection_expands_visibility(1.0, 1.0));
    }
}
