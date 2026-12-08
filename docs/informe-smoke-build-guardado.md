# Informe provisional: compilación limpia y guardado

Fecha: 7 de diciembre de 2026. Estado: **gate no aprobado**. No se abrió el juego ni se hizo testing visual.

## Compilación desde cero

Se clonó el fork en un directorio nuevo sin `rust/Cargo.toml`, como corresponde al árbol publicable. La extracción del disco local y el enlace de `foresta.rel` produjeron `forest.dol` de 17.629.120 bytes y 70.013 símbolos. El primer intento de Ghidra falló con `ERROR: Unable to prompt user for JDK path, no TTY detected.` Se fijó `JAVA_HOME`. Un segundo intento falló porque el proyecto Ghidra estaba bajo `.fork-build`: `Path element starting with '.' is not permitted`. Al mover solo el proyecto Ghidra a una ruta visible, la receta completó el export de p-code, generó 48 crates, `table.rs`, manifiestos, 20.322 funciones y 904.448 instrucciones. La copia y el log persistentes están en `.fork-build/clean-smoke-20261207` y `.fork-build/clean-smoke-run.log` del workspace, fuera del árbol Git publicable.

`cargo build --locked -p ac-bevy` primero rechazó la ausencia de `Cargo.lock` en el clon limpio. Se ejecutó `cargo generate-lockfile` según la guía. El primer build se detuvo por ausencia de `wayland-client.pc`; después de que el usuario instaló las dependencias, `pkg-config` confirmó Wayland 1.26.0, libudev 262 y ALSA 1.2.16.1. Se repitió `cargo build --locked -p ac-bevy` desde la copia limpia y **terminó con código 0 en 4 min 10 s** (`Finished dev profile [optimized]`). Hubo un warning `dead_code` en `gc-runtime/src/hostprof.rs` sobre `handles`, no un error crítico. La guía [compilar.md](compilar.md) ya enumera las dependencias Linux; se añadió la indicación de fijar `JAVA_HOME` en ejecuciones sin TTY y evitar carpetas Ghidra ocultas.

## Round-trip A→B→C

**No ejecutado para GCI. No hay hashes GCI de referencia ni de recarga.** No apareció un `.gci` de Dolphin en la búsqueda local. Además, el runtime Rust no tiene ruta de importación GCI: [memcard.rs](../rust/crates/gc-runtime/src/memcard.rs) usa `ACRECARD` v2 en `memcard/slotA.bin`; el código de Multiplayer usa un GCI con cabecera de 64 bytes y datos de 0x72000 bytes en `save/card_a/`. El GCI no se puede colocar directamente en `slotA.bin`. La guía de compatibilidad y el procedimiento futuro están en [guardado-gci-estado.md](guardado-gci-estado.md). Se añadió una prueba **separada** de persistencia `ACRECARD`: escribe una tarjeta de prueba, la carga, vuelve a guardarla y exige identidad byte a byte; además rechaza truncamiento. No la presentamos como A→B→C del juego ni como checksum GCI.

## Tests y seguridad

| Comprobación | Resultado |
|---|---|
| `cargo build --locked -p ac-bevy` en clon limpio | **Pasa** tras instalar Wayland/udev/ALSA; código 0, 4 min 10 s. Warning no crítico `dead_code` en `hostprof.rs`. |
| `cargo build --locked -p ac-bevy` en fork tras test `ACRECARD` | **Pasa**, código 0, 3 min 20 s. |
| Round-trip GCI A→B→C y SHA-256 | No alcanzado; faltan importador y fixture GCI válido. |
| Test negativo de checksum GCI | No alcanzado; no existe parser GCI Rust. |
| Round-trip `ACRECARD` de prueba | Pasa: bytes antes/después idénticos; archivo truncado rechazado. No ejercita el guardado del juego. |
| `cargo test --locked -p gc-runtime --lib` | 5 tests existentes pasan; ninguno ejercita el guardado. Un warning `dead_code` en `hostprof.rs`. |
| `cargo miri test --locked -p gc-runtime --lib` | 5 tests existentes pasan bajo Miri; ninguno ejercita el guardado. Miri ignora el perfil optimizado. **No se declara limpio el módulo de guardado.** |
| `MIRIFLAGS=-Zmiri-disable-isolation cargo miri test --locked -p gc-runtime --lib persistence_tests` | Pasa 1 test de persistencia. Se deshabilitó aislamiento solo porque el test crea y lee un archivo temporal; el primer intento con aislamiento falló en `mkdir` no soportado por Miri, no en el código del port. |
| Búsqueda de `unsafe` en `memcard.rs` | Sin ocurrencias directas en el archivo; no sustituye auditoría de llamadas transitivas. |
| `cargo audit audit --file Cargo.lock` | Falló: `ruzstd 0.8.3`, RUSTSEC-2026-0344, severidad 7.5 (alta), corregida en >=0.9.1; advertencia permitida de `ttf-parser 0.25.1` no mantenido, RUSTSEC-2026-0192. El índice crates.io no pudo actualizarse, pero se cargaron 1.627 advisories de la base local. |

La vulnerabilidad de `ruzstd` **bloquea el gate de seguridad**. `cargo tree -i ruzstd --locked` la traza a `bevy_image 0.19.1`; actualizarla requiere una tarea atómica separada y recompilación. No se cambió el lockfile del fork. El cambio de código de esta tarea es solo [memcard.rs](../rust/crates/gc-runtime/src/memcard.rs): extrae `load_from/save_to` para probar con una ruta aislada y añade el test de identidad/truncamiento; las rutas de producción siguen llamando a esas funciones con `path()`. No se añadió `unsafe`.

## Siguiente evidencia necesaria

1. Build limpio cerrado. Conservar el clon y el lockfile generado para comparar hashes de una segunda regeneración si se exige reproducibilidad byte a byte.
2. Implementar importación GCI validada con checksums y un fixture de Dolphin cuya procedencia y validez estén documentadas.
3. Ejecutar la ruta real de guardado del juego sin ventana, reiniciar en otro proceso, comparar estado byte a byte y publicar los tres hashes SHA-256.
4. Correr tests de integración, caso negativo, Miri y auditoría tras corregir `ruzstd`.

**Instrucción al usuario:** conserva tu GCI original y no lo copies a `memcard/slotA.bin`; este fork aún no admite importación GCI verificable.
