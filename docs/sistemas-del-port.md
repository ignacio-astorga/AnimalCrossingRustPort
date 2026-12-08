# Cómo funciona el port de Animal Crossing

**Edición documentada:** port Rust de GAFE01 rev. 0, base `83335ef` de `portable-pc`. Esta guía describe la partida individual que recibe el experimento. Deluxe tiene un árbol de trabajo distinto. Las líneas de HD, audio y multijugador que se desarrollan en paralelo aparecen con su estado en la [hoja de ruta](hoja-de-ruta.md).

## Del disco al pueblo

El PC ejecuta una traducción del programa original. Ese programa conserva las reglas del pueblo: cuándo abre una tienda, cómo camina un vecino y qué ocurre cuando recoges un objeto. El port le proporciona los servicios que esperaba encontrar en una GameCube y convierte el resultado en imagen y sonido para el PC. A ese programa lo llamaremos **juego invitado** y al programa de escritorio que lo ejecuta, **anfitrión**.

```mermaid
flowchart TB
  D[Disco propio GAFE01 rev. 0] --> X[Extracción y enlace]
  X --> H[Ghidra y hojas de instrucciones]
  H --> R[Generador Rust y 48 partes]
  R --> E[Ejecutable local]
  D --> L[Lecturas de disco durante el juego]
  E --> J[Juego recompilado]
  L --> J
  J <--> M[Runtime de consola]
  M --> V[Fotograma GX]
  M --> A[Muestras estéreo]
  V --> B[Ventana Bevy y GPU]
  A --> C[Dispositivo de sonido]
  I[Teclado o mando] --> M
  M <--> T[Tarjeta del perfil]
```

### Preparación, arranque y distribución

1. **Generación.** Las herramientas extraen el ejecutable principal y el módulo comprimido `foresta.rel.szs`, lo descomprimen y enlazan para el análisis. Ghidra exporta instrucciones intermedias (*p-code*). El generador produce funciones Rust, una tabla de despacho y secciones de arranque. Se hace al preparar una compilación. Los fuentes manuales, las herramientas y las hojas de enlace se conservan en Git. [Receta por plataforma](compilar.md) · [Generador](../tools/gen_rust.py)
2. **Selección de disco.** El lanzador recibe una ruta, busca una imagen compatible o abre el selector. Comprueba el identificador, la revisión y la tabla de archivos antes de abrir la ventana. `--check-disc` permite aislar esta etapa cuando el juego no arranca. [Selección y validación](../rust/crates/ac-bevy/src/launch.rs) · [Lanzadores](../packaging/LEEME.md)
3. **Arranque.** `ac-recomp` instala la imagen inicial, prepara la memoria de arranque y asocia direcciones de función a código traducido o servicios del runtime. El juego carga recursos desde el disco durante la sesión. De ahí que la generación inicial y las lecturas durante una partida sean operaciones distintas. [Arranque y despacho](../rust/crates/ac-recomp/src/lib.rs) · [Acceso al medio](../rust/crates/gc-runtime/src/disc.rs)

## Qué mantiene vivo el mundo

