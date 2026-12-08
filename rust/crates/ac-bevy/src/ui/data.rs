use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn open_folder(path: &Path) -> Result<String, String> {
    let path = std::path::absolute(path).map_err(|error| error.to_string())?;
    fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let program = "open";
    std::thread::Builder::new()
        .name("ac-open-folder".into())
        .spawn(move || {
            let result = Command::new(program)
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            match result {
                Ok(status) if status.success() => {}
                // Explorer may return 1 after opening a folder in an existing process.
                #[cfg(target_os = "windows")]
                Ok(status) if status.code() == Some(1) => {}
                Ok(status) => {
                    gc_runtime::diag::log(format!("could not open data folder: {status}"))
                }
                Err(error) => gc_runtime::diag::log(format!("could not open data folder: {error}")),
            }
        })
        .map_err(|error| error.to_string())?;
    Ok("Se solicitó abrir la carpeta.".into())
}

pub(super) fn export_diagnostics() -> Result<String, String> {
    let folder = gc_runtime::memcard::storage_path().with_file_name("diagnosticos");
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let log = gc_runtime::diag::tail(200);
    for index in 1..=1000 {
        let path = folder.join(format!("diagnostico-{index:04}.txt"));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        };
        let result = writeln!(
            file,
            "AnimalCrossingRustPort {} · {} / {} · GAFE01 rev. 0",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        )
        .and_then(|()| file.write_all(log.join("\n").as_bytes()));
        if let Err(error) = result {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(error.to_string());
        }
        return Ok(format!("Diagnóstico: {}", path.display()));
    }
    Err("La carpeta contiene 1000 diagnósticos.".into())
}
