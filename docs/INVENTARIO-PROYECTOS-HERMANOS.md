# Inventario de ideas para adaptar de proyectos hermanos

Estado: revisión de código local, 7 de diciembre de 2026. «Adaptar» significa implementar el comportamiento en la arquitectura Rust; no copiar automáticamente C/C++ ni activos del juego. Esta lista es una cola de trabajo, no una declaración de funciones terminadas. Cada cambio debe conservar una opción de comportamiento original y pasar pruebas no visuales antes de la prueba oficial del usuario.

## Proyectos revisados y límites de la evidencia

| Proyecto local | Hallazgo comprobado | Precaución |
|---|---|---|
| [Nookery](../../Nookery-master/README.md) | Renderer Aurora, pantalla ancha, acres continuos, controles y opciones de calidad de vida. | Su código C/C++ modifica lógica del juego además del renderer; el Rust usa p-code generado y Bevy/wgpu. |
| [ACGC-PC-Multiplayer](../../ACGC-PC-Multiplayer-master/README.md) | Host/cliente y servidor dedicado documentados; cargador DDS/XXHash64 en código. | Su README advierte que es beta y pide respaldar partidas. No integrar sincronización ni saves sin pruebas de consistencia. |
| [ACGC-Vita-Port](../../ACGC-Vita-Port-master/README.md) | Proyección de tres modos y cargador de texturas en `pc/src`. | Esta copia local contiene mucho código compartido con el port PC; su README aquí no demuestra por sí solo el multijugador Vita descrito en el contexto. Verificar la rama/plataforma antes de atribuirle esa función. |
| [AnimalCrossingRustPort original](../../AnimalCrossingRustPort-main/README.md) | Referencia del pipeline de recompilación, HLE y render. | Comparar cada adaptación con la semántica original y con el corpus de fidelidad. |
| [ac-decomp](../../ac-decomp-master/README.md) | Fuente legible para identificar campos, actores, eventos y transiciones. | La estructura C no se traslada directamente a direcciones estables del binario recompilado. |

## P0: visión, acres y efectos de pantalla

1. **Proyección panorámica por tipo.** Adaptar la máquina de estados 0/1/2 de [aurora_widescreen.cpp](../../Nookery-master/pc/src/aurora_widescreen.cpp): perspectiva expandida, UI ortográfica centrada y rectángulos de efecto a pantalla completa. En el fork ya existen `Framing::Wide`, corrección ortográfica y zoom en [gxrender.rs](../rust/crates/ac-bevy/src/gxrender.rs). Falta verificar overlays, inventario, nombre, interiores, vídeo y NES con cambios de estado dentro del mismo frame. Aceptación: capturas y trazas GX para 4:3, 1:1, 16:9 y 21:9, sin franjas sin fundir ni UI desplazada.
2. **Viewport y HUD por rol.** Adaptar el tratamiento de viewport parcial y borde del HUD de Nookery, sin aplicar una sola escala a todos los draw calls. Comparar `pc_widescreen_set_viewport` con el blit y el viewport del fork. Aceptación: menús mantienen proporción y fondos/fundidos cubren toda la salida.
3. **Acres continuos completos.** Revisar [acgc_settings.cpp](../../Nookery-master/pc/src/acgc_settings.cpp), [m_camera2.c](../../Nookery-master/src/game/m_camera2.c), [ac_birth_control.c](../../Nookery-master/src/actor/ac_birth_control.c) y los gestores de eventos y NPC. El `Smooth acres` actual en [view_options.rs](../rust/crates/gc-runtime/src/view_options.rs) adelanta vecinas y atenúa cámara, pero no elimina de forma general la barrera ni mantiene todos los actores adyacentes. Adaptar en etapas: ventana de carga, vida de actores, culling, cruce de evento, cámara. Aceptación: recorrer bordes en ambos sentidos sin pausa, pop-in, duplicación de actor o pérdida de eventos; comparar estado persistente.
4. **Culling para zoom 75/85 %.** Revisar límites de aparición y muerte de actores, objetos, sombras y efectos al ampliar la vista. Un objeto puede no existir aunque el renderer acepte su proyección. Aceptación: barrido instrumentado de bordes a 1:1 y ultrawide, con conteos de spawn/despawn y prueba visual del usuario.
5. **Geometría de escenas 4:3.** Identificar huecos reales del tren, interiores y fondos, y extender fondos o añadir geometría solo con activos propios o generados localmente. No confundirlo con un fallo de aspect ratio. Aceptación: lista de escenas cubiertas y fallback 4:3 cuando no exista solución fiel.
6. **Escala interna separada.** El fork ya ofrece 1×–6× y presets de ventana. Verificar EFB copies, texel snapping, UI y consumo GPU en 4K; no duplicar implementación. Aceptación: hashes/medidas de render y comportamiento de efectos en cada escala.

## P1: texturas, entrada y guardados

