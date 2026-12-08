# Animal Crossing · Port para PC

Fork de [AnimalCrossingRustPort](https://github.com/LeftInWalmart/AnimalCrossingRustPort) para **Animal Crossing de GameCube, edición estadounidense GAFE01, revisión 0**. El port ejecuta el código PowerPC recompilado a Rust y usa Bevy para presentar los gráficos, el audio y los controles en PC.

## Instalar y jugar

Necesitas una imagen de tu disco **GAFE01, revisión 0**. El repositorio publica el código escrito a mano y las herramientas. Desde un clon limpio, primero genera el código Rust y la imagen de arranque a partir de tu disco. Sigue la guía de tu sistema.

| Plataforma | Compilar desde un clon | Ejecutar tu paquete local |
|---|---|---|
| **Linux x86‑64** | [Guía de instalación y compilación para Linux](docs/compilar.md#linux-x86-64) | Ejecuta `./Jugar.sh`. Instala Zenity si quieres usar el selector de disco. También puedes pasar la ruta en la terminal. |
| **Windows x86‑64** | [Guía de instalación y compilación para Windows](docs/compilar.md#windows-x86-64) | Abre `Jugar.cmd` o arrastra tu imagen sobre él. El selector usa Windows PowerShell. |

Al abrir sin argumentos, el port comprueba `game.iso` y busca imágenes compatibles junto al ejecutable y en la carpeta desde la que lo abriste. Si falta la imagen o hay varias compatibles, abre un selector. Tras validar la imagen elegida, intenta copiarla como `game.iso` junto al ejecutable. Conserva un `game.iso` existente y usa la ruta de origen si la copia falla. También puedes pasar la ruta o indicar `AC_DISC`. `--check-disc` realiza la comprobación sin abrir el juego ni copiar archivos.

El build Linux de referencia se preparó en Fedora 45 y requiere **glibc 2.44** en ese paquete. Si usas una distribución con glibc anterior, genera y compila localmente. En Windows usa un controlador compatible con Direct3D 12 o Vulkan. El build cruzado de referencia se probó bajo Wine en iteraciones anteriores. La prueba nativa de Windows sigue pendiente. [Guía de los lanzadores](packaging/LEEME.md)

### Controles y partidas

| Acción | Tecla |
|---|---|
| Mover | Flechas |
| Start | Enter |
| A / B | X / Z |
| Configurar controles | F2 |
| Abrir ajustes | P |
| Ver diagnóstico | F1 |

La tarjeta virtual ahora se guarda en el perfil del usuario y se conserva al reemplazar el paquete: Linux usa `$XDG_DATA_HOME/AnimalCrossingRustPort/memcard/slotA.bin` (o `~/.local/share/AnimalCrossingRustPort/memcard/slotA.bin`) y Windows usa `%LOCALAPPDATA%\AnimalCrossingRustPort\memcard\slotA.bin`. En el primer inicio busca una tarjeta anterior junto al ejecutable y la copia sin borrar el original. Puedes fijar otra ruta con `AC_MEMCARD`; los controles y ajustes también permanecen en el perfil del usuario.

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
- Tarjeta virtual persistente en el perfil del usuario, con migración no destructiva desde el paquete anterior.
- El renderizador usa el descarte de caras pedido por GX y conserva la orientación al convertir tiras de triángulos. El modelo del buzón usa ese estado para dibujar el cuerpo y la tapa.
- Presets de ventana, escala de renderizado, campo visual panorámico y zoom alejado. En vista ampliada, el descarte de actores tiene en cuenta la proyección y **Smooth acres** solicita vecinas antes y reduce el desplazamiento de cámara en el cruce.
- Los rectángulos de fundido y fondos de pantalla completa usan el ancho disponible. El HUD se mantiene centrado. El resultado en el pueblo y al introducir nombres sigue pendiente de validación visual.

## Generación y distribución

El flujo toma `main.dol` y `foresta.rel.szs` de tu imagen, enlaza el módulo, analiza el PowerPC con Ghidra, exporta p-code y genera Rust. Cargo compila ese resultado junto con el runtime. Los CSV generados, el C de referencia, las partes recompiladas y la imagen de arranque se mantienen en tu equipo. [Guía completa de compilación](docs/compilar.md) · [Manual original](docs/upstream.md#what-this-repository-contains)

La distribución pública de este fork es de **código fuente y herramientas**. Aunque GitHub admite binarios como archivos de una Release, los ejecutables de este port contienen funciones y secciones generadas desde el disco. Los paquetes actuales son para uso local. Las imágenes de disco, datos extraídos, compilaciones locales y tarjetas guardadas quedan fuera de Git. [Límites de GitHub Releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)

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
