# Probar la pantalla dividida experimental

El primer panel muestra la cámara del juego. El segundo muestra una vista de observación con desplazamiento lateral. Las diferencias de perspectiva se aprecian mejor cuando hay objetos en primer plano y un fondo más lejano. El segundo residente y la cámara que lo sigue corresponden a los siguientes hitos. [Plan y criterios de aceptación](plan-pantalla-dividida.md)

## Activar y configurar

1. Abre el port con la ISO GAFE01 rev. 0 y pulsa **F2**.
2. En **Presentación**, elige **Dos vistas · automático**, **columnas** o **filas**. El modo automático maximiza el área disponible para imágenes 4:3.
3. En **Vista de observación**, selecciona **Teclado** o un mando. Para usar dos mandos, asigna el otro a **Vista principal**. **Automático** en la vista principal admite teclado y mandos libres.
4. Selecciona una acción y pulsa **Enter** para añadir una entrada. **Retroceso** limpia las entradas de la fila. **Restaurar perfil** recupera los valores de esa vista. Usa las flechas, Tab y los botones del menú para navegar.

| Entrada secundaria por defecto | Acción |
|---|---|
| F6 / F7 o eje horizontal del mando asignado | Mover el punto de observación |
| F8 o Start del mando asignado | Centrar la cámara |
| F2 / Esc | Cerrar el menú |

Los cambios se aplican en la sesión y se guardan en los archivos de configuración del perfil. Si se desconecta un mando, su vista recibe entrada neutra. Al reconectarlo durante la misma sesión conserva su asignación. Puedes volver a **Una vista** desde el mismo menú.

Para una prueba aislada por terminal, compila según la [guía](compilar.md) y usa un directorio temporal para la tarjeta y la configuración.

```bash
prueba=$(mktemp -d)
AC_MEMCARD="$prueba/slotA.bin" \
AC_SETTINGS="$prueba/settings.json" \
AC_CONTROLS="$prueba/controls.json" \
AC_SPLIT_PREVIEW=1 "/ruta/al/fork/rust/target/debug/ac-bevy" "/ruta/a/tu-disco.iso"
```

## Qué hace el renderer

### Límite de la implementación actual

La salida dividida actual no crea dos cámaras Bevy. `gx_pass` recibe un único fotograma
del juego recompilado y reproduce sus lotes GX dos veces en EFB independientes; luego
compone cada resultado en un rectángulo físico calculado por `panels.rs`. El segundo
pase desplaza la perspectiva para dar paralaje, pero reutiliza los actores y datos que
el juego ya entregó en el fotograma. Por eso es una vista observadora: no equivale a
un segundo residente, una cámara que siga a otro jugador ni un HUD independiente.

Bevy 0.20.1 sí permite definir `Camera::viewport`, pero añadir una segunda cámara al
pipeline actual no es un cambio intercambiable: `gx_pass` es un postproceso del grafo
Core3d que blitea a `ViewTarget`; Bevy lo ejecutaría por vista mientras el compositor
GX ya produce ambos paneles en el target compartido. Sin separar la salida GX por
cámara y definir quién limpia/completa cada región, eso puede repetir el pase o borrar
la imagen de la otra vista. El enfoque manual actual evita ese conflicto y conserva
la UI como overlay común. La siguiente fase para dos residentes debe primero crear y
actualizar un actor invitado con estado propio; después podrá asociar cámaras Bevy a
cada participante con targets y HUD claramente separados.

Los tests automatizados verifican el cálculo de rectángulos, que los paneles cubran
cada píxel una sola vez y que el desplazamiento de observación no se aplique a las
proyecciones ortográficas. No prueban una segunda simulación de jugador.

```mermaid
flowchart LR
  F[Un fotograma GX] --> A[Reproducción de la cámara del juego]
  F --> B[Reproducción con desplazamiento lateral]
  A --> C[Color, profundidad y copias A]
  B --> D[Color, profundidad y copias B]
  C --> V[Composición en una ventana]
  D --> V
```

- La ventana elige columnas o filas según cuál deje más superficie útil para contenido 4:3. El panel del juego toma los ajustes de presentación. El secundario conserva 4:3 y usa como máximo resolución interna 2×.
- La segunda reproducción usa los lotes entregados por la cámara actual. En el borde pueden faltar actores, terreno o caras que esa cámara descartó. Los efectos que dependen del punto de vista original, incluidos ciertos iris y transiciones en perspectiva, requieren validación. El desplazamiento actúa sobre los lotes de perspectiva y mantiene la posición de la interfaz ortográfica.
- Cada panel mantiene sus buffers de trabajo y copias de efectos. Ambos paneles comparten la caché de texturas, incluidos los reemplazos HD. El panel secundario usa escala interna de hasta 2×. El coste del segundo pase en el pueblo requiere mediciones. [Renderer](../rust/crates/ac-bevy/src/gxrender.rs) · [Cálculo de paneles](../rust/crates/ac-bevy/src/panels.rs)

## Verificación automatizada en Linux

Con los archivos generados del juego disponibles, estos comandos verifican el cálculo de paneles, el paralaje de la vista secundaria, el agrupado GX, el movimiento del observador y los contratos de los shaders y sus buffers.

```bash
cd rust
cargo test --locked -p ac-bevy -p gc-runtime
cargo build --locked -p ac-bevy
```

La compilación y las 39 pruebas pasaron con Rust 1.100.1. El ensayo gráfico usa Vulkan sobre X11 en una sesión aislada, con tarjeta y configuración temporales. Esta etapa comprueba presentación y controles de la vista de observación. La validación de dos residentes, transición de escena y guardado compartido corresponde al recorrido de integración posterior. [Recorrido y puntos de entrada](segundo-residente.md)

### Prueba gráfica del prototipo de origen

Se ejecutó el port con GAFE01 rev. 0, resolución interna 1× y **Fit 4:3**, mediante Vulkan en una RTX 3060 y una pantalla X11 virtual. Cada sesión usó su propio directorio temporal. Se usaron `AC_SCREENSHOTS` para las capturas y `AC_PROBE_SECS` para el cierre automático.

| Configuración | Resultado observado |
|---|---|
| Individual, 1280×960 | La escena 3D del título ocupa una sola vista. El proceso termina correctamente. |
| Dos columnas, 1280×720 | Las dos vistas presentan el mismo fotograma del título. Los edificios cambian de posición en la vista secundaria y el logotipo conserva su encuadre. |
| Dos filas, 1080×1080 | El logotipo de arranque conserva su encuadre en ambos paneles. En el título aparece el desplazamiento de los edificios en la vista secundaria. |
| F8, 1280×720 | Se envía F8 a la ventana después de la captura de los 32 segundos. Antes de pulsar, cerca del 74 % de los píxeles difieren en más de 10 niveles en algún canal RGB. A los 36 y 40 segundos, las áreas 4:3 coinciden píxel a píxel. |

Los tiempos de esta prueba incluyen carga inicial y captura de pantalla en un entorno virtual. La comparación de rendimiento del pueblo requiere una prueba dedicada.
