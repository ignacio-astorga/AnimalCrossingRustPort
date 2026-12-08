//! Memory card emulation at the CARD API level (slot A present, slot B empty).
//!
//! The SDK's EXI-level driver can't be used as-is: unlocking a card runs a challenge on the
//! DSP. Instead `hle.rs` routes the public CARD* functions here. Files live in memory and are
//! persisted after every change. The default is in the per-user data directory so replacing
//! the application folder does not silently select a new empty card.
//!
//! Card: 4 Mbit (59 user blocks of 8 KiB), like the standard "Memory Card 59".

use crate::{Ctx, CtxExt, Machine};
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

pub const SECTOR_SIZE: u32 = 8192;
pub const USER_BLOCKS: u32 = 59;
pub const MAX_FILES: usize = 127;
const MEM_SIZE_MBIT: u32 = 4;
const MAX_CARD_FILE_BYTES: u64 =
    12 + MAX_FILES as u64 * 62 + USER_BLOCKS as u64 * SECTOR_SIZE as u64 + 4;

pub const READY: i32 = 0;
pub const BUSY: i32 = -1;
pub const WRONGDEVICE: i32 = -2;
pub const NOCARD: i32 = -3;
pub const FATAL: i32 = -128;
pub const NOFILE: i32 = -4;
pub const EXIST: i32 = -7;
pub const INSSPACE: i32 = -9;
pub const NOPERM: i32 = -10;
pub const LIMIT: i32 = -11;
pub const NAMETOOLONG: i32 = -12;

/// Mirrors the user-settable part of CARDStat.
#[derive(Clone, Default)]
pub struct Entry {
    pub name: [u8; 32],
    pub game: [u8; 4],
    pub company: [u8; 2],
    pub time: u32,
    pub banner_format: u8,
    pub icon_addr: u32,
    pub icon_format: u16,
    pub icon_speed: u16,
    pub comment_addr: u32,
    /// CARDDir permission bits (CARD_ATTR_PUBLIC 0x04, NO_COPY 0x08, NO_MOVE 0x10, GLOBAL 0x20).
    pub permission: u8,
    pub copy_times: u8,
    pub data: Vec<u8>,
}

/// CARDCreate gives new files CARD_ATTR_PUBLIC, as the SDK does.
const ATTR_PUBLIC: u8 = 0x04;
const GAME_ID: [u8; 4] = *b"GAFE";
const COMPANY_ID: [u8; 2] = *b"01";

impl Entry {
    fn blocks(&self) -> u32 {
        (self.data.len() as u32).div_ceil(SECTOR_SIZE)
    }
}

#[derive(Default)]
pub struct Card {
    pub files: Vec<Option<Entry>>,
    pub mounted: bool,
    persistence_blocked: bool,
}

fn card() -> &'static Mutex<Card> {
    static C: std::sync::OnceLock<Mutex<Card>> = std::sync::OnceLock::new();
    C.get_or_init(|| Mutex::new(load()))
}

fn empty_card(persistence_blocked: bool) -> Card {
    Card {
        files: vec![None; MAX_FILES],
        mounted: false,
        persistence_blocked,
    }
}

fn path() -> PathBuf {
    std::env::var_os("AC_MEMCARD")
        .map(PathBuf::from)
        .unwrap_or_else(default_path)
}

/// Path used by the host's data panel.
pub fn storage_path() -> PathBuf {
    path()
}

/// Validate one complete persisted snapshot and copy its contents to a new backup.
/// The running game can keep saving atomically to its own path.
pub fn backup_persisted() -> Result<PathBuf, String> {
    backup_at(&path())
}

fn backup_at(source: &Path) -> Result<PathBuf, String> {
    let snapshot = load_from(source)?.ok_or("Todavía no hay una tarjeta guardada")?;
    let root = source.with_file_name("copias");
    std::fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    for sequence in 1..=1000 {
        let folder = root.join(format!("{sequence:04}"));
        match std::fs::create_dir(&folder) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
        let destination = folder.join("slotA.bin");
        if let Err(error) = save_to(&snapshot, &destination) {
            let _ = std::fs::remove_dir(&folder);
            return Err(error);
        }
        return Ok(destination);
    }
    Err("La carpeta contiene 1000 copias".into())
}

fn default_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));

    base.map(|dir| dir.join("AnimalCrossingRustPort/memcard/slotA.bin"))
        .or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|p| p.join("memcard/slotA.bin")))
        })
        .unwrap_or_else(|| PathBuf::from("memcard/slotA.bin"))
}

