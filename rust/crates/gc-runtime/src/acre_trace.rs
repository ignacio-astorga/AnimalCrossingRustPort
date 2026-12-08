//! Opt-in tracing for the original acre background-slot scheduler.
//!
//! Enable with `AC_ACRE_TRACE=1`. The guest game still owns the scheduler and all data; these
//! hooks call the original function exactly once and only inspect guest RAM around it.

use crate::{Ctx, RAM_SIZE};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

pub const HOOKS: &[(u32, &str)] = &[
    (0x8183_5EA0, "mFI_DmaBg_sub"),
    (0x8183_5EC4, "mFI_DmaBg"),
    (0x8183_67E0, "mFI_GetBGDisplayListRom"),
    (0x8183_6854, "mFI_GetBGDisplayListRom_XLU"),
    (0x818B_3650, "aFD_DrawBg"),
    (0x818B_369C, "aFD_DrawXluBg"),
    (0x818B_3B68, "Bg_Draw_Actor_draw"),
    (0x818A_4590, "aBC_setupActor"),
    (0x8180_5670, "Actor_info_make_actor"),
];

// GAFE01 Rev. 0 foresta.rel addresses, derived from ac-decomp symbols.txt and REL BSS base.
const G_FDINFO_PTR: u32 = 0x8272_5760;
const REGISTER_BG_INFO: u32 = 0x8272_58C8;
const SLOT_COUNT: usize = 4;
const SLOT_BYTES: u32 = 12;
const REGISTER_BYTES: u32 = 16;
const ACRE_SIZE: f32 = 640.0; // 40-unit tiles × 16 tiles per acre in m_field_info.h

static ENABLED: OnceLock<bool> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();
static SEQUENCE: AtomicU64 = AtomicU64::new(0);
static DRAW_FRAME: AtomicU64 = AtomicU64::new(0);
static TRACE_UNTIL_DRAW_FRAME: AtomicU64 = AtomicU64::new(0);
static CURRENT_BX: AtomicI64 = AtomicI64::new(i64::MIN);
static CURRENT_BZ: AtomicI64 = AtomicI64::new(i64::MIN);
static BAD_POSITION_LOGGED: AtomicBool = AtomicBool::new(false);
static OPAQUE_LISTS: AtomicU64 = AtomicU64::new(0);
static TRANSLUCENT_LISTS: AtomicU64 = AtomicU64::new(0);
static ADJACENT_NOT_READY: AtomicU64 = AtomicU64::new(0);
static LAST_OPAQUE_PTR: AtomicU64 = AtomicU64::new(0);
static LAST_OPAQUE_BX: AtomicI64 = AtomicI64::new(-1);
static LAST_OPAQUE_BZ: AtomicI64 = AtomicI64::new(-1);
static LAST_OPAQUE_STATE: AtomicU64 = AtomicU64::new(2); // 0=pending, 1=ready, 2=untracked
static LAST_OPAQUE_ADJACENT: AtomicU64 = AtomicU64::new(0);
static LAST_XLU_PTR: AtomicU64 = AtomicU64::new(0);
static LAST_XLU_BX: AtomicI64 = AtomicI64::new(-1);
static LAST_XLU_BZ: AtomicI64 = AtomicI64::new(-1);
static LAST_XLU_STATE: AtomicU64 = AtomicU64::new(2);
static LAST_XLU_ADJACENT: AtomicU64 = AtomicU64::new(0);
static BIRTH_SETUP_DEPTH: AtomicU64 = AtomicU64::new(0);
const LINE_LIMIT: u64 = 20_000;

fn enabled() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("AC_ACRE_TRACE").is_some_and(|v| v == "1"))
}

