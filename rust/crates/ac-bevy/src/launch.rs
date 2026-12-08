use gc_runtime::disc::Disc;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "Usage: ac-bevy [--check-disc] [path to GAFE01 disc image]\n\
    The launcher searches for a compatible disc or opens a file picker.\n\
    You can pass the path or set AC_DISC. --check-disc does not open the picker or copy files.";

pub fn disc() -> Result<Option<Disc>, String> {
    let mut args = std::env::args_os().skip(1);
    let mut path = args.next();
    if path
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("{USAGE}");
        return Ok(None);
    }
    let check = path.as_deref().is_some_and(|arg| arg == "--check-disc");
    if check {
        path = args.next();
    }
    if args.next().is_some()
        || path
            .as_ref()
            .is_some_and(|arg| arg.to_string_lossy().starts_with("--"))
    {
        return Err(USAGE.to_owned());
    }

    let explicit = path
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("AC_DISC").map(PathBuf::from));
    let adjacent = std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("game.iso"));
    if check {
        let path = explicit
            .or_else(|| adjacent.filter(|p| p.is_file()))
            .unwrap_or_else(ac_recomp::disc_path);
        open_verified(&path)?;
        println!("GAFE01 revision 0 disc recognized: {}", path.display());
        return Ok(None);
    }
    if let Some(path) = explicit {
        return open_verified(&path).map(|disc| Some(cache_disc(disc, &path, adjacent.as_deref())));
    }
    if let Some(path) = adjacent.as_deref() {
        if let Ok(disc) = open_verified(path) {
            return Ok(Some(disc));
        }
    }
    let cwd = std::env::current_dir().ok();
    let launch_dir = std::env::var_os("AC_LAUNCH_DIR").map(PathBuf::from);
    let dirs = [
        adjacent.as_deref().and_then(Path::parent),
        cwd.as_deref(),
        launch_dir.as_deref(),
    ];
    if let Some((path, disc)) = discover_disc(&dirs) {
        return Ok(Some(cache_disc(disc, &path, adjacent.as_deref())));
    }
    let mut title = "Selecciona Animal Crossing (USA, GAFE01)";
    while let Some(path) = pick_disc(title)? {
        match open_verified(&path) {
            Ok(disc) => return Ok(Some(cache_disc(disc, &path, adjacent.as_deref()))),
            Err(error) => {
                eprintln!("{error}");
                title = "Imagen incompatible. Selecciona GAFE01, revisión 0";
            }
        }
    }
    Ok(None)
}

fn open_verified(path: &Path) -> Result<Disc, String> {
    let disc = Disc::open(path)
        .map_err(|error| format!("Could not read {}: {error}\n\n{USAGE}", path.display()))?;
    verify_disc(&disc, path)?;
    Ok(disc)
}

fn discover_disc(dirs: &[Option<&Path>]) -> Option<(PathBuf, Disc)> {
    let mut candidates = Vec::new();
    for dir in dirs.iter().flatten() {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| {
                    ["iso", "gcm", "ciso"]
                        .iter()
                        .any(|kind| ext.eq_ignore_ascii_case(kind))
                })
                && path.is_file()
            {
                candidates.push(path);
            }
        }
    }
    let legacy = ac_recomp::disc_path();
    if legacy.is_file() {
        candidates.push(legacy);
    }
    let mut found = None;
    let mut seen = std::collections::HashSet::new();
    for path in candidates {
        let Ok(path) = path.canonicalize() else {
            continue;
        };
        if seen.insert(path.clone()) {
            if let Ok(disc) = open_verified(&path) {
                if found.is_some() {
                    return None; // Ask the player when there is more than one compatible image.
                }
                found = Some((path, disc));
            }
        }
    }
    found
}

