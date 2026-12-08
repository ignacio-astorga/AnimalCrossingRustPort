# Port de Animal Crossing para PC (Rust)

[English](README.md) · [Español](README.es.md) · [简体中文](README.zh-CN.md) · [Русский](README.ru.md)

Port experimental y solo de código fuente de **Animal Crossing para GameCube (EE. UU., GAFE01, revisión 0)**. Recompila estáticamente el código PowerPC a Rust y usa Bevy para la presentación en PC. Es un proyecto comunitario no oficial, sin afiliación con Nintendo.

> Debes aportar tu propia imagen de disco compatible obtenida legalmente. Este repositorio y su ZIP no incluyen el juego, datos extraídos, partidas guardadas ni ejecutables compilados.

## Estado

El fork sigue siendo experimental. Se han ampliado el menú de ajustes, la entrada de escritorio, las opciones gráficas y algunas partes del runtime; aún no se ha verificado la equivalencia visual ni el comportamiento completo del juego.

| Función | Estado |
|---|---|
| Menú verde bosque, ajustes persistentes y navegación con teclado/mando/ratón | Implementado; consulta la [guía de ajustes](docs/settings.md) |
| Encuadre panorámico, zoom de cámara, resolución interna y límites de presentación | Implementados; la validación visual queda pendiente |
| Texto de diálogo siempre rápido | Implementado como opción; desactivado por defecto |
| Reemplazo de texturas HD | Admite packs DDS de Dolphin compatibles con GAFE01 vanilla |
| Pantalla dividida local | Vista experimental de dos paneles sobre una sesión; no existe un segundo residente jugable |
| Juego online / servidor dedicado | No está integrado al juego; el protocolo y la simulación localhost son prototipos |
| Acres sin barrera, ratón completo dentro del juego, chat y selector de pueblos | Planificados o diferidos |

El pase GX personalizado muestra un panel observador en vez de una segunda cámara/residente independiente. Consulta el [estado de pantalla dividida](docs/prototipo-pantalla-dividida.md). El [protocolo](docs/multiplayer-protocol.md) y el [diseño de red](docs/multiplayer-networking.md) no constituyen un modo online jugable.

## Compilar desde el código fuente

El clon limpio no incluye los crates ni los archivos generados para la recompilación. El proceso extrae y analiza tu propio disco, genera localmente los crates Rust y los manifiestos y después compila el port. Sigue la [guía de compilación](docs/compilar.md).

El flujo documentado requiere Python 3, Rust mediante rustup, JDK 21, Ghidra 12.1.4 con la extensión GameCube Loader y dependencias de compilación de tu sistema. Después de extraer y generar los archivos:

```sh
cd rust
cargo build --locked -p ac-bevy
```

Ejecuta el `ac-bevy` generado indicando la ruta a tu imagen compatible. El lanzador también puede buscar el disco o abrir un selector. No publiques una imagen del juego en el repositorio ni en un archivo de Release.

## Qué incluye el paquete público

El paquete listo para GitHub contiene código del runtime, herramientas de compilación, metadatos seleccionados, documentación y el lockfile de Cargo. Excluye ejecutables, carpetas `target/` y `dist/`, imágenes de disco, datos de juego extraídos o generados, partidas guardadas, ajustes personales y logs. Los artefactos generados deben crearse desde el disco propio, según la guía.

## Documentación

- [Compilación](docs/compilar.md)
- [Ajustes y controles](docs/settings.md)
- [Prototipo y límites de pantalla dividida](docs/prototipo-pantalla-dividida.md)
- [Análisis de acres sin barrera](docs/borderless-acres-portability.md)
- [Protocolo multijugador](docs/multiplayer-protocol.md) y [diseño de red](docs/multiplayer-networking.md)
- [Packs de texturas compatibles con Dolphin](textures/packs/4k/README.md)
- [Proyecto upstream](docs/upstream.md)

## Licencia y atribución

Este fork conserva la licencia **GNU GPL v2** del proyecto upstream; consulta [LICENSE](LICENSE). Los créditos del port original y del equipo de decompilación están en el [proyecto upstream](https://github.com/LeftInWalmart/AnimalCrossingRustPort). Animal Crossing y sus recursos pertenecen a Nintendo; no se incluyen aquí.
