# Menú de ajustes del fork

Revisión del código presente en este checkout. Distingue entre ajustes que se pueden usar,
funciones experimentales y capacidades que todavía no equivalen a una función jugable completa.
La revisión es estática; no acredita compatibilidad visual con todos los mandos, monitores o
escenas del juego.

## Acceso rápido

| Tecla | Abre o activa | Alcance |
|---|---|---|
| **P** | Ajustes | Abre el panel unificado. |
| **F2** | Controles | Atajo a los perfiles de la vista principal y de observación. |
| **Guía** o **Start + Select** en el mando del jugador 1 | Ajustes | Abre el panel durante el juego. |
| **F1** | Diagnóstico | Alterna la superposición de contadores y mensajes. |
| **F11** o **Alt+Enter** | Pantalla sin bordes | Previsualiza el cambio de ventana y abre la confirmación. |

El menú del port permite elegir **Jugar → Iniciar** y entrar al título original de GameCube.
En ajustes, usa las flechas o el stick/cruceta del mando del jugador 1 para moverte, Enter/A
para confirmar y Esc/B para volver. El ratón también activa los botones y ajusta los
deslizadores. La entrada del juego se mantiene neutra mientras la interfaz está abierta.

## Pantalla y audio

El archivo `settings.json` conserva los valores. Los valores iniciales entre paréntesis
corresponden a este fork. Los cambios de modo y tamaño de ventana se previsualizan durante
15 segundos. **Mantener** los guarda y **Revertir** restaura la selección anterior.

| Opción | Valores disponibles | Efecto y observaciones |
|---|---|---|
| Volume (100 %) | 0–150 %, pasos de 5 % | Volumen maestro de salida. No hay mezcla independiente para música y efectos. |
| Window | Ventana, sin bordes, pantalla completa | Pantalla completa usa el modo actual del monitor. |
| Gamma (1,00) | 0,50–2,00, pasos de 0,05 | Ajusta la imagen final; 1,00 conserva el valor de salida del juego. |
| VSync (On) | On / Off | Cambia la espera de presentación del monitor; no modifica la lógica del juego, que permanece ligada a su cadencia original. |
| Internal resolution (4×) | 1×–6× | Escala la rasterización GX desde 640×528 y reduce la imagen al tamaño de salida. Consume más recursos a mayor escala. |
| Window size (1280×960) | 960×720, 1080×1080, 1280×720, 1280×960, 1920×1080, 2560×1440, 3440×1440, 3840×2160 | Cambia el tamaño al usar una ventana. En pantalla completa se usa el modo actual del monitor. |
| Framing (Fit 4:3) | Fit 4:3, Fill, Wide FOV | Fit conserva el encuadre 4:3; Fill ocupa la salida recortando bordes; Wide amplía el campo horizontal hasta 2,5:1 y es experimental. |
| Camera zoom (100 %) | 75 %, 85 %, 100 % | Reduce el aumento de la proyección en perspectiva. No cambia la cámara ni el estado del mundo del juego; la interfaz ortográfica no recibe este zoom. |
| Smooth acres (On) | On / Off | En vistas ampliadas adelanta solicitudes de acres vecinos y reduce el desplazamiento del objetivo al cruzar. No elimina el límite de cuatro ranuras de carga. |
| FPS counter (On) | On / Off | Muestra la cadencia de fotogramas que produce el juego. |
| Límite de presentación (sin límite) | 30, 60, 120, 144 o sin límite | Limita la frecuencia de actualización del host. La simulación conserva su reloj original. |

El modo **Wide FOV** solo puede mostrar geometría que el juego ya envió al renderer; el descarte de
actores se adapta a la proyección, pero la carga por acres y sus cuatro ranuras todavía pueden dejar
huecos. Fondos, fundidos y algunos efectos/transiciones requieren validación dentro del juego.

## Pantalla dividida y dispositivos

En **P → Cooperativo** se puede elegir:

- **Una vista**: vista principal a pantalla completa.
- **Dos vistas · automático**: elige columnas o filas según el área útil para dos imágenes 4:3.
- **Dos vistas · columnas** o **filas**: fija la disposición. Las divisiones conservan todos los
  píxeles de la ventana, incluso si sus dimensiones son impares.

