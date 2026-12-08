# Red, sesiones y operación (propuesta)

## Estado actual

El crate `net/` contiene un TCP no bloqueante limitado a loopback, y una simulación sintética de host y dos clientes. No está integrado con el bucle, `PlayerSlot`, el estado del pueblo ni el guardado. No abrir puertos ni usarlo para jugar por Internet. El servicio dedicado, P2P, relay, cuentas e interoperabilidad de versión están pendientes.

## LAN y conexiones futuras

La siguiente etapa de prototipo debe mantener `Transport` intercambiable. Empezar en loopback y LAN con diagnóstico de versión, timeouts, límites y backpressure; no habilitar bind externo hasta que exista autenticación de peers, cifrado, política de actualización y manejo de abuso. Para Internet evaluar primero transporte cifrado y relay mantenido, y documentar qué dirección ve cada participante. No confiar en una dirección o código corto como autenticación.

La opción de ticket aleatorio de 8 caracteres y los puertos UDP 19520–19523/NAT-PMP/UPnP aparecen en las ideas aportadas para Vita, pero no quedaron confirmados en el código/documentación local inspeccionados. El PC multiplayer local documenta puerto UDP por defecto 7777 y host/dedicado; no usa los números anteriores. No adoptar ninguno de esos valores por compatibilidad hasta revisar implementación, espacio de colisiones, autenticación, expiración y amenaza de enumeración. Preferir una invitación de alta entropía, de un solo uso y vencimiento breve, transportada por un canal autenticado.

UPnP/NAT-PMP deben ser opt-in, indicar al usuario qué puerto se solicita y retirarlo al cerrar. La alternativa preferida para un primer producto público es un relay/servidor controlado por el proyecto, con política de privacidad, límites de tráfico y autenticación. No hay implementación en este fork.

## Chat y persistencia

El chat se difiere hasta sesiones reales: límite UTF-8 de 32 caracteres, control de caracteres, rate limit por identidad, escape de UI y moderación del anfitrión. No retransmitir texto sin validar. El texto de burbuja y el formato de Vita son una referencia conceptual; no se han integrado.

Para saves, el host conserva autoridad y los clientes jamás escriben directamente el save del host. Las sesiones tempranas no deben persistir acciones online. Una futura transacción persistente requerirá idempotency key, journal/checkpoint, confirmación durable y recuperación tras interrupción. El servidor dedicado necesita un directorio propio y respaldo; esto es un diseño, no código operativo.

## Paridad observada en los proyectos hermanos

La tabla separa capacidad anunciada en el repo hermano de estado del fork; una entrada en README no demuestra compatibilidad del juego con esta recompilación.

| Función | Evidencia del proyecto hermano | Estado del fork y recomendación |
|---|---|---|
| Ratón completo | Nookery README anuncia caminar, inventario y overlays con ratón. | Ratón disponible en la UI nueva; juego tiene entrada de puntero/virtual stick, pero no está acreditado el inventario/overlay completo. Diferir integración de juego y validarla por separado. |
| Tema día/noche | No confirmado en el README del hermano consultado. | Menú PreLaunch puede variar por hora local; si se implementa, solo presentación, no cambia reloj del juego. |
| Rebind / hot-plug | Nookery README anuncia remapeo de botones y deadzones; su UI de controles implementa configuración. | El fork tiene bindings y detección de mandos; UI de edición/hot-plug todavía debe verificarse contra comportamiento completo. |
| Always fast text | Nookery anuncia fast text entre sus opciones QoL, pero el README no confirma el modo “always”. | No asumir compatibilidad semántica; dejar diferido hasta localizar hook concreto de diálogo y probar juego. |
| Borderless acres | Nookery lo anuncia como característica. | Fork tiene “smooth acres”/experimentos de instrumentación; no afirmar que elimine barrera de acres. Requiere port específico de streaming y fidelidad. |
| Tamaño de ventana automático | No encontrado en la lista de funciones del README inspeccionado. | Opción automática depende de métricas del monitor y debe seguir la reversión de 15 s existente. No atribuir al hermano sin evidencia. |
| FPS | Nookery anuncia framerate desbloqueado; no se verificó límite de 240/960. | Fork limita presentación en lista discreta; ampliar valores es configurable pero capacidad de sostenerlos depende del equipo y el runtime. |
| Host/cliente y dedicado | ACGC-PC-Multiplayer README documenta `--host`, `--connect`, `--dedicated`, UDP 7777 y features sincronizadas. | Fork `net/` es fixture de localhost, no está integrado al juego ni es dedicated. Mantener online deshabilitado/Planificado. |
| Chat | PC multiplayer anuncia chat; no es prueba de que el límite Vita de 32 caracteres aplique. | Diferido; política de longitud/rate limit se debe definir al integrar.
| Town picker | Nookery README confirma varios pueblos en Card B y selección para visitar. | No implementado; requiere Card B/UI/importación compatible. Diferir.
| Split screen | Nookery no lo anuncia. Vita soporta varios jugadores en hardware local/red, pero su modelo de cámara no se traslada automáticamente al replay GX. | La vista experimental requiere dos pass/vistas independientes; una segunda cámara Bevy por sí sola no crea segundo residente ni cámara de juego independiente. No presentar como online ni como segundo jugador jugable.

## Referencias de inspección local

- Nookery: `README.md` (características, datos Card A/B), `pc/src/ui/settings.cpp`, `pc/src/acgc_settings.cpp`.
- ACGC-PC-Multiplayer, rama `multiplayer`: `README.md` (UDP 7777, host/cliente/dedicado, saves y cautela beta), `pc/src/pc_settings.c` y `pc/src/pc_settings_menu.c`.
- ACGC-Vita-Port: el código local no confirmó ticket/puerto/chat en README, por lo que esas cifras no se presentan como implementadas.
- Fork: `net/src/transport.rs`, `net/src/fixture.rs`, `net/src/input_packet.rs`, `net/tests/localhost.rs`.

Las referencias se inspeccionaron para entender funciones y límites. No se copió código de estos repositorios.