| Sistema | Qué aporta a una partida | Dónde seguirlo |
|---|---|---|
| CPU y memoria | Los registros, las operaciones PowerPC y las instrucciones de pares de números conservan la representación que espera el juego. El contrato `Host` conecta el código traducido con lecturas, escrituras y servicios del PC. | [Contexto](../rust/crates/gc-core/src/lib.rs) · [Operaciones](../rust/crates/gc-core/src/ops.rs) · [Pares de flotantes](../rust/crates/gc-core/src/ps.rs) |
| Hilos y tiempo | El planificador elige qué hilo invitado puede ejecutar. Las alarmas e interrupciones despiertan al juego y al audio. El reloj de calendario alimenta la hora del pueblo. VSync controla la presentación de la ventana. | [Planificador](../rust/crates/gc-runtime/src/sched.rs) · [Servicios HLE](../rust/crates/gc-runtime/src/hle.rs) |
| Dispositivos | El runtime responde a lecturas y escrituras de registros. Simula, entre otros, vídeo, transferencias de memoria, audio y acceso al disco. HLE significa implementar en el anfitrión un servicio que antes ofrecía el SDK de consola. | [Hardware y DMA](../rust/crates/gc-runtime/src/hw.rs) · [Servicios sustituidos](../sheets/hle.csv) |
| Campo, cámara y acres | Un acre es una celda del mapa exterior. El juego carga vecinas en un conjunto limitado de ranuras. Wide FOV y el zoom modifican la proyección. Smooth acres adelanta solicitudes y suaviza el ajuste de cámara. Una vista amplia puede descubrir un borde que aún carece de contenido cargado. | [Adaptadores de campo](../rust/crates/gc-runtime/src/view_options.rs) · [Traza de acres](../rust/crates/gc-runtime/src/acre_trace.rs) |
| Actores y colisiones | El invitado crea y actualiza residente, vecinos y objetos de escena. La acción de la pala, la red o la caña depende del actor y su animación. Un nuevo jugador requiere posición, colisión, herramientas y propietario de la entrada. | [Actores](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_actor.c) · [Jugador](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_player.c) |
| Vida del pueblo | El reloj alimenta eventos y horarios. Tienda, correo, casa, vecinos y clima tienen reglas propias en el invitado. Una visita debe observar los mismos cambios de stock, terreno y hora que el anfitrión. | [Mapa de fuentes de gameplay](https://github.com/ACreTeam/ac-decomp/tree/master/src/game) · [Estado que compartiría el host](estado-host-autoritativo.md) |
| Diálogos e interfaz | El juego decide qué conversación o inventario está activo y dibuja la interfaz en GX. El menú de ajustes del PC se dibuja encima. Para dos residentes hay que decidir quién responde a cada conversación y qué pausa a ambos. | [Mensajes del invitado](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_msg.c) · [Menú del PC](../rust/crates/ac-bevy/src/settings.rs) |

## Cómo se dibuja una escena y dónde entran las texturas HD

```mermaid
flowchart LR
  W[Actores y acres activos] --> K[Cámara y selección de objetos]
  K --> G[Órdenes gráficas GX]
  G --> F[Frame con lotes y copias]
  F --> E[EFB de color y profundidad]
  E --> R[Textura de un efecto]
  R --> E
  E --> X[XFB listo para presentar]
  X --> P[Encuadre y salida a ventana]
  T[Textura de material] --> E
```

El decodificador GX transforma vértices y agrupa dibujos con su material y estado. El renderer reproduce los lotes en el orden recibido. **EFB** es la superficie de trabajo de la consola. Un reflejo o un desenfoque puede copiar parte de esa superficie y leerla en el dibujo siguiente. **XFB** es la imagen de presentación. El sombreado TEV combina colores y texturas. La interfaz ortográfica, los fundidos de pantalla completa y la perspectiva del mundo necesitan tratamientos distintos con una ventana ancha. [Decodificador](../rust/crates/gc-runtime/src/gx.rs) · [Reproducción y copias](../rust/crates/ac-bevy/src/gxrender.rs) · [Shader de materiales](../rust/crates/ac-bevy/src/gx_efb.wgsl)

**Hay dos controles de calidad diferentes.** Elevar la resolución interna mejora el muestreo de los bordes al dibujar. Un pack HD aporta detalle nuevo en una superficie, como las letras del cartel de la tienda. En esta base la ruta de materiales sube el RGBA decodificado del disco. La línea HD del árbol principal trabaja con ACHD V25 y nombres de Dolphin. La integración propuesta busca el reemplazo usando tamaño, formato, contenido y paleta cuando corresponda. Una ausencia permite volver al material original. Las copias del EFB deben seguir siendo dinámicas. [Diseño del pack en esta base](../textures/packs/4k/README.md) · [Nombres y huellas en Dolphin](https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoCommon/TextureInfo.cpp)

**Vídeo y dibujo auxiliar.** El decodificador THP transforma los cuadros de vídeo en planos de imagen que GX puede consumir. Las rutinas nativas de matrices aceleran operaciones frecuentes de cámara y actores. Los minijuegos NES utilizan también el camino de GX, incluidas líneas y texturas indirectas. Cambiar ese recorrido para el pueblo puede afectar la presentación de los minijuegos. [Vídeo THP](../rust/crates/gc-runtime/src/thp.rs) · [Matrices](../rust/crates/gc-runtime/src/psmtx.rs) · [Detalles de NES](upstream.md#controls-settings-rendering)

## Qué se oye al caminar

```mermaid
flowchart LR
  H[Hora y lugar] --> M[Música del juego]
  P[Animación y suelo] --> S[Efecto de pisada]
  M --> J[Motor de audio invitado]
  S --> J
  J --> D[Voces DSP compatibles]
  D --> A[Mezcla del juego]
  J --> A
  A --> I[DMA de audio y cola PCM]
  I --> C[CPAL, volumen y remuestreo]
  C --> O[Altavoces o auriculares]
```

La hora puede cambiar la música sin que el jugador pulse nada. Una pisada nace de una acción de gameplay. Ambos caminos terminan en muestras estéreo. El runtime procesa las voces compatibles del DSP y entrega la salida de la interfaz de audio a una cola. El dispositivo del PC consume esa cola a su frecuencia. La cola absorbe variaciones de tiempo, pero también añade latencia. Una prueba audible debe distinguir inicio tardío de la pisada, saturación de la mezcla y silencio por falta de muestras. La base conserva limitaciones en reverberación y filtros. Dos vistas deben compartir los eventos musicales y la salida de audio. [Procesamiento DSP](../rust/crates/gc-runtime/src/dsp.rs) · [Cola PCM](../rust/crates/gc-runtime/src/audio.rs) · [Salida de escritorio](../rust/crates/ac-bevy/src/main.rs)

## De una pulsación al guardado

```mermaid
sequenceDiagram
  actor Persona
  participant PC as Entrada del PC
  participant Pad as Puerto virtual
  participant J as Juego invitado
  participant T as Tarjeta A
  Persona->>PC: Pulsa el botón de acción
  PC->>Pad: Actualiza estado y cambio de botón
  J->>Pad: Lee los puertos con PADRead
  J->>J: Comprueba alcance y cambia inventario o terreno
  Note over J,T: Al guardar el pueblo
  J->>T: Solicita operaciones CARD
  T->>T: Persiste entradas y checksum en slotA.bin
```

**Entrada y opciones.** El teclado, ratón y los mandos se asignan a puertos virtuales. El primer puerto usa la combinación automática por defecto. El resto se puede asignar en `settings.json`. El número de mando corresponde al orden de conexión de esa sesión. F2 configura los botones en `controls.json`. P controla imagen y sonido. Un puerto reservado para red tiene una vía de inyección, pero en la base falta el transporte que le entregaría los comandos. [Asignación por puerto](input-slots.md) · [Controles](../rust/crates/ac-bevy/src/input.rs) · [Estados PAD](../rust/crates/gc-runtime/src/pad.rs)

**Guardado.** El invitado decide qué datos del pueblo escribir. El runtime le ofrece una tarjeta A de 59 bloques y mantiene la B ausente. El archivo `slotA.bin` usa el formato interno ACRECARD v3, admite lectura de v1/v2 y comprueba un CRC ante corrupción accidental. La copia válida del paquete anterior se puede migrar al perfil. Una tarjeta inválida se conserva y bloquea la escritura automática. Para probar la persistencia del mundo hay que reiniciar, cargar y observar el objeto o el cambio de terreno. Un ensayo de serialización solo acredita el contenedor. [Tarjeta y rutas](guardado-gci-estado.md) · [Implementación](../rust/crates/gc-runtime/src/memcard.rs)

## Cómo investigar un síntoma

| Observación | Primera comprobación | Qué permite distinguir |
|---|---|---|
| La ventana no abre | Ejecutar `--check-disc` con la ruta explícita. | Selección o formato de la imagen frente a un fallo posterior de arranque. |
| Un árbol desaparece al cruzar un acre | Repetir el cruce con Fit 4:3 y Wide, registrar zoom y activar `AC_ACRE_TRACE=1`. | Carga del acre, descarte del actor o cambio de encuadre. |
| El juego avanza pero el audio cruje | Revisar actividad DMA/DSP y ocupación de cola mientras se repite el sonido. | Producción irregular del invitado o consumo irregular del dispositivo. |
| La ventana repite imágenes | Comparar cuadros GX con cuadros del anfitrión mediante F1 y la sonda de rendimiento. | Lógica del juego, decodificación o presentación lenta. |
| Un segundo mando responde pero no mueve a nadie | Comprobar primero el puerto y luego la asociación a un actor. | Dispositivo mal asignado o función de gameplay pendiente. |

El preflight arranca sin ventana y registra progreso. F1 muestra contadores, `ac_trace.log` registra actividad y `ac_probe.txt` ayuda a localizar pausas. La prueba de preflight y una sesión real en el pueblo responden preguntas distintas. [Preflight](../rust/crates/ac-recomp/src/bin/preflight.rs) · [Sonda de rendimiento](../rust/crates/gc-runtime/src/probe.rs) · [Diagnóstico](../rust/crates/gc-runtime/src/diag.rs) · [Perfil por hilo](../rust/crates/gc-runtime/src/hostprof.rs)
