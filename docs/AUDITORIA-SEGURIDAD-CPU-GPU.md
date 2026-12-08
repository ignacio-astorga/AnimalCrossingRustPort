# Auditoría de seguridad previa a nuevas funciones

Estado: **gate abierto**, 7 de diciembre de 2026. Alcance: Rust escrito a mano del fork y las 48 partes regeneradas en una copia limpia; contraste de clones locales Nookery `1295ed1`, ACGC-PC-Multiplayer rama `multiplayer` `e44f2e0` y ACGC-Vita-Port `46fb6b4`. No se abrió el juego ni se hicieron pruebas visuales.

## Inventario reproducible

La salida íntegra (archivo:línea:texto) está en `.fork-build/security-rust-inventory.txt.gz` del workspace, SHA-256 `9713edd803ae3dcdd23cb5457b15e2d6515cb3cf77c2839e6dbba6723fce72c3`. Se regenera con:

```bash
rg --no-ignore -n '\bunsafe\b|extern "C"|transmute|ManuallyDrop|MaybeUninit|mem::forget' \
  .fork-build/clean-smoke-20261207/rust/crates -g '*.rs' |
  gzip -9 > .fork-build/security-rust-inventory.txt.gz
gzip -cd .fork-build/security-rust-inventory.txt.gz | wc -l
```

Resultado: 54.655 líneas; 54.631 en `crates/recomp` generado y 24 en Rust escrito a mano. La salida por **ocurrencia y columna** está en `.fork-build/security-rust-occurrences.tsv.gz`, SHA-256 `e9cd91f2d9c0942b6c86d100e2a54cf086c7f57244d9b580927a8e9ee80248ee`. Un escaneo de todos los `.rs` cuenta 34.280 expresiones `unsafe {` (34.261 generadas, 19 manuales), 3 `unsafe impl` manuales, 20.322 atributos `#[unsafe(no_mangle)]` generados y un `mem::forget` manual. No encontró `unsafe fn`, `extern "C"`, `transmute`, `ManuallyDrop` ni `MaybeUninit`. Se reproduce buscando **cada coincidencia** de esos patrones y guardando ruta, línea, columna y tipo; el inventario está completo para esos tokens en los archivos `.rs` regenerados, pero los comentarios/strings y macros expandidas no están analizados por AST. La mayoría del generado son llamadas `unsafe{f_<dirección>(...)}` a símbolos de otra parte emitidas por `tools/gen_rust.py:269`. Falta justificar formalmente la invariante común de esas 34.261 llamadas antes de cerrar el gate.

En el código escrito a mano aparecen `unsafe impl Send/Sync` y `UnsafeCell` en `gc-core/src/lib.rs` y `gc-runtime/src/lib.rs`; FFI Win32 y punteros en `gc-runtime/src/hostprof.rs`; FFI de timer en `sched.rs`; reinterpretación de vértices/índices en `ac-bevy/src/gxrender.rs`; `mem::forget` del stream de audio en `ac-bevy/src/main.rs`. `hostprof.rs` conserva comentarios `SAFETY`, pero debe revisarse cada llamada individual. `memcard.rs` no contiene `unsafe` directo. La búsqueda se aplica al código generado **después** de `gen_rust.py`, no a solo el repositorio publicable.

## Modelo de propiedad CPU/GPU

| Flujo | Código | Propiedad y barrera observada | Estado |
|---|---|---|---|
| CPU invitada escribe MEM1; GX lee comandos, vértices y texturas | `Machine::ram`, `Ctx::ram`, `gx::Gx::push/exec` | `Machine` y `Ctx` exponen `&mut` desde `UnsafeCell`/puntero. La justificación actual es un único hilo invitado. Falta demostrar que no existen dos préstamos mutables simultáneos en llamadas reentrantes. | **Sin prueba de exclusividad completa.** |
| Decodificador CPU → renderer | `gx::FrameShared::pending/latest/textures` | Publica `Frame` por valor bajo `Mutex`; renderer clona `Arc<Frame>` y `Arc<Texture>`. La vida útil impide mutación posterior de esos valores. `AtomicU64` cuenta publicaciones, no protege RAM. | Modelo sólido para snapshots; confirmar rutas auxiliares. |
| Renderer CPU → GPU | `gxrender.rs` `queue.write_buffer`, `queue.write_texture` | Los bytes se copian al queue de wgpu antes de reutilizar las `Vec`; las copias EFB se ordenan en el `CommandEncoder`. Los dos `from_raw_parts` tienen `SAFETY`, pero su premisa de layout/endian debe verificarse por target. | Revisar longitud, overflow y GPU backend. |
| GPU → CPU invitada | EFB copy y decodificación de textura | El renderer mantiene texturas GPU por clave; no se observó un mapeo GPU directo a `Machine::ram` en los sitios inspeccionados. | **No probar inexistencia global sin trazar todas las llamadas de `map_async`/readback.** |

