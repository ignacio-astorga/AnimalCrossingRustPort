# Animal Crossing · Port para PC

Fork de [AnimalCrossingRustPort](https://github.com/LeftInWalmart/AnimalCrossingRustPort) para **Animal Crossing de GameCube, edición estadounidense GAFE01, revisión 0**. El port ejecuta el código PowerPC recompilado a Rust y usa Bevy para presentar los gráficos, el audio y los controles en PC.

## Jugar

Necesitas una imagen de tu disco `GAFE01`. Los ejecutables de esta compilación se entregan aparte del repositorio. La distribución de prueba requiere la imagen durante la ejecución.

| Plataforma | Abrir el juego | Estado de verificación |
|---|---|---|
| **Linux x86-64** | Ejecuta `./Jugar.sh` desde una sesión gráfica con Zenity. También admite una ruta como argumento. | Fedora 45. |
| **Windows x86-64** | Abre `Jugar.cmd` o arrastra tu imagen sobre el lanzador. | Compilación de Windows probada bajo Wine. Prueba nativa pendiente. |

Al abrir sin argumentos, el port comprueba `game.iso` y busca imágenes compatibles junto al ejecutable y en la carpeta desde la que lo abriste. Si falta la imagen o hay varias compatibles, abre un selector. Tras validar la imagen elegida, intenta copiarla como `game.iso` junto al ejecutable. Conserva un `game.iso` existente y usa la ruta de origen si la copia falla. También puedes pasar la ruta o indicar `AC_DISC`. `--check-disc` realiza la comprobación sin abrir el juego ni copiar archivos.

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

### Pantalla y gráficos

Abre **P** y usa las flechas. **Window size** cambia el tamaño de ventana, con opciones 1:1, 4:3, 16:9 y 3440×1440. En pantalla completa se usa el modo actual del monitor. **Internal resolution** cambia la escala de renderizado de 1× a 6×.

| Opción | Efecto |
|---|---|
| **Fit 4:3** | Encuadre original con bandas si hacen falta. |
| **Fill** | Llenado por recorte centrado. |
| **Wide FOV (experimental)** | Abre la proyección horizontal hasta 2,5:1 y centra los elementos ortográficos. Solo muestra geometría que el juego ha enviado a GX. |
| **Camera zoom** | Reduce el aumento de la perspectiva a 85 % o 75 %. Puede combinarse con Wide FOV. El 100 % usa el aumento original. |
| **Smooth acres** | Con campo visual ampliado o zoom alejado, adelanta la solicitud de celdas vecinas dentro de las cuatro ranuras disponibles y reduce el desplazamiento forzado del objetivo de cámara al cruzar. |

El descarte de actores usa el campo visual ampliado. Los fundidos y fondos ortográficos que cubren toda la pantalla usan el ancho completo, y el HUD permanece centrado. **Smooth acres** conserva la carga DMA, las animaciones y los eventos del cruce original. El mapa sigue dividido en celdas, de modo que un zoom fuerte todavía puede revelar huecos fuera de las ranuras disponibles.

El [directorio de texturas 4K](textures/packs/4k/README.md) reserva la estructura de trabajo para el futuro cargador. El [diseño de multijugador](docs/multijugador.md) describe el cooperativo local, la pantalla dividida y las visitas P2P.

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
