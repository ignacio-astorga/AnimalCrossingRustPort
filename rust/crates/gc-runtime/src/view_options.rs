//! Presentation adapters for the GAFE01 revision 0 guest. The original field
//! scheduler, DMA, actor lifecycle, and transition state machines keep ownership.

use crate::{Ctx, RAM_SIZE};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub const HOOKS: &[(u32, &str)] = &[
    (0x8180_EA0C, "Camera2_ChangeCameraPos_inBlock"),
    (0x8180_497C, "Actor_cull_check"),
    (0x8183_6C74, "mFI_BGDisplayListRefresh"),
];

const AREA_INFO: u32 = 0x8272_5908;
const ACTOR_CAMERA_POS: u32 = 0x124;
const ORIGINAL_AREAS: [f32; 6] = [280.0, 360.0, 640.0, 380.0, 400.0, 640.0];
const EARLY_AREAS: [f32; 6] = [316.0, 324.0, 640.0, 390.0, 390.0, 640.0];

// Two normalized scales and one flag are published together by the renderer.
// Bit 63 is free because both scales are nonnegative.
static OPTIONS: AtomicU64 = AtomicU64::new((1.0f32.to_bits() as u64) << 32 | 1.0f32.to_bits() as u64);

pub fn set_projection([x, y]: [f32; 2], smooth_acres: bool) {
    OPTIONS.store((u64::from(smooth_acres) << 63) | ((y.to_bits() as u64) << 32) | x.to_bits() as u64, Relaxed);
}

fn memory_span(ptr: u32, size: usize) -> bool {
    ptr & 3 == 0 && (0x8000_0000..0x8400_0000).contains(&ptr)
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
            Some((x < 1.0 || y < 1.0) && cull_with_projection(c, addr, x, y))
        }
        0x8183_6C74 => {
            update_preload(c, smooth);
            Some(false) // Let the original request and complete DMA through its normal path.
        }
        _ => None,
    }
}

fn update_preload(c: &mut Ctx, enabled: bool) {
    // The recompiled mFI_InitAreaInfo initializes this flag and six floats.
    // Keep the existing four slots, including the game's eviction and DMA rules.
    if c.ld(AREA_INFO.into(), 4) != 1 {
        return;
    }
    let read_areas = std::array::from_fn(|i| read_f32(c, AREA_INFO + 8 + i as u32 * 4));
    let (from, to) = if enabled { (ORIGINAL_AREAS, EARLY_AREAS) } else { (EARLY_AREAS, ORIGINAL_AREAS) };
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
    let Some(pos) = c.gpr(3).checked_add(ACTOR_CAMERA_POS) else { return false };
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
    write_f32(c, pos, x * x_scale);
    write_f32(c, pos + 4, y * y_scale);
    c.call_orig(addr);
    write_f32(c, pos, x);
    write_f32(c, pos + 4, y);
    true
}
