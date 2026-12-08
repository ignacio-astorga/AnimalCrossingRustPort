# Informe de integración: entrada por slots

Estado: **implementación compilada y probada en código; gate de seguridad del proyecto pendiente**. No se abrió el juego ni se hizo testing visual.

## Cambio atómico

`gc-runtime/src/pad.rs` define `PlayerSlot` (ID 0–3), `InputDevice`, `InputState` con máscara/ejes PAD y flancos, y `PadShared` con cuatro slots protegidos por `Mutex`. `gc-runtime/src/hle.rs` entrega los cuatro estados al `PADRead` del invitado. `ac-bevy/src/input.rs` distribuye teclado/ratón y mandos según `settings.players`, pone neutro un slot sin mando y excluye del modo `Auto` los mandos asignados expresamente. `ac-bevy/src/settings.rs` incorpora el esquema `players` versión 5, defaults compatibles y rechazo de asignaciones duplicadas de un mismo ordinal. `ac-recomp/src/bin/preflight.rs` usa el slot 0. No se modificaron `view_options.rs` ni `gxrender.rs`, y no se añadió viewport, red ni un segundo personaje.

Las referencias Nookery, Multiplayer y Vita se usaron para comparar conceptos de bindings, hotplug e inyección; **no se copió código** C/C++ al Rust. La configuración y sus límites se documentan en [input-slots.md](input-slots.md).

## Verificación

| Comando | Resultado |
|---|---|
| `cargo build --locked -p ac-bevy` | Pasa, código 0; warning preexistente `dead_code` en `hostprof.rs`. |
| `cargo test --locked -p gc-runtime --lib pad::tests` | 2/2: aislamiento/neutro; desconexión/reconexión/remoto. |
| `cargo test --locked -p ac-bevy player_tests` | 1/1: persistencia JSON, defaults anteriores y duplicado de mando. |
| `cargo miri test --locked -p gc-runtime --lib pad::tests` | 2/2. |
| `MIRIFLAGS=-Zmiri-disable-isolation cargo miri test --locked -p ac-bevy player_tests` | 1/1; requiere I/O de archivo temporal. |
| Inspección `unsafe` del diff | Ningún `unsafe` nuevo, FFI nueva ni `transmute`. |
| `cargo audit audit --file Cargo.lock` | **Falla por hallazgo previo** RUSTSEC-2026-0344 en `ruzstd 0.8.3` (alta, vía `bevy_image`); `ttf-parser` no mantenido. No se atribuye a esta integración. |

## Limitaciones y gate

El ordinal `Gamepad(n)` depende del orden de mandos conectados en la sesión. La desconexión/reconexión está probada en el modelo de estados, no con hardware real. La edición externa de `settings.json` se aplica al reiniciar; una futura UI puede cambiar el recurso `Settings` en runtime porque el input lo consulta cada frame. `Network` expone `set_remote` para una fuente futura, pero no hay transporte ni autenticación. El juego sigue pudiendo consumir solo el puerto 0; esta integración no demuestra control de cuatro personajes. No hay bindings independientes ni acordes por slot.

El [gate de seguridad previo](AUDITORIA-SEGURIDAD-CPU-GPU.md#gate-de-seguridad-para-tareas-futuras) sigue abierto por SEC-RAM-001 y la disposición de `ruzstd`; **no fusionar ni comenzar split screen** hasta resolverlo. Pruebas manuales reservadas al usuario: entrada del slot 0 con teclado y mando, dos mandos simultáneos, desconexión/reconexión, cambio de orden de mandos y persistencia de asignaciones tras reiniciar.