7. **Packs Dolphin compatibles.** Evaluar [pc_texture_pack.c](../../ACGC-PC-Multiplayer-master/pc/src/pc_texture_pack.c) y el cargador de Nookery. Añadir a Rust índice XXHash64, DDS BC1/BC3/BC7 y PNG donde el backend lo soporte; resolver texturas paletizadas, formato de nombres y hash exactamente con fixtures. La carpeta [4k](../textures/packs/4k/README.md) hoy es solo una propuesta PNG, no un cargador. Aceptación: fixture conocido sustituye una textura y un pack parcial/corrupto cae a la original sin crash.
8. **Caché y recarga de packs.** Tomar el patrón de índice/cache y recarga de Nookery, con límites de memoria, dimensiones, rutas confinadas, orden de prioridad y publicación entre frames. Aceptación: reload no deja recursos GPU colgados ni cambia partidas.
9. **Gestor de packs.** Considerar descarga/verificación/conversión del port Android solo después de documentar procedencia, licencia, checksum, consentimiento y fallback offline. No incluir packs de terceros en el repo.
10. **Input por dispositivo y jugador.** Adaptar ideas de [acgc_game_pointer.cpp](../../Nookery-master/pc/src/acgc_game_pointer.cpp) y el menú de controles de Nookery: teclado, ratón, mando, hotplug, deadzone, bindings múltiples y conflictos. El fork ya tiene controles configurables, pero no router de slots. Aceptación: desconectar/reconectar mando y cambiar bindings sin entradas fantasma.
11. **Ratón completo.** Adaptar puntero para caminar, inventario y overlays; probar coordenadas con Fit, Wide, zoom y distintas escalas. Aceptación: hit testing consistente en 1:1 y 21:9.
12. **Card A/Card B y selección de pueblo.** Estudiar el modelo de Nookery para múltiples pueblos visitables. Mantener el formato GCI, verificar integridad antes de carga, respaldo atómico y migración; el fork usa ahora tarjeta virtual `memcard/slotA.bin`. Aceptación: importar/exportar sin alterar el original y reabrir tras cerrar.
13. **Rutas UTF-8 en Windows.** Probar selector, copia de imagen, configuración, saves y packs con usuario/ruta no ASCII. Aceptación: smoke test automatizado de rutas Unicode.

## P2: calidad de vida opcional

14. Texto rápido y «siempre rápido»; opción desactivable y prueba de diálogos, sonidos y eventos asociados.
15. Mejoras de tienda en solitario; opción desactivada por defecto y prueba de disparadores de progreso.
16. Resetti opcional; opción por partida, sin invalidar checksums ni corromper guardados.
17. Cámara exterior controlable; integrar con zoom y límites de escenas/eventos, sin cambiar cámaras de cinemáticas.
18. Cambio de herramienta por cruceta y rueda; resolver conflicto con controles originales.
19. Isla sin GBA; revisar secuencia de llegada, inventario y guardado antes de habilitar.
20. Calendario extendido; auditar todos los campos de fecha y eventos antes de ampliar a 3000.
21. Visor de modelos por categoría; herramienta de diagnóstico para skins, NPC y peces, sin incluir assets en releases.
22. UI de prelanzamiento, temas y HUD escalable; diseño propio sobre Bevy y pruebas de legibilidad.
23. Emulador NES con ROM propias; proyecto separado, con compatibilidad de aspect ratio y guardado. Sin distribuir ROM.
24. Traducción desde disco europeo; primero verificar correspondencia de edición, codificación y derechos de datos. No mezclar con GAFE01 sin tabla de equivalencias.
25. Presets de resolución 480p/720p/1080p y escalador opcional; medir calidad, latencia y coste antes de adoptar FSR u otro algoritmo.
26. Reverb/DSP; comparar audio con referencia y medir presupuesto CPU antes de activarlo.

## P3: multijugador, diseño futuro; sin implementación en esta etapa

27. Host autoritativo, cliente y servidor dedicado: estudiar protocolo, ownership, permisos y consola de [ACGC-PC-Multiplayer](../../ACGC-PC-Multiplayer-master/pc/DOCUMENTATION.md). Diseñar `PlayerSlot` sin copiar sincronización beta.
28. Residentes e invitados: identidad, casa, inventario, permisos y política de guardado separados. Un visitante desconectado que quede como NPC requiere estado persistente y reglas explícitas de interacción.
29. Sincronización de mundo: fauna, tiendas, cartas/regalos, museo, acciones simultáneas y eventos; registrar comandos y pruebas de determinismo antes de tocar saves reales.
30. Cooperativo local y pantalla dividida: cámaras, viewport, HUD, audio e input independientes; ninguno de los tres árboles inspeccionados demuestra una solución lista para integrar en este runtime Rust.
31. Chat, emotes y moderación; solo después de definir transporte, autenticación, bloqueo y retención de datos.
32. Guardado del servidor, backups y recuperación tras desconexión; evitar escritura concurrente de una misma GCI y verificar replay de eventos.

## Decisiones de arquitectura y orden recomendado

- Mantener Bevy/wgpu mientras se corrigen visión y celdas. Aurora ofrece una referencia útil, pero reemplazar el backend es una migración grande; primero definir un contrato de frames GX, texturas, EFB y presentación y medir la ganancia esperada.
- Implementar P0 en incrementos verificables: traza de proyecciones → viewport/efectos → streaming/vida de actores → eventos de cruce → barrido de culling. Conservar switches individuales y comparar con modo original.
- Para packs, elegir un contrato Dolphin compatible o uno propio versionado y documentar conversión. La carpeta 4K actual no equivale a compatibilidad DDS.
- No integrar red hasta cerrar guardado/fidelidad de un jugador. El diseño existente está en [multijugador.md](multijugador.md).
- Antes de copiar fragmentos, verificar licencia y procedencia de cada archivo y registrar atribución. No copiar imágenes de juego, ROM, GCI, código generado desde disco ni ejecutables al árbol publicable.

## Comprobaciones pendientes de fuente

El contexto aportado menciona multijugador de Vita, ticket UDP, un fork de diálogos con IA y Dolphin `Widescreen.cpp`; esos árboles o archivos concretos no quedaron demostrados en la inspección local de este documento. Son pistas de investigación, no capacidades confirmadas ni tareas listas para portar. El estado funcional del Rust debe validarse con el corpus del juego; leer código y README no demuestra equivalencia visual o de guardado.