fn legacy_paths(primary: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("AC_LAUNCH_DIR").map(PathBuf::from) {
        dirs.push(dir);
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    if let Ok(dir) = std::env::current_dir() {
        dirs.push(dir);
    }
    dirs.into_iter()
        .map(|dir| dir.join("memcard/slotA.bin"))
        .filter(|legacy| legacy != primary)
        .collect()
}

// ---- persistence: "ACRECARD" v3, then per slot: present u8, header fields, data, CRC32 ----
// v2 adds permission + copy count after the comment address; v1 files load as public.
// v3 appends CRC-32/ISO-HDLC over every preceding byte. Older files remain readable.

fn load() -> Card {
    let primary = path();
    if std::env::var_os("AC_MEMCARD").is_some() {
        return match load_from(&primary) {
            Ok(Some(card)) => card,
            Ok(None) => empty_card(false),
            Err(error) => {
                eprintln!(
                    "Memory card {} rejected: {error}; preserving the file and disabling writes",
                    primary.display()
                );
                empty_card(true)
            }
        };
    }
    match load_from_or_migrate(&primary, &legacy_paths(&primary)) {
        Ok(Some(card)) => card,
        Ok(None) => empty_card(false),
        Err(error) => {
            eprintln!(
                "Memory card {} rejected: {error}; preserving the file and disabling writes",
                primary.display()
            );
            empty_card(true)
        }
    }
}

fn load_from_or_migrate(primary: &Path, legacy_paths: &[PathBuf]) -> Result<Option<Card>, String> {
    match load_from(primary)? {
        Some(card) => return Ok(Some(card)),
        None => {}
    }
    for legacy in legacy_paths {
        let card = match load_from(legacy) {
            Ok(Some(card)) => card,
            Ok(None) => continue,
            Err(error) => {
                eprintln!(
                    "Legacy memory card {} rejected: {error}; leaving it untouched",
                    legacy.display()
                );
                continue;
            }
        };
        if let Some(parent) = primary.parent() {
            if let Err(error) = std::fs::create_dir_all(parent)
                .and_then(|()| std::fs::copy(&legacy, &primary).map(|_| ()))
            {
                eprintln!(
                    "Could not migrate memory card from {} to {}: {error}; continuing with the original card",
                    legacy.display(),
                    primary.display()
                );
            } else {
                eprintln!(
                    "Migrated memory card from {} to {}",
                    legacy.display(),
                    primary.display()
                );
            }
        }
        return Ok(Some(card));
    }
    Ok(None)
}

fn load_from(file: &Path) -> Result<Option<Card>, String> {
    let source = match std::fs::File::open(file) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("Memory card {}: result=not-found", file.display());
            return Ok(None);
        }
        Err(error) => return Err(format!("could not open file: {error}")),
    };
    let file_size = source
        .metadata()
        .map_err(|error| format!("could not read file metadata: {error}"))?
        .len();
    if file_size > MAX_CARD_FILE_BYTES {
        return Err(format!(
            "file size {file_size} exceeds maximum {} bytes",
            MAX_CARD_FILE_BYTES
        ));
    }
    let mut b = Vec::with_capacity(file_size as usize);
    {
        use std::io::Read;
        source
            .take(MAX_CARD_FILE_BYTES + 1)
            .read_to_end(&mut b)
            .map_err(|error| format!("could not read complete file: {error}"))?;
    }
    if b.len() as u64 > MAX_CARD_FILE_BYTES {
        return Err(format!(
            "file grew beyond maximum {} bytes while being read",
            MAX_CARD_FILE_BYTES
        ));
    }
    if b.len() < 12 {
        return Err(format!(
            "file is too short ({} bytes; need at least 12)",
            b.len()
        ));
    }
    if &b[..8] != b"ACRECARD" {
        return Err("header magic does not match ACRECARD".into());
    }
    let version = u32::from_le_bytes(b[8..12].try_into().unwrap());
    if !(1..=3).contains(&version) {
        return Err(format!("unsupported format version {version}"));
    }
    let (payload_end, checksum_report) = if version == 3 {
        if b.len() < 16 {
            return Err("version 3 file is too short to contain its checksum".into());
        }
        let data_end = b.len() - 4;
        let expected = u32::from_le_bytes(b[data_end..].try_into().unwrap());
        let actual = crc32(&b[..data_end]);
        if actual != expected {
            return Err(format!(
                "checksum mismatch: calculated {actual:08x}, stored {expected:08x}"
            ));
        }
        (
            data_end,
            format!("checksum={actual:08x} expected={expected:08x}"),
        )
    } else {
        (b.len(), "checksum=legacy-absent".to_string())
    };
    let mut p: usize = 12;
    let mut take = |n: usize| -> Result<&[u8], String> {
        let end = p
            .checked_add(n)
            .ok_or_else(|| "file offset overflow".to_string())?;
        let s = b
            .get(p..end)
            .filter(|_| end <= payload_end)
            .ok_or_else(|| format!("truncated entry at byte {p}"))?;
        p += n;
        Ok(s)
    };
    let u32_ = |s: &[u8]| u32::from_le_bytes(s.try_into().unwrap());
    let u16_ = |s: &[u8]| u16::from_le_bytes(s.try_into().unwrap());
    let mut files = vec![None; MAX_FILES];
    let mut used_blocks = 0u32;
    for slot in files.iter_mut() {
        match take(1)?[0] {
            0 => continue,
            1 => {}
            marker => return Err(format!("invalid entry marker {marker} at byte {}", p - 1)),
        }
        let mut e = Entry::default();
        e.name.copy_from_slice(take(32)?);
        e.game.copy_from_slice(take(4)?);
        e.company.copy_from_slice(take(2)?);
        e.time = u32_(take(4)?);
        e.banner_format = take(1)?[0];
        e.icon_addr = u32_(take(4)?);
        e.icon_format = u16_(take(2)?);
        e.icon_speed = u16_(take(2)?);
        e.comment_addr = u32_(take(4)?);
        if version >= 2 {
            e.permission = take(1)?[0];
            e.copy_times = take(1)?[0];
        } else {
            e.permission = ATTR_PUBLIC;
        }
        let len = u32_(take(4)?) as usize;
        if len > (USER_BLOCKS * SECTOR_SIZE) as usize {
            return Err(format!("entry data length {len} exceeds card capacity"));
        }
        used_blocks = used_blocks.saturating_add((len as u32).div_ceil(SECTOR_SIZE));
        if used_blocks > USER_BLOCKS {
            return Err(format!(
                "entry data uses {used_blocks} blocks; card capacity is {USER_BLOCKS}"
            ));
        }
        e.data = take(len)?.to_vec();
        *slot = Some(e);
    }
    if p != payload_end {
        return Err(format!(
            "{} unexpected trailing payload bytes",
            payload_end - p
        ));
    }
    let mut migrated_ids = 0usize;
    for entry in files.iter_mut().flatten() {
        let known_animal_crossing_file = matches!(
            c_name(&entry.name),
            b"DobutsunomoriP_MURA" | b"DobutsunomoriP_F_SAVE"
        );
        if known_animal_crossing_file && entry.game == [0; 4] && entry.company == [0; 2] {
            entry.game = GAME_ID;
            entry.company = COMPANY_ID;
            migrated_ids += 1;
        }
    }
    if migrated_ids != 0 {
        eprintln!(
            "Memory card {}: restored GAFE01 identity for {migrated_ids} legacy Animal Crossing save entr(y/ies) with empty IDs",
            file.display()
        );
    }
    eprintln!(
        "Memory card {}: result=loaded format=ACRECARD-v{version} size={} bytes {checksum_report}",
        file.display(),
        b.len()
    );
    Ok(Some(Card {
        files,
        mounted: false,
        persistence_blocked: false,
    }))
}

