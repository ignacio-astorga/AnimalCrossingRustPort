# Compilar el port desde tu disco

Un clon limpio contiene el runtime escrito a mano y las herramientas. Para ejecutar el juego, genera localmente los crates Rust recompilados, `table.rs`, la imagen de arranque y los manifiestos de Cargo. El proceso analiza el ejecutable PowerPC con Ghidra y exporta p-code para el generador. El C que Ghidra produce ayuda a inspeccionar el juego. Cargo compila el Rust generado y el runtime del port.

## Preparación

1. Clona este fork y abre una terminal en la raíz del repositorio.
2. Prepara una imagen de tu disco **Animal Crossing USA (`GAFE01`, revisión 0)**. Un ISO/GCM con la estructura original o un CISO compatible sirven de entrada. Al extraer deben aparecer `main.dol`, `foresta.rel.szs`, `static.map` y `foresta.map`.
3. Instala Python 3 y Rust mediante [`rustup`](https://rustup.rs/). La compilación de referencia usó Rust 1.100.1. Instala un JDK 21 y [Ghidra 12.1.4](https://github.com/NationalSecurityAgency/ghidra/releases/tag/Ghidra_12.1.4_build). Instala la [extensión GameCubeLoader de la serie Ghidra 12.1](https://github.com/Cuyler36/Ghidra-GameCube-Loader/releases/tag/1.3.1) en esa instalación de Ghidra. `analyzeHeadless` viene con Ghidra.
4. Usa una carpeta de trabajo externa al repositorio y una ruta absoluta sin componentes que empiecen por punto. Ghidra Headless rechaza esas rutas de proyecto. Guarda allí el disco extraído, el proyecto de Ghidra y sus exportaciones. Mantén un `Cargo.lock` local si necesitas volver a compilar con las mismas versiones de dependencias.

En una terminal sin interacción, fija `JAVA_HOME` a la carpeta del JDK antes de ejecutar Ghidra; de lo contrario, `analyzeHeadless` puede detenerse con `Unable to prompt user for JDK path, no TTY detected`. Comprueba también `pkg-config --modversion wayland-client` en Linux antes de compilar: un resultado de «not found» indica que faltan las cabeceras Wayland de la lista siguiente.

El análisis y la primera compilación pueden tardar varios minutos y requieren varios GiB libres. La rama de compilación de referencia usa el perfil dev generado, que optimiza los crates recompilados.

## Linux x86-64

Instala el compilador y el enlazador del sistema, `pkg-config` y las cabeceras de ALSA, udev, Wayland y xkbcommon. Instala Zenity para usar el selector gráfico. Por ejemplo, en la familia Fedora el conjunto de paquetes de desarrollo se puede instalar así:

```bash
sudo dnf install gcc gcc-c++ pkgconf-pkg-config alsa-lib-devel systemd-devel \
  wayland-devel libxkbcommon-devel zenity
```

Desde la raíz del clon, reemplaza las dos rutas de ejemplo. `AC_WORK` apunta a una carpeta nueva para esta reconstrucción.

```bash
set -e
export AC_DISC="/ruta/a/Animal Crossing (USA).iso"
export AC_WORK="$(dirname "$(pwd -P)")/AnimalCrossing-work"
ghidra_home="/ruta/a/ghidra_12.1.4_PUBLIC"
tools_dir="$(pwd)/tools"
headless="$ghidra_home/support/analyzeHeadless"
mkdir -p "$AC_WORK/project" "$AC_WORK/export"

python3 tools/ciso_extract.py "$AC_DISC" "$AC_WORK/extracted"
python3 tools/extract_files.py "$AC_DISC" "$AC_WORK/extracted"
python3 tools/rel_link.py "$AC_WORK"

"$headless" "$AC_WORK/project" AC -scriptPath "$tools_dir" \
  -import "$AC_WORK/extracted/forest.dol" -loader GameCubeLoader -noanalysis \
  -postScript ApplySymbols.java "$AC_WORK/extracted/symbols.csv"
"$headless" "$AC_WORK/project" AC -scriptPath "$tools_dir" \
  -process forest.dol -preScript DisableBrokenCodeWarriorAnalyzer.java
"$headless" "$AC_WORK/project" AC -scriptPath "$tools_dir" \
  -process forest.dol -noanalysis -postScript FixNoReturn.java \
  -postScript CreateGapFunctions.java -postScript FixBodies.java "$AC_WORK/extracted/symbols.csv" \
  -postScript ExportPcode.java "$AC_WORK/export" -postScript ExportSheets.java "$AC_WORK/export"

python3 tools/build_sheets.py
python3 tools/resolve_hle.py
python3 tools/gen_rust.py

cd rust
test -f Cargo.lock || cargo generate-lockfile
cargo build --locked -p ac-bevy
./target/debug/ac-bevy --check-disc "$AC_DISC"
./target/debug/ac-bevy "$AC_DISC"
```

## Windows x86-64

Instala las [herramientas de compilación de Visual Studio](https://visualstudio.microsoft.com/visual-cpp-build-tools/) con la carga de trabajo de C++ de escritorio y el Windows SDK. Selecciona el toolchain Rust MSVC para x86‑64. El selector de disco usa Windows PowerShell. Ejecuta el siguiente bloque desde PowerShell con la raíz del clon como carpeta actual. Reemplaza las dos rutas de ejemplo. Esta es la ruta de build nativo. Los ejecutables Windows preparados en el entorno del fork usaron el target GNU desde Linux, con comprobaciones en Wine.

```powershell
$env:AC_DISC = 'C:\Juegos\Animal Crossing (USA).iso'
$env:AC_WORK = Join-Path (Split-Path $PWD.Path -Parent) 'AnimalCrossing-work'
$GhidraHome = 'C:\Herramientas\ghidra_12.1.4_PUBLIC'
$ToolsDir = Join-Path $PWD.Path 'tools'
$Headless = Join-Path $GhidraHome 'support\analyzeHeadless.bat'
$Project = Join-Path $env:AC_WORK 'project'
$Export = Join-Path $env:AC_WORK 'export'
$Extracted = Join-Path $env:AC_WORK 'extracted'
$Symbols = Join-Path $Extracted 'symbols.csv'
New-Item -ItemType Directory -Force -Path $Project,$Export | Out-Null

function Invoke-Checked($Program) {
    & $Program @args
    if ($LASTEXITCODE -ne 0) { throw "$Program falló con código $LASTEXITCODE" }
}

Invoke-Checked py -3 tools/ciso_extract.py $env:AC_DISC $Extracted
Invoke-Checked py -3 tools/extract_files.py $env:AC_DISC $Extracted
Invoke-Checked py -3 tools/rel_link.py $env:AC_WORK

Invoke-Checked $Headless $Project AC -scriptPath $ToolsDir `
  -import (Join-Path $Extracted 'forest.dol') -loader GameCubeLoader -noanalysis `
  -postScript ApplySymbols.java $Symbols
Invoke-Checked $Headless $Project AC -scriptPath $ToolsDir `
  -process forest.dol -preScript DisableBrokenCodeWarriorAnalyzer.java
Invoke-Checked $Headless $Project AC -scriptPath $ToolsDir `
  -process forest.dol -noanalysis -postScript FixNoReturn.java `
  -postScript CreateGapFunctions.java -postScript FixBodies.java $Symbols `
  -postScript ExportPcode.java $Export -postScript ExportSheets.java $Export

Invoke-Checked py -3 tools/build_sheets.py
Invoke-Checked py -3 tools/resolve_hle.py
Invoke-Checked py -3 tools/gen_rust.py

Set-Location rust
if (!(Test-Path Cargo.lock)) { Invoke-Checked cargo generate-lockfile }
Invoke-Checked cargo build --locked -p ac-bevy
Invoke-Checked .\target\debug\ac-bevy.exe --check-disc $env:AC_DISC
Invoke-Checked .\target\debug\ac-bevy.exe $env:AC_DISC
```

## Comprobar o empaquetar tu build local

- Desde `rust/`, con `AC_DISC` configurada, ejecuta `cargo run --locked -p ac-recomp --bin preflight -- 90` y revisa `preflight_report.txt` para la comprobación sin interfaz.
- Para crear una carpeta de ejecución, copia el binario como `AnimalCrossing` o `AnimalCrossing.exe` y añade `packaging/Jugar.sh` o `packaging/Jugar.cmd`, `packaging/LEEME.md` y `LICENSE`. Mantén esta carpeta fuera de lo que publicas. La tarjeta virtual se guarda en el perfil del usuario y se migra desde `memcard/slotA.bin` junto al ejecutable cuando se inicia una versión nueva por primera vez.
- Si falla el análisis, revisa los mensajes de Ghidra y comprueba que el cargador `GameCubeLoader` está instalado y que `export/` contiene `instructions.csv`, `registers.csv`, `memory.csv` y `functions_raw.csv`. El script auxiliar desactiva el demangler de CodeWarrior que falló con la versión local. `ApplySymbols.java` conserva los nombres de los mapas del disco.
- Si Cargo indica que falta `rust/Cargo.toml`, vuelve a ejecutar la generación. Si una dependencia nueva rompe el build, conserva el lockfile de tu compilación funcional y compara ambas resoluciones.

[Manual original y detalles del generador](upstream.md) · [Volver al README](../README.md)
