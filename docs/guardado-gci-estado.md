# Estado de importación GCI y prueba de guardado

El runtime Rust actual no importa archivos `.gci`. Su tarjeta virtual de la ranura A se persiste como `memcard/slotA.bin`, con cabecera `ACRECARD` y versión 3, que añade CRC-32/ISO-HDLC; también lee tarjetas internas v1 y v2 y las actualiza a v3 al guardar. La ruta predeterminada está dentro del perfil de datos del usuario (Linux: `$XDG_DATA_HOME/AnimalCrossingRustPort/` o `~/.local/share/AnimalCrossingRustPort/`; Windows: `%LOCALAPPDATA%\AnimalCrossingRustPort\`). Al iniciar, migra copiando una tarjeta válida de la carpeta del paquete si todavía no existe una en el perfil. `AC_MEMCARD` reemplaza esta ruta. La ranura B se anuncia como vacía. Un archivo inválido se rechaza con causa explícita y se conserva; se bloquean las escrituras automáticas para no reemplazarlo con una tarjeta vacía. Copiar un `.gci` a `slotA.bin` no lo convierte: el cargador rechaza la cabecera y no modifica el archivo.

La referencia C de Multiplayer usa `save/card_a/DobutsunomoriP_MURA.gci` para el pueblo principal y `save/card_b/` para visitas; el servidor dedicado mantiene sus saves en `servers/`. Nookery documenta `save/card_a/` y `save/card_b/` con GCI exportados desde Dolphin. Estas rutas y formatos no son los de este port Rust.

## Procedimiento para un GCI propio, cuando exista importador verificado

1. Exportar el GCI desde Dolphin y conservar el original sin modificaciones.
2. Confirmar que pertenece a GAFE01 Rev 0, que mide lo esperado y que pasan los checksums internos y de directorio.
3. Ejecutar el futuro importador sobre una copia, nunca sobre el archivo original. Debe convertir la cabecera de directorio y los bloques de datos a entradas de `ACRECARD`, preservando bytes de contenido y metadatos salvo transformaciones documentadas.
4. Cargar la tarjeta convertida en una instancia de prueba sin ventana, guardar sin entradas de jugador, reiniciar el runtime en otro proceso y comparar el estado completo byte a byte, separando únicamente campos de tiempo identificados por estructura y offset.
5. Solo después de que el round-trip pase, colocar la tarjeta convertida en la ruta de perfil indicada arriba o fijar `AC_MEMCARD` a la ruta comprobada.

**No importes aún tu GCI en este fork.** Falta implementar y probar la conversión; no hay evidencia de compatibilidad directa. El juego no debe abrirse como sustituto de la prueba de código.