fn save(c: &Card) {
    if c.persistence_blocked {
        eprintln!("Memory card writes disabled because the existing file failed validation");
        return;
    }
    if let Err(error) = save_to(c, &path()) {
        eprintln!("Could not persist memory card: {error}");
    }
}

fn save_to(c: &Card, p: &Path) -> Result<(), String> {
    if c.persistence_blocked {
        return Err("writes are blocked because the current card failed validation".into());
    }
    let mut b = Vec::new();
    b.extend_from_slice(b"ACRECARD");
    b.extend_from_slice(&3u32.to_le_bytes());
    for f in &c.files {
        match f {
            None => b.push(0),
            Some(e) => {
                b.push(1);
                b.extend_from_slice(&e.name);
                b.extend_from_slice(&e.game);
                b.extend_from_slice(&e.company);
                b.extend_from_slice(&e.time.to_le_bytes());
                b.push(e.banner_format);
                b.extend_from_slice(&e.icon_addr.to_le_bytes());
                b.extend_from_slice(&e.icon_format.to_le_bytes());
                b.extend_from_slice(&e.icon_speed.to_le_bytes());
                b.extend_from_slice(&e.comment_addr.to_le_bytes());
                b.push(e.permission);
                b.push(e.copy_times);
                b.extend_from_slice(&(e.data.len() as u32).to_le_bytes());
                b.extend_from_slice(&e.data);
            }
        }
    }
    let checksum = crc32(&b);
    b.extend_from_slice(&checksum.to_le_bytes());
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|error| format!("could not create {}: {error}", dir.display()))?;
    }
    let tmp = p.with_extension(format!("tmp-{}", std::process::id()));
    let write_result = (|| {
        use std::io::Write;
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&b)?;
        file.sync_all()?;
        replace_persisted_file(&tmp, p)?;
        Ok::<(), std::io::Error>(())
    })();
    if let Err(error) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("could not replace {}: {error}", p.display()));
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_persisted_file(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

#[cfg(windows)]
fn replace_persisted_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let from: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: both slices are NUL-terminated UTF-16 paths that remain alive for the call;
    // MoveFileExW reads them synchronously and does not retain either pointer.
    let succeeded = unsafe {
        windows_sys::Win32::Storage::FileSystem::MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
                | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

#[cfg(test)]
mod persistence_tests {
    use super::*;

    #[test]
    fn crc32_matches_iso_hdlc_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn backup_keeps_original_and_rejects_bad_checksum() {
        let directory = std::env::temp_dir().join(format!(
            "ac-card-backup-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&directory).unwrap();
        let source = directory.join("slotA.bin");
        assert!(backup_at(&source).is_err());
        let mut card = empty_card(false);
        let mut entry = Entry::default();
        entry.name[..4].copy_from_slice(b"Town");
        entry.game = GAME_ID;
        entry.company = COMPANY_ID;
        entry.data = vec![0x5A; SECTOR_SIZE as usize];
        card.files[0] = Some(entry);
        save_to(&card, &source).unwrap();
        let original = std::fs::read(&source).unwrap();

        let first = backup_at(&source).unwrap();
        let second = backup_at(&source).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first).unwrap(), original);
        assert_eq!(std::fs::read(second).unwrap(), original);
        assert_eq!(std::fs::read(&source).unwrap(), original);

        let mut corrupt = original;
        corrupt[12] ^= 1;
        std::fs::write(&source, &corrupt).unwrap();
        assert!(
            backup_at(&source)
                .unwrap_err()
                .contains("checksum mismatch")
        );
        assert_eq!(std::fs::read(&source).unwrap(), corrupt);
        assert_eq!(
            std::fs::read_dir(directory.join("copias")).unwrap().count(),
            2
        );
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn probe_busy_retries_recover_and_stop_on_absent_media() {
        let mut results = [BUSY, BUSY, READY].into_iter();
        assert_eq!(
            probe_with_retries(|| results.next().unwrap_or(BUSY), 500),
            READY
        );

        let mut attempts = 0;
        assert_eq!(
            probe_with_retries(
                || {
                    attempts += 1;
                    NOCARD
                },
                500
            ),
            NOCARD
        );
        assert_eq!(attempts, 1, "NOCARD is not a transient result");

        assert_eq!(probe_with_retries(|| BUSY, 3), BUSY);
    }

    #[test]
    fn probe_mount_no_file_and_unmount_results_are_consistent() {
        let mut card = empty_card(false);
        assert_eq!(probe_result(0), READY);
        assert_eq!(probe_result(1), NOCARD);
        assert_eq!(
            status_result(&card, 0, 0),
            NOCARD,
            "status requires a mounted card"
        );
        assert_eq!(mount_channel(&mut card, 0), READY);
        assert!(card.mounted);
        assert_eq!(status_result(&card, 0, 0), NOFILE);
        assert!(card.mounted, "NOFILE must not detach the card");

        card.files[0] = Some(Entry::default());
        for _ in 0..100 {
            assert_eq!(status_result(&card, 0, 0), READY);
        }
        assert_eq!(unmount_channel(&mut card, 0), READY);
        assert!(!card.mounted);
        assert_eq!(status_result(&card, 0, 0), NOCARD);
        assert_eq!(unmount_channel(&mut card, 0), NOCARD);
    }

    #[test]
    fn concurrent_card_status_reads_are_serialized_by_the_card_mutex() {
        use std::sync::Arc;
        let mut card = empty_card(false);
        card.mounted = true;
        card.files[0] = Some(Entry::default());
        let shared = Arc::new(Mutex::new(card));
        let workers: Vec<_> = (0..2)
            .map(|_| {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || {
                    for _ in 0..1000 {
                        let card = shared.lock().unwrap();
                        assert_eq!(status_result(&card, 0, 0), READY);
                        assert_eq!(status_result(&card, 0, 1), NOFILE);
                        assert!(card.mounted);
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().expect("status worker panicked");
        }
    }

    #[test]
    fn acrecard_round_trip_and_truncated_file() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-test-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("slotA.bin");
        let mut files = vec![None; MAX_FILES];
        let mut entry = Entry::default();
        entry.name[..4].copy_from_slice(b"Town");
        entry.game = *b"GAFE";
        entry.company = *b"01";
        entry.permission = ATTR_PUBLIC;
        entry.data = (0..SECTOR_SIZE).map(|n| (n % 251) as u8).collect();
        files[0] = Some(entry);
        let card = Card {
            files,
            mounted: false,
            persistence_blocked: false,
        };
        save_to(&card, &file).unwrap();
        let before = std::fs::read(&file).unwrap();
        let loaded = load_from(&file).unwrap().expect("valid card must load");
        assert_eq!(
            loaded.files[0].as_ref().unwrap().data,
            card.files[0].as_ref().unwrap().data
        );
        save_to(&loaded, &file).unwrap();
        assert_eq!(
            std::fs::read(&file).unwrap(),
            before,
            "unchanged card must be byte-identical"
        );
        std::fs::write(&file, &before[..before.len() - 1]).unwrap();
        assert!(
            load_from(&file).is_err(),
            "truncated card must be rejected explicitly"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[cfg_attr(
        miri,
        ignore = "100-iteration filesystem soak runs in the normal test suite"
    )]
    fn valid_slot_load_is_repeatable_for_100_iterations() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-repeat-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("slotA.bin");
        let mut files = vec![None; MAX_FILES];
        let mut entry = Entry::default();
        entry.name[..4].copy_from_slice(b"Town");
        entry.game = *b"GAFE";
        entry.company = *b"01";
        entry.data = vec![0xA5; 17];
        files[0] = Some(entry);
        save_to(
            &Card {
                files,
                mounted: false,
                persistence_blocked: false,
            },
            &file,
        )
        .unwrap();
        let baseline = std::fs::read(&file).unwrap();

        for iteration in 0..100 {
            let loaded = load_from(&file)
                .unwrap()
                .expect("valid card must load every time");
            let roundtrip = dir.join(format!("roundtrip-{iteration}.bin"));
            save_to(&loaded, &roundtrip).unwrap();
            assert_eq!(
                std::fs::read(roundtrip).unwrap(),
                baseline,
                "round-trip changed at iteration {iteration}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn checksum_mismatch_is_explicit_and_does_not_parse_as_empty_card() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-crc-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("slotA.bin");
        save_to(&empty_card(false), &file).unwrap();
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[12] ^= 1;
        std::fs::write(&file, bytes).unwrap();
        let error = match load_from(&file) {
            Err(error) => error,
            Ok(_) => panic!("corrupted checksum unexpectedly loaded"),
        };
        assert!(
            error.contains("checksum mismatch"),
            "unexpected error: {error}"
        );
        let original = std::fs::read(&file).unwrap();
        let blocked = Card {
            files: vec![None; MAX_FILES],
            mounted: false,
            persistence_blocked: true,
        };
        assert!(
            save_to(&blocked, &file)
                .unwrap_err()
                .contains("writes are blocked")
        );
        assert_eq!(
            std::fs::read(&file).unwrap(),
            original,
            "invalid source card must not be overwritten"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn version_2_card_remains_readable_and_is_upgraded_on_next_save() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-v2-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("slotA.bin");
        let mut files = vec![None; MAX_FILES];
        let mut entry = Entry::default();
        entry.name[..4].copy_from_slice(b"Town");
        entry.permission = ATTR_PUBLIC;
        entry.data = vec![0x5A; SECTOR_SIZE as usize];
        files[0] = Some(entry);
        save_to(
            &Card {
                files,
                mounted: false,
                persistence_blocked: false,
            },
            &file,
        )
        .unwrap();
        let mut old_format = std::fs::read(&file).unwrap();
        old_format.truncate(old_format.len() - 4);
        old_format[8..12].copy_from_slice(&2u32.to_le_bytes());
        std::fs::write(&file, old_format).unwrap();

        let loaded = load_from(&file)
            .unwrap()
            .expect("v2 card must remain readable");
        assert_eq!(
            loaded.files[0].as_ref().unwrap().data,
            vec![0x5A; SECTOR_SIZE as usize]
        );
        save_to(&loaded, &file).unwrap();
        let upgraded = std::fs::read(&file).unwrap();
        assert_eq!(u32::from_le_bytes(upgraded[8..12].try_into().unwrap()), 3);
        assert!(load_from(&file).unwrap().is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn known_legacy_animal_crossing_entries_restore_empty_game_identity() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-legacy-id-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("slotA.bin");
        let mut files = vec![None; MAX_FILES];
        let mut entry = Entry::default();
        entry.name[..b"DobutsunomoriP_MURA".len()].copy_from_slice(b"DobutsunomoriP_MURA");
        entry.data = vec![0x5a; SECTOR_SIZE as usize];
        files[0] = Some(entry);
        save_to(
            &Card {
                files,
                mounted: false,
                persistence_blocked: false,
            },
            &file,
        )
        .unwrap();

        let loaded = load_from(&file).unwrap().unwrap();
        let entry = loaded.files[0].as_ref().unwrap();
        assert_eq!(entry.game, GAME_ID);
        assert_eq!(entry.company, COMPANY_ID);
        assert_eq!(entry.data, vec![0x5a; SECTOR_SIZE as usize]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_package_card_is_copied_to_persistent_path_without_removing_source() {
        let dir = std::env::temp_dir().join(format!(
            "ac-card-migrate-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let legacy = dir.join("old-package/memcard/slotA.bin");
        let primary = dir.join("user-data/memcard/slotA.bin");
        let mut files = vec![None; MAX_FILES];
        let mut entry = Entry::default();
        entry.name[..4].copy_from_slice(b"Town");
        entry.game = *b"GAFE";
        entry.company = *b"01";
        entry.permission = ATTR_PUBLIC;
        entry.data = vec![0x5a; SECTOR_SIZE as usize];
        files[0] = Some(entry);
        save_to(
            &Card {
                files,
                mounted: false,
                persistence_blocked: false,
            },
            &legacy,
        )
        .unwrap();
        let original = std::fs::read(&legacy).unwrap();

        let restored = load_from_or_migrate(&primary, &[legacy.clone()])
            .unwrap()
            .expect("legacy card must be read");
        assert_eq!(
            restored.files[0].as_ref().unwrap().data,
            vec![0x5a; SECTOR_SIZE as usize]
        );
        assert_eq!(std::fs::read(&primary).unwrap(), original);
        assert_eq!(
            std::fs::read(&legacy).unwrap(),
            original,
            "migration must preserve the old copy"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

// ---- helpers over guest memory ----

fn read_name(m: &Machine, addr: u32) -> [u8; 32] {
    let mut n = [0u8; 32];
    for (i, b) in n.iter_mut().enumerate() {
        *b = m.read_be(addr + i as u32, 1) as u8;
        if *b == 0 {
            break;
        }
    }
    n
}

fn name_len(addr: u32, m: &Machine) -> usize {
    (0..64).find(|i| m.read_be(addr + i, 1) == 0).unwrap_or(64) as usize
}

fn this_game(_m: &Machine) -> ([u8; 4], [u8; 2]) {
    // The launcher accepts only GAFE01 revision 0. Low memory at 0x80000000 is
    // guest-owned after startup and must not determine CARD directory access.
    (GAME_ID, COMPANY_ID)
}

fn now_seconds_since_2000() -> u32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    secs.saturating_sub(946_684_800) as u32
}

/// CARDFileInfo: chan, fileNo, offset, length, iBlock.
fn write_fileinfo(m: &Machine, fi: u32, chan: u32, no: u32, len: u32) {
    m.write_be(fi, 4, chan as u64);
    m.write_be(fi + 4, 4, no as u64);
    m.write_be(fi + 8, 4, 0);
    m.write_be(fi + 12, 4, len as u64);
    m.write_be(fi + 16, 2, (5 + no) as u64);
}

fn find(c: &Card, name: &[u8; 32], game: [u8; 4], company: [u8; 2]) -> Option<usize> {
    c.files.iter().position(|f| {
        f.as_ref()
            .is_some_and(|e| e.name == *name && e.game == game && e.company == company)
    })
}

fn c_name(name: &[u8; 32]) -> &[u8] {
    name.split(|byte| *byte == 0).next().unwrap_or(&[])
}

fn free_blocks(c: &Card) -> u32 {
    USER_BLOCKS.saturating_sub(c.files.iter().flatten().map(Entry::blocks).sum())
}

/// Fill a CARDStat (0x6C bytes), including the derived icon/banner offsets.
fn write_stat(m: &Machine, st: u32, e: &Entry) {
    for (i, b) in e.name.iter().enumerate() {
        m.write_be(st + i as u32, 1, *b as u64);
    }
    m.write_be(st + 0x20, 4, e.data.len() as u64);
    m.write_be(st + 0x24, 4, e.time as u64);
    for i in 0..4 {
        m.write_be(st + 0x28 + i, 1, e.game[i as usize] as u64);
    }
    for i in 0..2 {
        m.write_be(st + 0x2C + i, 1, e.company[i as usize] as u64);
    }
    m.write_be(st + 0x2E, 1, e.banner_format as u64);
    m.write_be(st + 0x30, 4, e.icon_addr as u64);
    m.write_be(st + 0x34, 2, e.icon_format as u64);
    m.write_be(st + 0x36, 2, e.icon_speed as u64);
    m.write_be(st + 0x38, 4, e.comment_addr as u64);
    // Same layout rules as the SDK's __CARDUpdateIconOffsets.
    const NONE: u32 = 0xFFFF_FFFF;
    let (mut banner_format, mut icon_format) = (e.banner_format, e.icon_format);
    let mut off = if e.icon_addr == NONE {
        banner_format = 0;
        icon_format = 0;
        0
    } else {
        e.icon_addr
    };
    let (banner, banner_tlut) = match banner_format & 3 {
        1 => {
            let r = (off, off + 96 * 32);
            off += 96 * 32 + 512;
            r
        }
        2 => {
            let r = (off, NONE);
            off += 96 * 32 * 2;
            r
        }
        _ => (NONE, NONE),
    };
    m.write_be(st + 0x3C, 4, banner as u64);
    m.write_be(st + 0x40, 4, banner_tlut as u64);
    let mut tlut = false;
    for i in 0..8u32 {
        let icon = match (icon_format >> (2 * i)) & 3 {
            1 => {
                tlut = true;
                let r = off;
                off += 32 * 32;
                r
            }
            2 => {
                let r = off;
                off += 32 * 32 * 2;
                r
            }
            _ => NONE,
        };
        m.write_be(st + 0x44 + 4 * i, 4, icon as u64);
    }
    let icon_tlut = if tlut {
        let r = off;
        off += 512;
        r
    } else {
        NONE
    };
    m.write_be(st + 0x64, 4, icon_tlut as u64);
    m.write_be(st + 0x68, 4, off as u64);
}

/// Fill a CARDDir directory entry (0x40 bytes) for file `no`.
fn write_dirent(m: &Machine, d: u32, e: &Entry, no: usize) {
    for i in 0..4 {
        m.write_be(d + i, 1, e.game[i as usize] as u64);
    }
    for i in 0..2 {
        m.write_be(d + 4 + i, 1, e.company[i as usize] as u64);
    }
    m.write_be(d + 0x06, 1, 0xFF);
    m.write_be(d + 0x07, 1, e.banner_format as u64);
    for (i, b) in e.name.iter().enumerate() {
        m.write_be(d + 0x08 + i as u32, 1, *b as u64);
    }
    m.write_be(d + 0x28, 4, e.time as u64);
    m.write_be(d + 0x2C, 4, e.icon_addr as u64);
    m.write_be(d + 0x30, 2, e.icon_format as u64);
    m.write_be(d + 0x32, 2, e.icon_speed as u64);
    m.write_be(d + 0x34, 1, e.permission as u64);
    m.write_be(d + 0x35, 1, e.copy_times as u64);
    m.write_be(d + 0x36, 2, (5 + no) as u64); // start block (as in write_fileinfo)
    m.write_be(d + 0x38, 2, e.blocks() as u64);
    m.write_be(d + 0x3A, 2, 0xFFFF);
    m.write_be(d + 0x3C, 4, e.comment_addr as u64);
}

// ---- API (called from hle.rs; arguments in r3.., result in r3) ----

/// Last result per channel, what `CARDGetResultCode` reports (the guest control blocks are never
/// touched, since the whole CARD API is emulated here).
static RESULT: std::sync::Mutex<[i32; 2]> = std::sync::Mutex::new([READY, NOCARD]);

/// Run an async callback `(chan, result)` if present, and return the result.
fn done(c: &mut Ctx, cb: u32, chan: u32, result: i32) -> i32 {
    if let Some(r) = RESULT.lock().unwrap().get_mut(chan as usize) {
        *r = result;
    }
    if cb != 0 {
        c.call_guest(cb, &[chan, result as u32]);
    }
    result
}

fn present(chan: u32) -> bool {
    chan == 0
}

fn probe_result(chan: u32) -> i32 {
    if present(chan) { READY } else { NOCARD }
}

/// Retry only transient BUSY results; absent media and other errors return immediately.
/// The guest m_card.c also has a 500-attempt probe loop with a 1 ms wait. This HLE-side
/// helper is synchronous and currently resolves in one attempt, but keeps BUSY recovery
/// deterministic if a future backend introduces transient probe results.
fn probe_with_retries(mut probe: impl FnMut() -> i32, attempts: usize) -> i32 {
    for _ in 0..attempts {
        let result = probe();
        if result != BUSY {
            return result;
        }
    }
    BUSY
}

fn mount_channel(card: &mut Card, chan: u32) -> i32 {
    if !present(chan) {
        return NOCARD;
    }
    card.mounted = true;
    READY
}

fn unmount_channel(card: &mut Card, chan: u32) -> i32 {
    if !present(chan) || !card.mounted {
        return NOCARD;
    }
    card.mounted = false;
    READY
}

fn status_result(card: &Card, chan: u32, file_no: usize) -> i32 {
    if !present(chan) || !card.mounted {
        NOCARD
    } else if card.files.get(file_no).is_some_and(Option::is_some) {
        READY
    } else {
        NOFILE
    }
}

pub fn call(c: &mut Ctx, name: &str) -> Option<i32> {
    let m = c.m();
    let args: [u32; 6] = std::array::from_fn(|i| c.gpr(3 + i));
    let a = |i: usize| args[i];
    let r = match name {
        "CARDInit" => READY,
        "CARDGetResultCode" => match RESULT.lock().unwrap().get(a(0) as usize) {
            Some(&r) => r,
            None => FATAL,
        },
        "CARDProbeEx" => {
            let result = probe_with_retries(|| probe_result(a(0)), 500);
            let mounted = card().lock().unwrap().mounted;
            crate::diag::log(format!(
                "card probe: chan={} present={} mounted={} result={result}",
                a(0),
                present(a(0)),
                mounted
            ));
            if result == READY {
                if a(1) != 0 {
                    m.write_be(a(1), 4, MEM_SIZE_MBIT as u64);
                }
                if a(2) != 0 {
                    m.write_be(a(2), 4, SECTOR_SIZE as u64);
                }
                result
            } else {
                result
            }
        }
        "CARDMount" | "CARDMountAsync" => {
            let chan = a(0);
            let cb = if name == "CARDMountAsync" { a(3) } else { 0 };
            let r = {
                let mut k = card().lock().unwrap();
                let before = k.mounted;
                let result = mount_channel(&mut k, chan);
                crate::diag::log(format!(
                    "card mount: chan={chan} mounted_before={before} mounted_after={} result={result}",
                    k.mounted
                ));
                result
            };
            done(c, cb, chan, r)
        }
        "CARDUnmount" => {
            let chan = a(0);
            let mut k = card().lock().unwrap();
            let before = k.mounted;
            let result = unmount_channel(&mut k, chan);
            crate::diag::log(format!(
                "card unmount: chan={chan} mounted_before={before} mounted_after={} result={result}",
                k.mounted
            ));
            result
        }
        "CARDCheck" => {
            let k = card().lock().unwrap();
            let result = if present(a(0)) && k.mounted {
                READY
            } else {
                NOCARD
            };
            crate::diag::log(format!(
                "card check: chan={} mounted={} result={result}",
                a(0),
                k.mounted
            ));
            result
        }
        "CARDCheckAsync" => {
            let (chan, cb) = (a(0), a(1));
            let k = card().lock().unwrap();
            let r = if present(chan) && k.mounted {
                READY
            } else {
                NOCARD
            };
            drop(k);
            done(c, cb, chan, r)
        }
        "CARDCheckExAsync" => {
            let (chan, xfer, cb) = (a(0), a(1), a(2));
            if xfer != 0 {
                m.write_be(xfer, 4, 0);
            }
            let k = card().lock().unwrap();
            let r = if present(chan) && k.mounted {
                READY
            } else {
                NOCARD
            };
            drop(k);
            done(c, cb, chan, r)
        }
        "CARDFormat" | "CARDFormatAsync" => {
            let cb = if name == "CARDFormatAsync" { a(1) } else { 0 };
            let r = if !present(a(0)) {
                NOCARD
            } else {
                let mut k = card().lock().unwrap();
                k.files = vec![None; MAX_FILES];
                save(&k);
                READY
            };
            done(c, cb, a(0), r)
        }
        "CARDGetAttributes" => {
            let (chan, no, out) = (a(0), a(1) as usize, a(2));
            let k = card().lock().unwrap();
            match k.files.get(no).and_then(|f| f.as_ref()) {
                Some(e) if present(chan) => {
                    m.write_be(out, 1, e.permission as u64);
                    READY
                }
                _ if !present(chan) => NOCARD,
                _ => NOFILE,
            }
        }
        "CARDSetAttributes" | "CARDSetAttributesAsync" => {
            let (chan, no, attr) = (a(0), a(1) as usize, a(2) as u8);
            let cb = if name.ends_with("Async") { a(3) } else { 0 };
            let r = {
                let mut k = card().lock().unwrap();
                match k.files.get_mut(no).and_then(|f| f.as_mut()) {
                    Some(e) if present(chan) => {
                        e.permission = attr;
                        save(&k);
                        READY
                    }
                    _ if !present(chan) => NOCARD,
                    _ => NOFILE,
                }
            };
            done(c, cb, chan, r)
        }
        // The game reads and rewrites a file's directory entry (CARDDir, 0x40 bytes) to set its
        // permission bits (mCD_create_file_bg_set_not_copy).
        "__CARDGetStatusEx" => {
            let (chan, no, d) = (a(0), a(1) as usize, a(2));
            let k = card().lock().unwrap();
            match k.files.get(no).and_then(|f| f.as_ref()) {
                Some(e) if present(chan) => {
                    write_dirent(m, d, e, no);
                    READY
                }
                _ if !present(chan) => NOCARD,
                _ => NOFILE,
            }
        }
        "__CARDSetStatusEx" | "__CARDSetStatusExAsync" => {
            let (chan, no, d) = (a(0), a(1) as usize, a(2));
            let cb = if name.ends_with("Async") { a(3) } else { 0 };
            let r = {
                let mut k = card().lock().unwrap();
                match k.files.get_mut(no).and_then(|f| f.as_mut()) {
                    Some(e) if present(chan) => {
                        e.banner_format = m.read_be(d + 0x07, 1) as u8;
                        e.time = m.read_be(d + 0x28, 4) as u32;
                        e.icon_addr = m.read_be(d + 0x2C, 4) as u32;
                        e.icon_format = m.read_be(d + 0x30, 2) as u16;
                        e.icon_speed = m.read_be(d + 0x32, 2) as u16;
                        e.permission = m.read_be(d + 0x34, 1) as u8;
                        e.copy_times = m.read_be(d + 0x35, 1) as u8;
                        e.comment_addr = m.read_be(d + 0x3C, 4) as u32;
                        save(&k);
                        READY
                    }
                    _ if !present(chan) => NOCARD,
                    _ => NOFILE,
                }
            };
            done(c, cb, chan, r)
        }
        "CARDFreeBlocks" => {
            if !present(a(0)) {
                NOCARD
            } else {
                let k = card().lock().unwrap();
                if a(1) != 0 {
                    m.write_be(a(1), 4, (free_blocks(&k) * SECTOR_SIZE) as u64);
                }
                if a(2) != 0 {
                    let used = k.files.iter().flatten().count();
                    m.write_be(a(2), 4, (MAX_FILES - used) as u64);
                }
                READY
            }
        }
        "CARDOpen" => {
            let (chan, name_addr, fi) = (a(0), a(1), a(2));
            if !present(chan) {
                NOCARD
            } else {
                let (g, co) = this_game(m);
                let requested_name = read_name(m, name_addr);
                let k = card().lock().unwrap();
                let same_name: Vec<_> = k
                    .files
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, entry)| {
                        entry
                            .as_ref()
                            .filter(|entry| c_name(&entry.name) == c_name(&requested_name))
                            .map(|entry| {
                                format!(
                                    "slot={slot} stored_name={:?} exact_name={} game={:02X?} company={:02X?} requested_game={:02X?} requested_company={:02X?} permission={:#04x} bytes={}",
                                    c_name(&entry.name),
                                    entry.name == requested_name,
                                    entry.game,
                                    entry.company,
                                    g,
                                    co,
                                    entry.permission,
                                    entry.data.len()
                                )
                            })
                    })
                    .collect();
                crate::diag::log(format!(
                    "card open request: chan={chan} name={:?} requested_game={:02X?} requested_company={:02X?} name_candidates={same_name:?}",
                    c_name(&requested_name),
                    g,
                    co
                ));
                match find(&k, &requested_name, g, co) {
                    Some(no) => {
                        let entry = k.files[no].as_ref().unwrap();
                        let len = entry.data.len() as u32;
                        write_fileinfo(m, fi, chan, no as u32, len);
                        crate::diag::log(format!(
                            "card open: chan={chan} file={no} name={:?} game={:02X?} company={:02X?} permission={:#04x} bytes={len} result={READY}",
                            c_name(&requested_name),
                            entry.game,
                            entry.company,
                            entry.permission
                        ));
                        READY
                    }
                    None => {
                        crate::diag::log(format!(
                            "card open: chan={chan} name={:?} requested_game={:02X?} requested_company={:02X?} result={NOFILE}",
                            c_name(&requested_name),
                            g,
                            co
                        ));
                        NOFILE
                    }
                }
            }
        }
        "CARDFastOpen" => {
            let (chan, no, fi) = (a(0), a(1) as usize, a(2));
            let k = card().lock().unwrap();
            match k.files.get(no).and_then(|f| f.as_ref()) {
                Some(e) if present(chan) => {
                    write_fileinfo(m, fi, chan, no as u32, e.data.len() as u32);
                    READY
                }
                _ if !present(chan) => NOCARD,
                _ => NOFILE,
            }
        }
        "CARDClose" => READY,
        "CARDCreate" | "CARDCreateAsync" => {
            let (chan, name_addr, size, fi) = (a(0), a(1), a(2), a(3));
            let cb = if name == "CARDCreateAsync" { a(4) } else { 0 };
            let r = if !present(chan) {
                NOCARD
            } else if name_len(name_addr, m) > 32 {
                NAMETOOLONG
            } else {
                let (g, co) = this_game(m);
                let nm = read_name(m, name_addr);
                let mut k = card().lock().unwrap();
                let blocks = size.div_ceil(SECTOR_SIZE);
                if find(&k, &nm, g, co).is_some() {
                    EXIST
                } else if blocks > free_blocks(&k) {
                    INSSPACE
                } else if let Some(no) = k.files.iter().position(|f| f.is_none()) {
                    k.files[no] = Some(Entry {
                        name: nm,
                        game: g,
                        company: co,
                        time: now_seconds_since_2000(),
                        icon_addr: 0xFFFF_FFFF,
                        comment_addr: 0xFFFF_FFFF,
                        permission: ATTR_PUBLIC,
                        data: vec![0; (blocks * SECTOR_SIZE) as usize],
                        ..Default::default()
                    });
                    save(&k);
                    write_fileinfo(m, fi, chan, no as u32, blocks * SECTOR_SIZE);
                    READY
                } else {
                    LIMIT
                }
            };
            done(c, cb, chan, r)
        }
        "CARDRead" | "CARDReadAsync" | "CARDWrite" | "CARDWriteAsync" => {
            let (fi, buf, len, off) = (a(0), a(1), a(2), a(3));
            let cb = if name.ends_with("Async") { a(4) } else { 0 };
            let (chan, no) = (m.read_be(fi, 4) as u32, m.read_be(fi + 4, 4) as usize);
            let write = name.starts_with("CARDWrite");
            let r = {
                let mut k = card().lock().unwrap();
                match k.files.get_mut(no).and_then(|f| f.as_mut()) {
                    None => NOFILE,
                    Some(e) => {
                        let (off, len) = (off as usize, len as usize);
                        if off + len > e.data.len() {
                            crate::diag::log(format!("CARD {name} out of range {off:#x}+{len:#x}"));
                            NOPERM
                        } else {
                            for i in 0..len {
                                if write {
                                    e.data[off + i] = m.read_be(buf + i as u32, 1) as u8;
                                } else {
                                    m.write_be(buf + i as u32, 1, e.data[off + i] as u64);
                                }
                            }
                            if write {
                                e.time = now_seconds_since_2000();
                                save(&k);
                            }
                            m.write_be(fi + 8, 4, (off + len) as u64);
                            READY
                        }
                    }
                }
            };
            crate::diag::log(format!(
                "card {}: chan={chan} file={no} offset={off:#x} bytes={len:#x} mounted={} result={r}",
                if write { "write" } else { "read" },
                card().lock().unwrap().mounted
            ));
            done(c, cb, chan, r)
        }
        "CARDDelete" | "CARDDeleteAsync" | "CARDFastDelete" | "CARDFastDeleteAsync" => {
            let chan = a(0);
            let cb = if name.ends_with("Async") { a(2) } else { 0 };
            let r = if !present(chan) {
                NOCARD
            } else {
                let mut k = card().lock().unwrap();
                let no = if name.contains("Fast") {
                    Some(a(1) as usize).filter(|n| k.files.get(*n).is_some_and(|f| f.is_some()))
                } else {
                    let (g, co) = this_game(m);
                    find(&k, &read_name(m, a(1)), g, co)
                };
                match no {
                    Some(n) => {
                        k.files[n] = None;
                        save(&k);
                        READY
                    }
                    None => NOFILE,
                }
            };
            done(c, cb, chan, r)
        }
        "CARDGetStatus" => {
            let (chan, no, st) = (a(0), a(1) as usize, a(2));
            let k = card().lock().unwrap();
            let result = status_result(&k, chan, no);
            if result == NOFILE {
                crate::diag::log(format!(
                    "card status: chan={chan} file={no} mounted={} result={NOFILE} (empty directory entry)",
                    k.mounted
                ));
            } else if result == NOCARD {
                crate::diag::log(format!(
                    "card status: chan={chan} file={no} mounted={} result={NOCARD}",
                    k.mounted
                ));
            }
            match (result, k.files.get(no).and_then(|f| f.as_ref())) {
                (READY, Some(e)) => {
                    write_stat(m, st, e);
                    READY
                }
                _ => result,
            }
        }
        "CARDSetStatus" | "CARDSetStatusAsync" => {
            let (chan, no, st) = (a(0), a(1) as usize, a(2));
            let cb = if name.ends_with("Async") { a(3) } else { 0 };
            let r = {
                let mut k = card().lock().unwrap();
                match k.files.get_mut(no).and_then(|f| f.as_mut()) {
                    Some(e) if present(chan) => {
                        e.banner_format = m.read_be(st + 0x2E, 1) as u8;
                        e.icon_addr = m.read_be(st + 0x30, 4) as u32;
                        e.icon_format = m.read_be(st + 0x34, 2) as u16;
                        e.icon_speed = m.read_be(st + 0x36, 2) as u16;
                        e.comment_addr = m.read_be(st + 0x38, 4) as u32;
                        e.time = now_seconds_since_2000();
                        let e2 = e.clone();
                        save(&k);
                        write_stat(m, st, &e2);
                        READY
                    }
                    _ if !present(chan) => NOCARD,
                    _ => NOFILE,
                }
            };
            done(c, cb, chan, r)
        }
        "CARDRename" | "CARDRenameAsync" => {
            let (chan, old, new) = (a(0), a(1), a(2));
            let cb = if name.ends_with("Async") { a(3) } else { 0 };
            let r = if !present(chan) {
                NOCARD
            } else if name_len(new, m) > 32 {
                NAMETOOLONG
            } else {
                let (g, co) = this_game(m);
                let mut k = card().lock().unwrap();
                let (o, n) = (read_name(m, old), read_name(m, new));
                if find(&k, &n, g, co).is_some() {
                    EXIST
                } else if let Some(i) = find(&k, &o, g, co) {
                    k.files[i].as_mut().unwrap().name = n;
                    save(&k);
                    READY
                } else {
                    NOFILE
                }
            };
            done(c, cb, chan, r)
        }
        _ => return None,
    };
    let _ = WRONGDEVICE;
    Some(r)
}