fn cache_disc(disc: Disc, source: &Path, adjacent: Option<&Path>) -> Disc {
    let Some(target) = adjacent else { return disc };
    if target.exists() {
        return disc;
    }
    match copy_disc(source, target) {
        Ok(cached) => cached,
        Err(error) => {
            eprintln!(
                "Could not create {}: {error}. Opening the original image.",
                target.display()
            );
            disc
        }
    }
}

fn copy_disc(source: &Path, target: &Path) -> Result<Disc, String> {
    let stage = target.with_file_name(format!(".game-{}.part", std::process::id()));
    let io_error = |error: std::io::Error| error.to_string();
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&stage)
        .map_err(io_error)?;
    let result = (|| {
        std::io::copy(&mut fs::File::open(source).map_err(io_error)?, &mut output)
            .map_err(io_error)?;
        output.sync_all().map_err(io_error)?;
        drop(output);
        open_verified(&stage)?;
        // Publish the verified file in one operation, without replacing an existing image.
        fs::hard_link(&stage, target).map_err(io_error)
    })();
    let _ = fs::remove_file(stage);
    result?;
    open_verified(target)
}

#[cfg(target_os = "windows")]
fn pick_disc(title: &str) -> Result<Option<PathBuf>, String> {
    let script = r#"
        $ErrorActionPreference = 'Stop'
        Add-Type -AssemblyName System.Windows.Forms
        $dialog = New-Object System.Windows.Forms.OpenFileDialog
        $dialog.Title = $env:AC_PICKER_TITLE
        $dialog.Filter = 'GameCube (*.iso;*.gcm;*.ciso)|*.iso;*.gcm;*.ciso|All files (*.*)|*.*'
        if ($dialog.ShowDialog() -eq 'OK') {
            [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
            [Console]::Write($dialog.FileName)
        }
    "#;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .env("AC_PICKER_TITLE", title)
        .output()
        .map_err(|error| format!("File picker unavailable: {error}\n{USAGE}"))?;
    if !output.status.success() {
        return Err(format!("File picker failed.\n{USAGE}"));
    }
    let path = String::from_utf8(output.stdout).map_err(|error| error.to_string())?;
    Ok((!path.is_empty()).then(|| PathBuf::from(path)))
}

#[cfg(unix)]
fn pick_disc(title: &str) -> Result<Option<PathBuf>, String> {
    use std::os::unix::ffi::OsStringExt;

    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Err(format!(
            "No graphical session available. Pass the disc path explicitly.\n{USAGE}"
        ));
    }
    let output = Command::new("zenity")
        .args([
            "--file-selection",
            "--title",
            title,
            "--file-filter",
            "GameCube | *.iso *.gcm *.ciso *.ISO *.GCM *.CISO",
        ])
        .output()
        .map_err(|error| format!("File picker (Zenity) unavailable: {error}\n{USAGE}"))?;
    if !output.status.success() {
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        return Err(format!("File picker failed.\n{USAGE}"));
    }
    let mut path = output.stdout;
    if path.last() == Some(&b'\n') {
        path.pop();
    }
    Ok((!path.is_empty()).then(|| std::ffi::OsString::from_vec(path).into()))
}

fn verify_disc(disc: &Disc, path: &Path) -> Result<(), String> {
    let invalid = |reason| format!("{}: {reason}\n\n{USAGE}", path.display());
    let mut header = [0u8; 8];
    disc.read(0, &mut header);
    if &header[..6] != b"GAFE01"
        || header[6] != 0
        || header[7] != 0
        || disc.read_u32(0x1c) != 0xc233_9f3d
    {
        return Err(invalid(
            "Expected Animal Crossing (USA), GAFE01 revision 0.",
        ));
    }

    // The guest places the FST near the top of MEM1. Bound both lengths before
    // the boot code allocates and subtracts them from the arena address.
    let offset = disc.read_u32(0x424);
    let length = disc.read_u32(0x428);
    let reserved = disc.read_u32(0x42c);
    if offset < 0x2440
        || !(12..=0x10_0000).contains(&length)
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
