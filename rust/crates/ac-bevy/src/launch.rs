use gc_runtime::disc::Disc;
use std::path::{Path, PathBuf};

const USAGE: &str = "Usage: ac-bevy [--check-disc] [path to GAFE01 disc image]\n\
    Move or copy your disc image to game.iso beside the executable, pass its path,\n\
    or set AC_DISC. --check-disc verifies the disc without launching the game.";

pub fn disc() -> Result<Option<Disc>, String> {
    let mut args = std::env::args_os().skip(1);
    let mut path = args.next();
    if path.as_deref().is_some_and(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return Ok(None);
    }
    let check = path.as_deref().is_some_and(|arg| arg == "--check-disc");
    if check {
        path = args.next();
    }
    if args.next().is_some()
        || path.as_ref().is_some_and(|arg| arg.to_string_lossy().starts_with("--"))
    {
        return Err(USAGE.to_owned());
    }

    let path = path.map(PathBuf::from).unwrap_or_else(default_path);
    let disc = Disc::open(&path)
        .map_err(|error| format!("Could not read {}: {error}\n\n{USAGE}", path.display()))?;
    verify_disc(&disc, &path)?;
    if check {
        println!("GAFE01 revision 0 disc recognized: {}", path.display());
        return Ok(None);
    }
    Ok(Some(disc))
}

fn default_path() -> PathBuf {
    if let Some(path) = std::env::var_os("AC_DISC") {
        return PathBuf::from(path);
    }
    if let Ok(executable) = std::env::current_exe() {
        let adjacent = executable.with_file_name("game.iso");
        if adjacent.is_file() {
            return adjacent;
        }
    }
    ac_recomp::disc_path()
}

fn verify_disc(disc: &Disc, path: &Path) -> Result<(), String> {
    let invalid = |reason| format!("{}: {reason}\n\n{USAGE}", path.display());
    let mut header = [0u8; 8];
    disc.read(0, &mut header);
    if &header[..6] != b"GAFE01" || header[6] != 0 || header[7] != 0
        || disc.read_u32(0x1c) != 0xc233_9f3d
    {
        return Err(invalid("Expected Animal Crossing (USA), GAFE01 revision 0."));
    }

    // The guest places the FST near the top of MEM1. Bound both lengths before
    // the boot code allocates and subtracts them from the arena address.
    let offset = disc.read_u32(0x424);
    let length = disc.read_u32(0x428);
    let reserved = disc.read_u32(0x42c);
    if offset < 0x2440 || !(12..=0x10_0000).contains(&length)
        || !(length..=0x10_0000).contains(&reserved)
    {
        return Err(invalid("Disc filesystem header is invalid."));
    }
    let root = disc.read_u32(u64::from(offset));
    let entries = disc.read_u32(u64::from(offset) + 8);
    if root >> 24 != 1 || entries == 0 || entries > length / 12 {
        return Err(invalid("Disc filesystem is missing or truncated."));
    }
    Ok(())
}
