# Preparación para sincronización host-autoritativa

Este documento define límites de estado para una futura función multijugador. No implementa red, serialización de snapshots ni una sesión compartida.

## Estado que debe decidir el host

El host es la única autoridad para el estado persistente y las acciones del mundo:

- pueblo, acre activo y cambios de terreno;
- posición lógica, animación y estado de interacción de cada jugador;
- inventario, dinero, correo, regalos y progreso de residentes;
- NPC, fauna, eventos, tiendas y estado de edificios;
- operaciones de guardado y cambios de día/hora.

Los clientes envían comandos de entrada identificados por sesión, jugador y número de secuencia. El host valida y ejecuta los comandos, y distribuye resultados confirmados. Los clientes pueden predecir presentación local, pero corrigen la predicción con el estado autoritativo.

## Estado local de cada cliente

Estos datos no forman parte del snapshot del pueblo: cámara, modo de viewport, zoom, resolución, HUD, mezcla de audio local, asignación de teclado/mando y opciones gráficas. La posición visible de un jugador sí es autoritativa; la cámara que la muestra no.

## Formato futuro de snapshot

El snapshot se debe definir como un formato versionado, independiente del archivo de tarjeta virtual `ACRECARD`. Debe incluir, como mínimo:

1. versión de protocolo y versión de esquema de estado;
2. identificador de sesión/pueblo y tick autoritativo;
3. estado serializado del mundo y jugadores con orden estable;
4. checksum criptográfico o hash del snapshot completo para detectar corrupción y divergencia;
5. identificador de snapshot base si se transmiten deltas.

No serializar punteros, handles de render, estructuras `repr(C)` crudas ni padding. Codificar enteros con endianess definido, longitudes acotadas y listas ordenadas por identificador estable. La carga debe validar todo el snapshot en un objeto temporal y solo reemplazar el estado activo cuando la validación completa pasa.

## Determinismo y persistencia actual

La ranura local actual es una tarjeta emulada guardada como `ACRECARD` v3. El formato añade CRC-32/ISO-HDLC al archivo y sigue leyendo v1/v2; no es un GCI y no es todavía el protocolo de red. El cargador rechaza versiones desconocidas, truncamientos, datos por sobre la capacidad y checksum incorrecto. Una tarjeta existente inválida se conserva y bloquea escrituras automáticas; se informa la ruta y causa.

Para un futuro estado de sesión se podrá incluir un descriptor con versión de tarjeta, checksum verificado y el identificador/nombre del archivo de guardado cargado. El indicador `mounted` es estado efímero del dispositivo emulado: se restablece al iniciar y no se serializa ni replica. El host debe compartir el estado lógico del pueblo/jugador resultante del save, no el ciclo local de mount/unmount ni un índice físico de archivo. `CARD_RESULT_NOFILE` durante el barrido de directorio describe una entrada vacía; no significa que el medio se haya desmontado.

En la secuencia del juego, `mCD_check_card_common` llama a `CARDProbeEx` antes de montar y `mCD_check_card` reintenta `CARD_RESULT_BUSY` hasta 500 veces con pausas de 1 ms. El HLE presenta la ranura A (canal 0) y deja la ranura B (canal 1) ausente; por eso un `CARDProbeEx -> -3` solo se interpreta junto con su canal. La corrección también hace que `CARDGetStatus` requiera la tarjeta montada; un `-4` mientras está montada sigue siendo únicamente una entrada vacía. Los logs del HLE incluyen canal, índice y transiciones para distinguir estos casos.

El checksum de tarjeta solo verifica corrupción accidental. Para un protocolo host-autoritativo, el host debe validar comandos y permisos; un CRC o hash por sí solo no autentica a clientes ni evita trampas.

## Camino de implementación futuro

1. Extraer tipos de dominio serializables sin acoplarlos a `Machine`, Bevy o la RAM de emulación.
2. Definir versión, límites máximos, orden estable e identificadores de entidades.
3. Implementar pruebas de encode/decode byte-estable, snapshots inválidos, migración de esquema e idempotencia de aplicación.
4. Añadir autoridad de host y secuencias de comandos; después, transporte y reconciliación.
5. Probar carga de snapshot en instancia limpia y comparar hash del estado lógico, excluyendo presentación local.