La pantalla dividida es un **prototipo de dos perspectivas**, no cooperativo local terminado. El
panel principal muestra la cámara original; el segundo reproduce el mismo fotograma GX con un
desplazamiento lateral de observación. El puerto 1 mueve y centra esa cámara secundaria (por defecto
F6/F7 o eje horizontal; F8 o Start la centra). La segunda vista conserva 4:3 y limita su resolución
interna a 2×. La interfaz secundaria no es un segundo residente: no existe aún un segundo actor con
movimiento, colisión, inventario ni cámara propia. En los bordes de la vista pueden faltar objetos
que el juego no dibujó para su cámara original. Transiciones y rendimiento del pueblo requieren
pruebas manuales.

Al cambiar de **Una vista** a dos vistas, el menú asigna inicialmente **Teclado** a la vista de
observación si estaba desactivada. En las pestañas **Vista principal** y **Vista de observación** se
puede asignar un dispositivo. La vista principal admite **Automático**, teclado o un mando conectado;
Automático combina teclado y mandos que no estén reservados a otra vista. La vista de observación
admite teclado, desactivado o un mando libre. Un mando no puede asignarse a ambas vistas. Los
ordinales de mando dependen del orden de conexión de la sesión y pueden cambiar entre ejecuciones.

El runtime mantiene cuatro puertos GameCube, pero el menú visible configura solo las dos vistas
(puertos 0 y 1). El juego original sigue consultando el puerto 0 para el residente; asignar otros
puertos no crea más jugadores. `Network` reserva un puerto para inyección remota, pero no está
disponible como opción en F2 ni integrado en una sesión funcional; hay un prototipo TCP de prueba
documentado, sin autenticación. Un perfil nuevo empieza en **Una vista**, con el puerto 0 en
**Automático** y los puertos restantes desactivados; al activar dos vistas, el puerto 1 pasa a
**Teclado** si estaba desactivado.

## Configuración de mandos y bindings

En **Controles**, selecciona **Vista principal** o **Vista de observación**. Cada vista
conserva sus asignaciones. El editor permite elegir dispositivo, zona muerta y sensibilidad
del ratón, ver las entradas de una acción, capturar una tecla, botón o eje y restaurar el
perfil. Cuando una entrada ya se usa, el diálogo muestra las opciones válidas para
resolver el conflicto. Una tecla tiene un solo propietario entre vistas que comparten teclado.

Estos son los bindings iniciales de la vista principal:

| Acción GameCube | Teclado / ratón | Mando |
|---|---|---|
| A / B | X / clic izquierdo; Z / clic derecho | South / East |
| X / Y | C / V | West / North |
| Z / Start | D / Enter | Select / Start |
| L / R | A / S; R también clic central | LeftTrigger / RightTrigger |
| L-Analog / R-Analog | A / S | LeftTrigger2 / RightTrigger2 |
| Stick arriba/abajo/izquierda/derecha | Flechas ↑/↓/←/→ | Ejes del stick izquierdo |
| Stick Modifier | Shift izquierdo | — |
| C-stick arriba/abajo/izquierda/derecha | I / K / J / L | Ejes del stick derecho |
| Cruceta arriba/abajo/izquierda/derecha | T / G / F / H | D-pad |

El perfil principal también admite movimiento del ratón si se añade manualmente el binding
`MouseMove:X+`, `MouseMove:X-`, `MouseMove:Y+` o `MouseMove:Y-`. El perfil secundario expone tres
acciones: mover la cámara a izquierda/derecha y centrarla. Sus valores iniciales son F6/F7/F8,
eje horizontal y Start del mando asignado. Las entradas del juego se neutralizan mientras el menú
está abierto. Al desconectar el mando, su puerto queda en estado neutro hasta que vuelva a conectarse.

El esquema 7 de `settings.json` reúne preferencias y perfiles de control en el directorio
de configuración del usuario: %APPDATA% en Windows o $XDG_CONFIG_HOME / ~/.config en Linux,
bajo AnimalCrossingRustPort. `AC_SETTINGS` cambia la ruta del archivo. Si el JSON aún no
incluye perfiles, el port importa el `controls.json` anterior sin modificarlo. `AC_CONTROLS`
permite indicar esa ruta anterior. Si falta ese perfil, el port busca bindings de Dolphin
en Windows. Los valores de retorno del ratón y del modificador del stick conservan soporte
en el JSON.