**SEC-RAM-001 (en revisión, bloqueante para render):** `Machine::ram()` devuelve `&mut [u8]` desde `&self`; `Ctx::ram()` hace lo mismo desde un puntero. Argumento: dos llamadas reentrantes pueden crear préstamos mutables solapados aunque el hilo sea único. Falta una prueba de alcanzabilidad del patrón durante el frame y una revisión de todos los retenes de slice. No se corrige sin esa evidencia; la corrección mínima sería imponer una única concesión de acceso por fase, sin alterar bytes ni orden de frames.

**SEC-GPU-002 (en revisión):** wgpu recibe snapshots, pero falta cerrar el mapa exhaustivo de lecturas CPU de recursos GPU y verificar el contrato de `queue.write_*` para cada backend. No hay PoC de carrera ni cambio aplicado.

## `ruzstd`

`cargo tree -i ruzstd --locked` lleva de `ac-bevy` a `bevy_image 0.19.1` y `ruzstd 0.8.3`. `cargo audit` informa **RUSTSEC-2026-0344**, severidad 7.5 (alta), descompresión bomba; versión corregida >=0.9.1. `bevy_image/src/ktx2.rs` usa `StreamingDecoder::new` y `read_to_end` para niveles KTX2 Zstandard, sin límite explícito de bytes en esa ruta. Assets KTX2 externos podrían llegar a ese loader si Bevy los carga. El fork no contiene invocación directa a `ruzstd` ni un cargador KTX2 propio; no se demostró que el juego cargue un KTX2 de usuario. **SEC-DEP-003: alto por dependencia potencialmente alcanzable; explotación en este fork no verificada.** Recomendación: desactivar el feature KTX2/Zstandard no usado o actualizar Bevy/dependencia a una combinación compatible y auditada, en tarea atómica con build y tests. No se cambia el lockfile a ciegas.

La búsqueda de `ruzstd` en los tres proyectos C/C++ no obtuvo coincidencias. Eso demuestra ausencia de ese nombre en los archivos revisados, no ausencia de toda descompresión ni límites correctos. Nookery usa su propio pipeline de assets/Aurora; copiarlo no resolvería automáticamente la dependencia de Bevy.

## Auditoría cruzada y límites

| Proyecto | Evidencia de diseño | Riesgo pendiente, sin atribuir exploit |
|---|---|---|
| Nookery | `pc/src/aurora_platform.cpp` emplea `std::mutex`, `std::recursive_mutex` y `std::atomic` para tablas y contadores; el renderer está detrás de Aurora. | C/C++ no usa la palabra clave Rust `unsafe`; una búsqueda vacía de esa palabra no es auditoría de memoria. No se demostró equivalencia de barreras Aurora con wgpu. |
| Multiplayer | `pc/src/pc_net.c` mantiene ventana de retransmisión y copia estructuras al wire; `pc/src/pc_dedicated.c` usa `pthread_mutex` para una cola. | Revisar tamaños de paquetes y layouts antes de reutilizar red. Ninguna ruta de red se copió al Rust. |
| Vita | `pc/src/pc_gx.c` comprueba capacidad antes de `memcpy` al display list; `pc/src/pc_os.c` tiene stubs de mutex. | La comprobación `off + len > size` exige revisar overflow de enteros; no hay PoC ni se afirma vulnerabilidad. Los stubs no son un modelo de sincronización transferible. |

## Gate de seguridad para tareas futuras

Antes de fusionar una feature: (1) actualizar inventario de `unsafe` manual y generado; (2) justificar cada `unsafe` nuevo con `// SAFETY:` y prueba de la invariante; (3) pasar Miri en tests que **ejerciten** los módulos tocados; (4) ejecutar `cargo audit` sin hallazgos críticos y disponer los altos con evidencia y decisión explícita; (5) documentar propiedad, vida útil y barreras de cualquier dato CPU/GPU; (6) compilar `--locked` y pasar tests de código; (7) conservar la fidelidad. En el plan vigente este informe es un gate previo a A05/A11d; no autoriza iniciar render mientras SEC-RAM-001 y el inventario del generado carezcan de cierre.

## Evidencia de pruebas y disposición

`cargo build --locked -p ac-bevy` pasó en la copia limpia tras regenerar las 48 partes y disponer de Wayland/udev/ALSA; solo informó `dead_code` en `hostprof.rs`. `cargo miri test --locked -p gc-runtime --lib` pasó los 5 tests existentes antes de añadir el test de tarjeta. El nuevo test `ACRECARD` pasó con Cargo y con Miri usando `-Zmiri-disable-isolation` porque escribe un archivo temporal; no ejercita `Machine::ram` en concurrencia ni importación GCI. El resultado no cierra SEC-RAM-001. `cargo audit` encontró el alto de `ruzstd` y la advertencia de mantenimiento de `ttf-parser`. La única modificación del runtime extrae `load_from/save_to` y añade ese test sin `unsafe` nuevo ni cambio de formato. Hallazgos sin PoC o argumento suficiente permanecen **en revisión**.

**Bloqueante principal para render:** SEC-RAM-001; falta demostrar exclusividad real de los préstamos de MEM1 durante toda la cadena CPU→GX→GPU y justificar la invariante común de los bloques `unsafe` generados.