fn elapsed_ms() -> f64 {
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

fn emit(message: impl FnOnce(f64) -> String) {
    let sequence = SEQUENCE.fetch_add(1, Relaxed);
    if sequence >= LINE_LIMIT {
        if sequence == LINE_LIMIT {
            crate::diag::log("acre-trace: reached 20000 lines".into());
        }
        return;
    }
    let time = elapsed_ms();
    crate::diag::log(format!(
        "acre-trace seq={sequence} t_ms={:.3} {}",
        time,
        message(time)
    ));
}

fn span(addr: u32, bytes: usize) -> bool {
    addr & 3 == 0
        && (0x8000_0000..0x8400_0000).contains(&addr)
        && gc_core::ram_off(addr)
            .is_some_and(|offset| offset.checked_add(bytes).is_some_and(|end| end <= RAM_SIZE))
}

fn memory_span_bytes(addr: u32, bytes: usize) -> bool {
    (0x8000_0000..0x8400_0000).contains(&addr)
        && gc_core::ram_off(addr)
            .is_some_and(|offset| offset.checked_add(bytes).is_some_and(|end| end <= RAM_SIZE))
}

fn read(c: &mut Ctx, addr: u32, bytes: usize) -> Option<u32> {
    span(addr, bytes).then(|| c.ld(u64::from(addr), bytes) as u32)
}

#[derive(Clone, Copy, Default)]
struct Slot {
    bx: u32,
    bz: u32,
    ready: u32,
    active: u32,
    request_slot: u32,
    rom_start: u32,
    rom_size: u32,
}

fn slots(c: &mut Ctx) -> Option<([Slot; SLOT_COUNT], u32)> {
    let field = read(c, G_FDINFO_PTR, 4)?;
    if field == 0 || !span(field, SLOT_BYTES as usize * SLOT_COUNT) {
        return None;
    }
    let mut result = [Slot::default(); SLOT_COUNT];
    for (i, slot) in result.iter_mut().enumerate() {
        let base = field + 8 + i as u32 * SLOT_BYTES;
        slot.bx = read(c, base, 4)?;
        slot.bz = read(c, base + 4, 4)?;
        slot.ready = read(c, base + 8, 4)?;
        let reg = REGISTER_BG_INFO + i as u32 * REGISTER_BYTES;
        if span(reg, REGISTER_BYTES as usize) {
            slot.active = read(c, reg, 4)?;
            slot.request_slot = read(c, reg + 4, 4)?;
            // The source names these fields unused_rom_start/unused_rom_size: they are
            // bookkeeping only, not a transfer command in this port.
            slot.rom_start = read(c, reg + 8, 4)?;
            slot.rom_size = read(c, reg + 12, 4)?;
        }
    }
    Some((result, field))
}

fn slot_summary(slots: &[Slot; SLOT_COUNT]) -> String {
    slots
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let valid = s.bx != 0xFF && s.bz != 0xFF;
            format!(
                "s{i}={}:({},{}) ready={} sched_active={} sched_slot={} rom={:#x}+{:#x}",
                if valid { "valid" } else { "invalid" },
                s.bx,
                s.bz,
                s.ready,
                s.active,
                s.request_slot,
                s.rom_start,
                s.rom_size
            )
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Called from the existing refresh hook before the original C function runs.
pub fn log_refresh(c: &mut Ctx) {
    if !enabled() {
        return;
    }
    let position = c.gpr(3);
    if !span(position, 12) {
        if !BAD_POSITION_LOGGED.swap(true, Relaxed) {
            emit(|t| {
                format!(
                    "ACRE_POSITION_UNREADABLE gpr3={position:#x} t_ms={t:.3}; position argument was not treated as an acre ID"
                )
            });
        }
        return;
    }
    let x = f32::from_bits(read(c, position, 4).unwrap_or_default());
    let z = f32::from_bits(read(c, position + 8, 4).unwrap_or_default());
    if !x.is_finite() || !z.is_finite() {
        return;
    }
    let (bx, bz) = ((x / ACRE_SIZE) as i32, (z / ACRE_SIZE) as i32);
    let old_bx = CURRENT_BX.swap(i64::from(bx), Relaxed) as i32;
    let old_bz = CURRENT_BZ.swap(i64::from(bz), Relaxed) as i32;
    if old_bx != bx || old_bz != bz {
        let phase = if old_bx == i32::MIN {
            "initial"
        } else {
            "after-position-update-before-refresh-invalidation"
        };
        let state = slots(c)
            .map(|(s, _)| slot_summary(&s))
            .unwrap_or_else(|| "slots=unavailable".into());
        TRACE_UNTIL_DRAW_FRAME.store(DRAW_FRAME.load(Relaxed) + 3, Relaxed);
        emit(|t| {
            format!(
                "ACRE_TRANSITION phase={phase} from=({old_bx},{old_bz}) to=({bx},{bz}) pos=({x:.2},{z:.2}) request_order=refresh-before-mFI_DmaBg t_ms={t:.3} {state}"
            )
        });
    }
}

/// Trace the existing wide-view retention decision without changing its result.
pub fn log_actor_delete_check(c: &mut Ctx, retained_by_port: bool) {
    if !enabled() || DRAW_FRAME.load(Relaxed) > TRACE_UNTIL_DRAW_FRAME.load(Relaxed) {
        return;
    }
    let actor = c.gpr(3);
    if !memory_span_bytes(actor, 0x24) {
        return;
    }
    let (name, bx, bz, state) = (
        c.ld(u64::from(actor + 6), 2) as u16,
        c.ld(u64::from(actor + 8), 1) as u8 as i8,
        c.ld(u64::from(actor + 9), 1) as u8 as i8,
        c.ld(u64::from(actor + 0x20), 4) as u32,
    );
    let current = (
        CURRENT_BX.load(Relaxed) as i32,
        CURRENT_BZ.load(Relaxed) as i32,
    );
    emit(|t| {
        format!(
            "ACTOR_DELETE_CHECK ptr={actor:#x} name_id={name:#06x} acre=({bx},{bz}) current={:?} state={state:#x} port_retained={retained_by_port} t_ms={t:.3}",
            current
        )
    });
}

pub fn call(c: &mut Ctx, addr: u32) -> Option<bool> {
    if !enabled() {
        return None;
    }
    match addr {
        // This loop only flips one already-requested slot's dma_loaded flag; it does not copy
        // bytes. Capture the state around the original scheduler call without replacing it.
        0x8183_5EC4 => {
            let before = slots(c)
                .map(|(s, _)| slot_summary(&s))
                .unwrap_or_else(|| "slots=unavailable".into());
            emit(|t| {
                format!(
                    "BG_SLOT_SERVICE_BEGIN draw_frame={} t_ms={t:.3} slots=[{before}]",
                    DRAW_FRAME.load(Relaxed)
                )
            });
            c.call_orig(addr);
            let after = slots(c)
                .map(|(s, _)| slot_summary(&s))
                .unwrap_or_else(|| "slots=unavailable".into());
            emit(|t| {
                format!(
                    "BG_SLOT_SERVICE_END draw_frame={} t_ms={t:.3} before=[{before}] after=[{after}]",
                    DRAW_FRAME.load(Relaxed)
                )
            });
            Some(true)
        }
        // Source-level completion marker: mFI_DmaBg_sub sets bg_draw_info[slot].dma_loaded.
        0x8183_5EA0 => {
            let rec = c.gpr(3);
            let before = if span(rec, REGISTER_BYTES as usize) {
                format!(
                    "active={} slot={} rom={:#x}+{:#x}",
                    read(c, rec, 4).unwrap_or(0),
                    read(c, rec + 4, 4).unwrap_or(0),
                    read(c, rec + 8, 4).unwrap_or(0),
                    read(c, rec + 12, 4).unwrap_or(0)
                )
            } else {
                format!("record={rec:#x} invalid")
            };
            emit(|t| {
                format!(
                    "BG_SLOT_MARK_BEGIN draw_frame={} t_ms={t:.3} record=[{before}]",
                    DRAW_FRAME.load(Relaxed)
                )
            });
            c.call_orig(addr);
            let after = slots(c)
                .map(|(s, _)| slot_summary(&s))
                .unwrap_or_else(|| "slots=unavailable".into());
            emit(|t| {
                format!(
                    "BG_SLOT_MARK_END draw_frame={} t_ms={t:.3} record=[{before}] after=[{after}]",
                    DRAW_FRAME.load(Relaxed)
                )
            });
            Some(true)
        }
        // A display-list pointer lookup is the observable data path. The 4-slot loaded flag is
        // reported separately so logs can reveal whether a neighbor list is requested early.
        0x8183_67E0 | 0x8183_6854 => {
            let (bx, bz) = (c.gpr(3) as i32, c.gpr(4) as i32);
            c.call_orig(addr);
            let list = c.gpr(3);
            let slot_ready = slots(c).and_then(|(ss, _)| {
                ss.iter()
                    .find(|s| s.bx == bx as u32 && s.bz == bz as u32)
                    .map(|s| s.ready != 0)
            });
            let slot_state = match slot_ready {
                Some(true) => "ready",
                Some(false) => "pending",
                None => "untracked",
            };
            let current = (
                CURRENT_BX.load(Relaxed) as i32,
                CURRENT_BZ.load(Relaxed) as i32,
            );
            let adjacent =
                (bx - current.0).abs() <= 1 && (bz - current.1).abs() <= 1 && (bx, bz) != current;
            let detail = list != 0
                && (DRAW_FRAME.load(Relaxed) <= TRACE_UNTIL_DRAW_FRAME.load(Relaxed)
                    || (adjacent && slot_ready != Some(true)));
            let state = match slot_ready {
                Some(true) => 1,
                Some(false) => 0,
                None => 2,
            };
            if addr == 0x8183_67E0 {
                LAST_OPAQUE_PTR.store(u64::from(list), Relaxed);
                LAST_OPAQUE_BX.store(i64::from(bx), Relaxed);
                LAST_OPAQUE_BZ.store(i64::from(bz), Relaxed);
                LAST_OPAQUE_STATE.store(state, Relaxed);
                LAST_OPAQUE_ADJACENT.store(u64::from(adjacent), Relaxed);
            } else {
                LAST_XLU_PTR.store(u64::from(list), Relaxed);
                LAST_XLU_BX.store(i64::from(bx), Relaxed);
                LAST_XLU_BZ.store(i64::from(bz), Relaxed);
                LAST_XLU_STATE.store(state, Relaxed);
                LAST_XLU_ADJACENT.store(u64::from(adjacent), Relaxed);
            }
            if detail {
                emit(|t| {
                    format!(
                        "BG_LIST_LOOKUP kind={} acre=({bx},{bz}) ptr={list:#x} slot_state={slot_state} adjacent={adjacent} t_ms={t:.3}",
                        if addr == 0x8183_67E0 {
                            "opaque"
                        } else {
                            "translucent"
                        }
                    )
                });
            }
            Some(true)
        }
        // These functions are the exact points where the background Gfx pointer is emitted as
        // a display-list command (opaque and translucent paths respectively).
        0x818B_3650 | 0x818B_369C => {
            let ptr = c.gpr(3);
            let opaque = addr == 0x818B_3650;
            let (last_ptr, bx, bz, state, adjacent) = if opaque {
                (
                    LAST_OPAQUE_PTR.load(Relaxed) as u32,
                    LAST_OPAQUE_BX.load(Relaxed) as i32,
                    LAST_OPAQUE_BZ.load(Relaxed) as i32,
                    LAST_OPAQUE_STATE.load(Relaxed),
                    LAST_OPAQUE_ADJACENT.load(Relaxed) != 0,
                )
            } else {
                (
                    LAST_XLU_PTR.load(Relaxed) as u32,
                    LAST_XLU_BX.load(Relaxed) as i32,
                    LAST_XLU_BZ.load(Relaxed) as i32,
                    LAST_XLU_STATE.load(Relaxed),
                    LAST_XLU_ADJACENT.load(Relaxed) != 0,
                )
            };
            let detail = DRAW_FRAME.load(Relaxed) <= TRACE_UNTIL_DRAW_FRAME.load(Relaxed)
                || (adjacent && state != 1);
            c.call_orig(addr);
            if ptr != 0 && ptr == last_ptr {
                let slot_state = match state {
                    0 => "pending",
                    1 => "ready",
                    _ => "untracked",
                };
                if opaque {
                    OPAQUE_LISTS.fetch_add(1, Relaxed);
                } else {
                    TRANSLUCENT_LISTS.fetch_add(1, Relaxed);
                }
                if adjacent && state != 1 {
                    ADJACENT_NOT_READY.fetch_add(1, Relaxed);
                }
                if detail {
                    emit(|t| {
                        format!(
                            "BG_DISPLAY_LIST_EMIT kind={} acre=({bx},{bz}) ptr={ptr:#x} slot_state={slot_state} adjacent={adjacent} draw_frame={} t_ms={t:.3}",
                            if opaque { "opaque" } else { "translucent" },
                            DRAW_FRAME.load(Relaxed)
                        )
                    });
                }
            } else if ptr != 0 && detail {
                emit(|t| {
                    format!(
                        "BG_DISPLAY_LIST_EMIT kind={} ptr={ptr:#x} acre=unmatched draw_frame={} t_ms={t:.3}",
                        if opaque { "opaque" } else { "translucent" },
                        DRAW_FRAME.load(Relaxed)
                    )
                });
            }
            Some(true)
        }
        // One field background actor draw contains the nine neighboring-acre candidates.
        0x818B_3B68 => {
            let frame = DRAW_FRAME.fetch_add(1, Relaxed) + 1;
            OPAQUE_LISTS.store(0, Relaxed);
            TRANSLUCENT_LISTS.store(0, Relaxed);
            ADJACENT_NOT_READY.store(0, Relaxed);
            LAST_OPAQUE_PTR.store(0, Relaxed);
            LAST_XLU_PTR.store(0, Relaxed);
            c.call_orig(addr);
            let opaque = OPAQUE_LISTS.load(Relaxed);
            let translucent = TRANSLUCENT_LISTS.load(Relaxed);
            let early = ADJACENT_NOT_READY.load(Relaxed);
            emit(|t| {
                format!(
                    "BG_DRAW_SUMMARY draw_frame={frame} opaque_lists_emitted={opaque} translucent_lists_emitted={translucent} adjacent_lists_emitted_without_loaded_slot={early} t_ms={t:.3}"
                )
            });
            Some(true)
        }
        // Nookery's borderless-acres implementation calls this setup routine for adjacent blocks
        // when the player changes quadrant. Trace the stock port's calls to establish whether
        // those neighboring actors are born at all; do not initiate extra setup here.
        0x818A_4590 => {
            let (controller, game) = (c.gpr(3), c.gpr(4));
            // GAFE01's setup routine reads GAME_PLAY::block_table rather than receiving coordinates.
            let (bx, bz) = if memory_span_bytes(game, 0xe6) {
                (
                    c.ld(u64::from(game + 0xe4), 1) as i8 as i32,
                    c.ld(u64::from(game + 0xe5), 1) as i8 as i32,
                )
            } else {
                (-1, -1)
            };
            let current = (
                CURRENT_BX.load(Relaxed) as i32,
                CURRENT_BZ.load(Relaxed) as i32,
            );
            let depth = BIRTH_SETUP_DEPTH.fetch_add(1, Relaxed);
            if depth == 0 {
                emit(|t| {
                    format!(
                        "ACTOR_BLOCK_SETUP_BEGIN controller={controller:#x} game={game:#x} target=({bx},{bz}) current={current:?} adjacent={} t_ms={t:.3}",
                        (bx - current.0).abs() <= 1
                            && (bz - current.1).abs() <= 1
                            && (bx, bz) != current
                    )
                });
            }
            c.call_orig(addr);
            BIRTH_SETUP_DEPTH.fetch_sub(1, Relaxed);
            if depth == 0 {
                emit(|t| {
                    format!(
                        "ACTOR_BLOCK_SETUP_END target=({bx},{bz}) current={current:?} t_ms={t:.3}"
                    )
                });
            }
            Some(true)
        }
        // Record each actor returned by the existing acre setup routine so tree/prop creation
        // can be distinguished from background display-list availability.
        0x8180_5670 if BIRTH_SETUP_DEPTH.load(Relaxed) > 0 => {
            let requested_profile = c.gpr(5) as u16;
            c.call_orig(addr);
            let actor = c.gpr(3);
            if actor != 0 && memory_span_bytes(actor, 0x0A) {
                let (profile, name, bx, bz) = (
                    c.ld(u64::from(actor), 2) as u16,
                    c.ld(u64::from(actor + 6), 2) as u16,
                    c.ld(u64::from(actor + 8), 1) as u8 as i8,
                    c.ld(u64::from(actor + 9), 1) as u8 as i8,
                );
                emit(|t| {
                    format!(
                        "ACTOR_BIRTH actor={actor:#x} requested_profile={requested_profile} profile={profile} name_id={name:#06x} acre=({bx},{bz}) t_ms={t:.3}"
                    )
                });
            }
            Some(true)
        }
        _ => None,
    }
}
