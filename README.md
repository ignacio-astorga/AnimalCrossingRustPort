# Animal Crossing · Port para PC

Fork de [AnimalCrossingRustPort](https://github.com/LeftInWalmart/AnimalCrossingRustPort) para **Animal Crossing de GameCube, edición estadounidense GAFE01, revisión 0**. El port ejecuta el código PowerPC recompilado a Rust y usa Bevy para presentar los gráficos, el audio y los controles en PC.

## Jugar

Necesitas una imagen de tu disco `GAFE01`. Los ejecutables de esta compilación se entregan aparte del repositorio. La distribución de prueba requiere la imagen durante la ejecución.

| Plataforma | Abrir el juego | Estado de verificación |
|---|---|---|
| **Linux x86-64** | Ejecuta `./Jugar.sh "/ruta/a/Animal Crossing.iso"` | Fedora 45. Arrancó, recibió entrada y llegó al diálogo inicial de K.K. |
| **Windows x86-64** | Arrastra la imagen sobre `Jugar.cmd` | El ejecutable llegó al diálogo inicial de K.K. bajo Wine en un escritorio virtual. Prueba en Windows nativo pendiente. |

También puedes llamar a `AnimalCrossing` o `AnimalCrossing.exe` con la ruta de la imagen, ponerla como `game.iso` junto al ejecutable o indicar su ruta en `AC_DISC`. Usa `--check-disc` antes de la ruta para comprobar la edición y la tabla de archivos sin abrir el juego.

El build Linux de referencia requiere **glibc 2.44**, ALSA, Wayland, udev y un controlador gráfico compatible. Para una distro con glibc anterior, compila en esa distro o en un entorno con una base compatible. En Windows se requiere un controlador compatible con Direct3D 12 o Vulkan. Consulta [la guía del paquete](packaging/LEEME.md) para ver los comandos de lanzamiento.

### Controles y partidas

| Acción | Tecla |
|---|---|
| Mover | Flechas |
| Start | Enter |
| A / B | X / Z |
| Configurar controles | F2 |
| Abrir ajustes | P |
| Ver diagnóstico | F1 |

Los lanzadores abren el juego desde el directorio del paquete. Allí se crea `memcard/slotA.bin`; conserva ese archivo al actualizar. El port guarda los controles y ajustes en la carpeta de configuración del usuario. Puedes sobrescribir las rutas mediante `AC_MEMCARD`, `AC_CONTROLS` y `AC_SETTINGS`.

## Cambios del fork

- Arranque directo con una ruta de disco y detección de `game.iso` junto al ejecutable.
- Validación del identificador, la revisión y la estructura básica de la tabla de archivos del disco, con errores legibles antes de iniciar Bevy.
- Rechazo de CISO con tamaño de bloque cero.
- Lanzadores para Linux y Windows que fijan el directorio de la tarjeta virtual.
- El renderizador usa el descarte de caras pedido por GX y conserva la orientación al convertir tiras de triángulos. El modelo del buzón usa ese estado para dibujar el cuerpo y la tapa.

## Construir desde el código

Los archivos que se generan a partir del disco quedan locales y están excluidos de Git.

1. **Extrae y genera el workspace.** El [manual original](docs/upstream.md#what-this-repository-contains) describe la extracción, el enlace de `foresta.rel`, la exportación desde Ghidra y la generación de Rust, incluidos los requisitos de herramientas.
2. **Compila el cliente de escritorio.** Si partes de una generación sin lockfile, ejecuta primero `cargo generate-lockfile` dentro de `rust/`. Conserva ese archivo para repetir el build con las mismas dependencias.

   ```bash
   cd rust
   cargo build --locked -p ac-bevy
   ```

   El perfil dev generado aplica optimización a las partes recompiladas. Cargo deja `ac-bevy` o `ac-bevy.exe` en `target/debug/`. Pasa la ruta de tu disco como argumento para ejecutar el binario.
3. **Verifica una reconstrucción.** Ejecuta el preflight sin interfaz con `AC_DISC` apuntando a la imagen y revisa `preflight_report.txt`.

   ```bash
   AC_DISC="/ruta/a/Animal Crossing.iso" cargo run --locked -p ac-recomp --bin preflight -- 90
   ```

   En PowerShell, asigna la ruta con `$env:AC_DISC = 'C:\ruta\Animal Crossing.iso'` y ejecuta el mismo comando de Cargo.

## Arquitectura

| Componente | Responsabilidad |
|---|---|
| `tools/` y `sheets/` | Extracción, análisis en Ghidra y generación de funciones Rust desde p-code. |
| `gc-core` | Contexto PowerPC, memoria virtual y contrato entre código generado y runtime. |
| `gc-runtime` | Servicios de consola, entrada, tarjeta de memoria, audio y decodificación GX. |
| `ac-recomp` | Arranque y despacho del ejecutable recompilado. |
| `ac-bevy` | Ventana, renderizado, audio, controles y opciones de escritorio. |

## Límites conocidos

El upstream documenta que faltan la vibración, el enlace con GBA y e-Reader y parte de los efectos del DSP. Las pruebas de arranque cubrieron desde el título hasta el diálogo inicial de K.K. La equivalencia completa del juego, el guardado y la recarga requieren pruebas adicionales. Consulta el [manual original](docs/upstream.md#known-gaps) para ver las carencias documentadas y los diagnósticos disponibles.

**Créditos y licencia.** Trabajo original de [LeftInWalmart y colaboradores](https://github.com/LeftInWalmart/AnimalCrossingRustPort). Código bajo la [licencia GPL v2](LICENSE). Animal Crossing pertenece a Nintendo.