## Accesibilidad y datos

Accesibilidad reúne escala del menú, contraste, reducción de movimiento y un modo de navegación
solo con teclado. En **Datos**, la copia usa la última tarjeta persistida y validada bajo
`memcard/copias/`. La ficha **Acerca de** exporta un diagnóstico local con las últimas líneas
del registro. Revisa el archivo antes de compartirlo si contiene rutas o mensajes que quieres
mantener privados.

## Packs de texturas HD

El reemplazo de texturas DDS se carga al iniciar si encuentra un pack válido; sin pack se usan las
texturas originales. No hay selector ni interruptor en P/F2 y los cambios de carpeta requieren
reiniciar. La raíz predeterminada es
`texture_pack/` en el directorio de datos del usuario:

- Windows: `%LOCALAPPDATA%\AnimalCrossingRustPort\texture_pack`
- Linux: `$XDG_DATA_HOME/AnimalCrossingRustPort/texture_pack` o
  `~/.local/share/AnimalCrossingRustPort/texture_pack`

Si no están disponibles esas variables, el programa prueba junto al ejecutable. `AC_TEXTURE_PACK`
selecciona otra raíz. El cargador también busca subdirectorios `GAFE01/` o `GAF/`; para ACHD V25,
coloca la carpeta `GAF` dentro de `texture_pack/`, o apunta la variable a la carpeta del pack.

El índice usa las convenciones de nombre de Dolphin y los hashes de textura/paleta; admite DDS
comprimidos BC1/DXT1, BC3/DXT5 y BC7. El reemplazo debe ser una textura 2D con proporción original
y escala entera. Se decodifica el nivel base y se conserva la textura original si no hay coincidencia
usable, el archivo está dañado o se excede el presupuesto. Hay límites de tamaño y memoria; no se
garantiza que todas las texturas del pack coincidan o que la GPU admita cada tamaño. El pack ACHD
no se incluye en el repositorio: debe permanecer en la copia local del usuario. Este reemplazo es
independiente de **Internal resolution**.

El cargador limita cada DDS a 64 MiB, cada dimensión a 8192 píxeles y la caché CPU decodificada a
128 MiB; también limita el recorrido del índice a 100 000 entradas y 12 niveles de directorio.
Las coincidencias exactas de textura/paleta tienen prioridad sobre comodines de paleta y, después,
sobre comodines de hash de textura.

## Otras variables y superficies relacionadas

Además de P/F2, hay parámetros de arranque y del reloj del juego:

| Parámetro | Uso |
|---|---|
| Argumento `ac-bevy <ruta>` o `AC_DISC` | Selecciona la imagen del disco; si se omite, el lanzador busca una compatible o abre un selector. `--check-disc <ruta>` la valida sin arrancar el juego ni copiarla. |
| `AC_TEXTURE_PACK` | Ruta alternativa para el pack DDS. |
| `AC_SPLIT_PREVIEW=1` | Fuerza dos vistas automáticas al arrancar solo si `settings.json` pide una vista; ese arranque empieza con dos vistas sin guardar durante el inicio. |
| `AC_SETTINGS`, `AC_CONTROLS` | Ruta de ajustes y origen alternativo del perfil anterior durante la migración. |
| `AC_MEMCARD` | Ruta alternativa para la tarjeta virtual. |
| `AC_RTC_OFFSET_SECS` | Desplaza el reloj emulado del juego respecto al reloj local, en segundos; por ejemplo, `-86400` equivale a retroceder un día. |

Estas variables son principalmente herramientas de desarrollo y prueba, no controles normales del
menú:

| Parámetro | Uso |
|---|---|
| `AC_PROBE=1` | Activa el perfilador de ritmo, interrupciones y costes de GX; añade informes a `ac_probe.txt`. |
| `AC_PROBE_SECS=n` | En la aplicación, activa el perfilador, guarda un resumen en `ac_probe.txt` y sale tras `n` segundos. |
| `AC_SCREENSHOTS=10,30,...` | Guarda capturas PNG en los segundos indicados desde el inicio. |
| `AC_GX_PROBE=n`, `AC_GX_PROBE_ALL` | Registra información de copias EFB y lotes GX cada `n` fotogramas; al definir la segunda variable incluye todos los lotes. |
| `AC_HOT=n` | Cuenta llamadas a funciones para el informe del watchdog y registra hasta `n` funciones calientes; el valor predeterminado es 15. |
| `AC_ACRE_TRACE=1` | Registra transiciones y solicitudes del cargador de acres. |
| `AC_PAD_SCRIPT=lecturas:mascara,...` | Inyecta una secuencia automatizada de botones en el puerto 0; las máscaras son hexadecimales. |
| `AC_FAKE_PAD=mascara` | Simula un mando en el puerto 0 y alterna la máscara indicada en bloques de 30 lecturas PAD. |
| `AC_NO_INPUT` | En pruebas de preflight, evita que el propio test inyecte botones para avanzar por las pantallas iniciales. |
| F1 | Alterna la superposición de diagnóstico del runtime. |

## Verificación automatizada

Antes del menú unificado, `cargo test --locked -p ac-bevy -p gc-runtime` pasó **28 pruebas de `ac-bevy` y
26 de `gc-runtime`**. La prueba de integración ACHD V25 quedó ignorada porque requiere el pack y
los recursos GAFE01 locales. Estas pruebas cubren cálculos, formatos y contratos de código; no
sustituyen una prueba visual dentro del juego con diferentes escenas, mandos y GPU.

## Hallazgos y prioridades

| Prioridad | Hallazgo | Recomendación |
|---|---|---|
| Alta · expectativa de usuario | “Dos vistas” puede parecer multijugador, pero la segunda cámara observa el mismo juego y el port solo tiene un residente controlable. | Mantenerlo rotulado como prototipo y no anunciarlo como cooperativo hasta integrar un segundo actor y validar interacciones. |
| Media · configuración | La asignación `Gamepad(n)` depende del orden de conexión; no es una identidad persistente del hardware. | Añadir selección por nombre/identificador de dispositivo si se necesita estabilidad entre sesiones. |
| Media · controles | Algunas opciones existen solo en JSON y no se pueden capturar desde F2; la captura de movimiento del ratón no está implementada. | Añadir captura de movimiento del ratón y exponer retorno y modificador si se requieren. |
| Media · textura HD | No hay estado visible de carga/reemplazo por textura ni cambio en caliente del pack. | Mostrar la ruta y el número de coincidencias, errores de DDS y presupuesto usado; conservar siempre el fallback original. |
| Media · recuperación | `settings.json` ilegible o de una versión futura conserva el archivo existente. | Mostrar el error de guardado en el panel. |
| Pendiente de prueba visual | Wide FOV, transiciones, artefactos en bordes de panel, combinaciones de zoom y packs HD no están cubiertos por pruebas de unidad. | Probar escenas representativas, relación de aspecto, resoluciones, hotplug y GPU real; documentar fallos observados. |

## Código y documentación revisados

- Preferencias y persistencia: [`settings.rs`](../rust/crates/ac-bevy/src/settings.rs).
- Menú, perfiles, dispositivos y captura: [`ui/`](../rust/crates/ac-bevy/src/ui/) y [`input.rs`](../rust/crates/ac-bevy/src/input.rs).
- Disposición de paneles y cámara secundaria: [`panels.rs`](../rust/crates/ac-bevy/src/panels.rs), [`observer.rs`](../rust/crates/ac-bevy/src/observer.rs) y [`gxrender.rs`](../rust/crates/ac-bevy/src/gxrender.rs).
- Sustitución DDS: [`texture_pack.rs`](../rust/crates/ac-bevy/src/texture_pack.rs) y [guía del pack](../textures/packs/4k/README.md).
- Estado y prueba del prototipo: [pantalla dividida](prototipo-pantalla-dividida.md), [asignación de entrada](input-slots.md) y [segundo residente](segundo-residente.md).
