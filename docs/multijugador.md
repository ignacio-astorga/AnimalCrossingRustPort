# Diseño técnico del multijugador

## Experiencia de juego

| Modo | Flujo del jugador | Límite propuesto |
|---|---|---|
| Cooperativo en el mismo PC | Desde el pueblo, el anfitrión selecciona **Añadir jugador local**. El invitado pulsa Start en un segundo mando, elige nombre y aparece junto al anfitrión. Al inicio comparten cámara y pueden caminar en el mismo mapa. | Dos personas, una economía y un reloj. Bloquear los cambios de mapa hasta acordar una transición común. |
| Pantalla dividida | El mismo segundo jugador puede usar una cámara y un HUD propios. Usar paneles verticales en monitores anchos y horizontales cuando cada panel gane superficie útil. Cada cámara sigue a su jugador. | Primero dos cámaras en el mismo mapa. Viajes simultáneos a escenas diferentes requieren desacoplar los recursos de escena y la carga de mapas. |
| Cooperativo P2P | **Abrir mi pueblo** inicia una sala privada. El invitado selecciona **Unirme**, usa una invitación de corta duración y espera la aceptación. Cada PC muestra una vista propia. Tras una desconexión corta, el huésped puede reconectar al mismo jugador. | Anfitrión autoritativo y hasta dos invitados en el MVP. Las visitas terminan si el anfitrión cierra la sala. |
| Plaza o pueblos persistentes | Un directorio cuenta con salas y perfiles para reencontrar a otros jugadores. Para una plaza compartida con progreso persistente, conectar a un servicio autoritativo. | Proyecto posterior. Directorio y persistencia requieren disponibilidad, moderación, cuentas y reglas de privacidad. |

En una visita, recoger, plantar, intercambiar y abrir puertas son acciones confirmadas por el anfitrión. Los invitados tienen inventario y transacciones de la sesión. Exportar objetos a su partida local se habilita cuando exista un protocolo de commits durables y deduplicación. El modo individual sigue siendo la entrada por defecto.

## Punto de partida del fork

- `gc-runtime/src/lib.rs` mantiene una `Machine` global. El planificador, las colas GX y diversos servicios dependen del proceso y comparten estado. Una segunda instancia de `Machine` en el mismo proceso requiere resolver esa propiedad primero.
- `gc-runtime/src/pad.rs` y el HLE de `PADRead` aportan puertos de mando. El invitado original usa una entrada de jugador, cámara y estado de escena activos. Conectar un puerto adicional es insuficiente para crear un segundo aldeano.
- El renderer consume un XFB ya producido por la cámara del invitado. Dos paneles que dupliquen esa imagen no constituyen dos cámaras. Una vista independiente exige generar un segundo pase con visibilidad, matrices, HUD y buffers separados.
- La evidencia A04b disponible cubre un piloto del arranque. Antes de intervenir actores, escenas o guardado, registrar en el fork la referencia del pueblo y de una carga posterior al guardado. La corrección de exclusividad de RAM CPU/GX y la propiedad explícita de los servicios son prerrequisitos para exponer el mundo a sesiones remotas.

## Simulación y cámaras

1. Localizar las fronteras del tick, actualización de actor, creación/destrucción, cámara, mapa, inventario y tarjeta. Registrar los símbolos y las ubicaciones dependientes de `GAFE01` revisión `0` en una tabla versionada. Mantener las integraciones en módulos propios de Rust y regenerar el código invitado con el flujo existente.
2. Prototipar dos entradas locales con identidades estables. Crear un actor invitado controlable con posición, animación y colisión. El anfitrión arbitra acciones simultáneas y rutas de diálogo. La cámara compartida valida el segundo actor sin acoplarlo todavía a un segundo XFB.
3. Separar avance de la simulación y producción de vistas. Un paso de simulación actualiza los actores una vez. Cada cámara dibuja desde ese resultado y tiene su viewport, HUD, profundidad y objetos visibles. Conservar las copias EFB por vista. Limitar el detalle o la escala interna por panel cuando el presupuesto de GPU lo requiera. No duplicar audio 3D por defecto. Mezclar música y efectos comunes una vez y tomar una posición de escucha definida para el juego local.
4. Diseñar el campo visual ancho como una capacidad de cámara separada. Revisar culling por pantalla, mapas, zonas ocultas, HUD 4:3, diálogos y cinemáticas. Habilitarlo por escena validada. Mantener el encuadre original en escenas cuyo contenido no pueda ampliarse con fidelidad.

## Protocolo P2P

Usar una sola simulación autoritativa por pueblo. Un invitado transmite intenciones y reproduce estado semántico de actores y eventos. Evitar lockstep con dos binarios completos hasta poder demostrar determinismo del reloj, HLE, RNG, threads y orden de guardado. Evitar streaming como modo final, aunque una transmisión temporal de una cámara puede servir para validar la experiencia de invitación.

| Mensaje | Contenido y reglas |
|---|---|
| `Join` / `Accept` | Versión de protocolo, revisión del juego, compatibilidad del adaptador y token de invitación de un solo uso. Aceptación explícita del anfitrión. El canal se autentica antes de enviar estado de partida. |
| `Input` | Id de jugador asignado por el host, secuencia, tick de destino y controles normalizados. El anfitrión descarta duplicados o entradas fuera de ventana y aplica límites por jugador. |
| `Snapshot` | Tick, mapa, versión del estado y entidades con identificadores de sesión. Instantánea completa al entrar o resincro y deltas posteriores. El invitado interpola movimiento entre snapshots. Ajustar predicción local solo para movimiento reversible. |
| `Action` / `ActionResult` | Idempotency key, acción tipada y resultado del anfitrión. Transferencias, transiciones y objetos usan un canal fiable y ordenado. Un resultado repetido no duplica objetos. |
| `Leave` / `Resume` | Reconexión con credencial breve, confirmación del último tick e instantánea completa si falta historial. Al cerrar la sala, confirmar qué operaciones quedaron persistidas. |

Primera prueba en LAN o conexión directa por invitación. Para Internet, evaluar un transporte con canales autenticados y señalización separada, por ejemplo WebRTC DataChannel. ICE negocia rutas directas mediante STUN y puede recurrir a TURN cuando falla la conexión directa. El servicio de señalización intercambia candidatos y tokens, y el relay transporta tráfico cifrado cuando se usa. Las conexiones directas revelan direcciones IP al par. Ofrecer relay obligatorio para salas públicas. [ICE](https://www.rfc-editor.org/rfc/rfc8445.html) · [TURN](https://www.rfc-editor.org/rfc/rfc8656.html) · [Transportes WebRTC](https://www.rfc-editor.org/rfc/rfc8835.html)

Definir tamaños máximos por mensaje y por snapshot, ventanas acotadas, presupuesto por sala y tiempo de espera de handshake. Validar secuencias, coordenadas, permisos e inventario antes de ejecutar las acciones. El protocolo intercambia estados tipados y eventos. La imagen del disco, archivos de guardado completos, claves de sesión y memoria cruda quedan fuera del protocolo. Desactivar conexiones y servicios en el modo individual.

## MVP en Rust con host y dos clientes

La rama `feature/multiplayer` contiene `net/`, un crate independiente que ejecuta un host autoritativo y dos clientes TCP en localhost sobre un pueblo sintético. Se puede probar con `cargo test --locked --manifest-path net/Cargo.toml` desde esa rama. El protocolo del prototipo usa instantáneas completas y mensajes de hasta 4 KiB. La integración con el pueblo real sigue condicionada a validar las texturas HD y requiere implementar los adaptadores de la tabla siguiente. El MVP del juego cubre movimiento de jugadores, hora, clima, stock de tienda y recoger o dejar objetos en un mismo pueblo. Pantalla dividida, rutinas completas de aldeanos, correo, comercio en Able Sisters, PvP y mejoras de casa quedan fuera del MVP de red.

### Protocolo y transporte propuestos

```rust
enum NetMessage {
    PlayerJoin { protocol: u16, game_revision: GameRevision, invite: Invite },
    PlayerAccepted { player: PlayerId, session: SessionId },
    PlayerMove { sequence: u64, axes: [i8; 2], buttons: u16 },
    PlayerAction { action_id: u64, action: PlayerAction },
    ActionResult { action_id: u64, result: ActionOutcome },
    WorldSnapshot(SnapshotChunk),
    WorldStateDelta { base_tick: u64, tick: u64, changes: WorldChanges },
    PlayerLeft { player: PlayerId },
}

enum PlayerAction {
    PickUp { tile: FieldTile },
    Drop { inventory_slot: u8, tile: FieldTile },
}

trait Transport {
    fn poll(&mut self) -> Result<Option<TransportEvent>, TransportError>;
    fn try_send(&mut self, peer: PeerId, frame: &[u8]) -> Result<(), TransportError>;
    fn disconnect(&mut self, peer: PeerId);
}
```

`TransportEvent` distingue conexión, mensaje y desconexión. `TcpTransport` usa tareas de E/S con colas acotadas y un prefijo de longitud explícito. El decodificador propuesto usa `serde` y `postcard` con límites de colección durante la decodificación. Para la prueba inicial se propone un máximo de 64 KiB por mensaje y 1 MiB por instantánea reensamblada, dos invitados por sala y 5 s para completar el saludo. Rechaza tamaños superiores antes de reservar memoria. Las colas llenas aplican control de flujo o desconectan al cliente lento. El hilo de red entrega mensajes tipados y el hilo invitado aplica los cambios en su propio tick.

La conexión determina la identidad del jugador. `PlayerMove` envía ejes y botones. El host calcula posición y colisiones, valida fase de escena e inventario, y confirma acciones con un `action_id` idempotente. Dos solicitudes de recoger la misma casilla solo pueden producir un ganador. El host toma un estado consistente al terminar el paso de simulación y lo publica a 20 Hz. El cliente interpola entre dos instantáneas confirmadas y retiene la última pose si se queda sin muestras. El MVP prescinde de predicción y rollback. Una entrada vencida se vuelve neutra. Al desconectar se retira la presencia del jugador y se informa a los demás. La reconexión recibe una instantánea completa, que el cliente aplica tras validar todos sus fragmentos.

### Puntos de integración comprobados en código

| Área | Punto actual y trabajo pendiente |
|---|---|
| Tick | `rust/crates/ac-recomp/src/lib.rs` registra los hooks HLE y ejecuta el juego. En `ac-decomp/src/game/m_play.c`, `play_main` invoca `Game_play_move` antes de `Game_play_draw`. El adaptador debe resolver los símbolos para `GAFE01` revisión 0, consumir intenciones antes del paso de simulación y publicar datos propios después. |
| Jugadores | `rust/crates/gc-runtime/src/pad.rs` ya ofrece `PadShared::set_remote` y `PADRead` publica cuatro puertos. `ac-decomp/src/game/m_player_lib.c` obtiene el primer actor en `get_player_actor_withoutCheck` y `m_actor.c` crea un jugador en la escena. El MVP necesita actores de visita aparte, simulación de movimiento y colisión en el host y una réplica visual por visitante. |
| Hora y clima | `ac-decomp/src/game/m_time.c::mTM_time` actualiza `Common_Get(time.rtc_time)`. `m_kankyo.c` y `m_kankyo_weather.c_inc` mantienen el clima observable consultado vía `mEnv_NowWeather`. El cliente necesita aplicar ambos valores a sus consumidores en el punto de actualización, con las decisiones locales de reloj y clima suspendidas durante la visita. |
| Stock y objetos | `ac-decomp/src/game/m_shop.c` maneja el stock y su presentación. Verificar la generación, `mSP_ShopSaleReport` y `mSP_SetGoods2ReservedPoint`. Para objetos, `mFI_BkNumtoUtFGTop` permite observar las celdas y `mFI_UtNumtoFGSet_common` es un punto de escritura. La acción debe validar alcance, inventario y ocupación, aplicar el cambio confirmado en el hilo del juego y actualizar las listas que lo dibujan. |
| Guardado | `rust/crates/gc-runtime/src/memcard.rs` acepta `AC_MEMCARD`. Las primeras sesiones se ejecutarán con una copia explícita por proceso, sin migración automática ni cambios a la lógica vanilla. Los cambios de visitantes se mantienen en la sesión. Cada prueba comprobará el SHA-256 del guardado original antes y después. |

La rama `multiplayer` de ACGC-PC-Multiplayer separa la réplica de jugadores en `pc_remote_player.c`, la resolución de acciones en `pc_net_game.c` y los servicios del dedicado en `pc_dedicated.c`. `pcnetgame_handle_host_move` retransmite posiciones del cliente, así que el port Rust debe aportar su propio paso autoritativo a partir de ejes y botones. [Revisión consultada](https://github.com/vsimochi/ACGC-PC-Multiplayer/tree/e44f2e04ab931f480f9e124fdbf234a825b670b9/pc/src)

`--host` y `--dedicated` deben usar el mismo motor autoritativo. El dedicado reutilizará la ruta sin ventana de `rust/crates/ac-recomp/src/bin/preflight.rs` como referencia de arranque y requerirá un modo de entrada al pueblo sin jugador local, además de su propia tarjeta en `servers/<id>/` y un cierre controlado. El despliegue dedicado puede usar el mismo transporte TCP para LAN bajo otra configuración. La opción de relay se deja para pruebas de conectividad. La documentación de Purr describe un componente de Unity y un relay compartido para desarrollo. Falta confirmar una integración Rust compatible. [Purr Transport](https://purrnet.dev/docs/systems-and-modules/transports/purr-transport)

### Prueba de integración prevista

En CI, iniciar un host en `127.0.0.1:0` y dos clientes. Con relojes y fixture controlados, enviar ejes desde A y comprobar que host y B reciben la misma posición confirmada. Recoger un objeto desde A, verificar su ausencia en ambos clientes y comprobar que repetir la acción conserva un único objeto en el inventario del ganador. Confirmar igualdad de hora, clima y stock. Cerrar A, esperar `PlayerLeft`, verificar que B sigue recibiendo actualizaciones y reconectar A con una instantánea completa. La prueba de protocolo puede usar un estado sintético. La aceptación del MVP requiere repetir la secuencia con el adaptador del invitado y verificar actores y celdas del pueblo real mediante observación sin ventana.

## Guardado, reconexión y operación

- El anfitrión usa una copia de trabajo del pueblo y conserva una copia previa a la sesión. Guardar solo en fronteras documentadas y guardar las transacciones del cooperativo en un diario separado con identificador estable. Si falla la escritura, informar el error y mantener el resultado pendiente hasta resolverlo.
- Primera entrega sin migración de anfitrión. Un cierre inesperado conserva el último checkpoint válido del host. Reconectar al mismo host restaura identidad, posición y estado de sesión. Para exportar inventario, exigir confirmación durable de origen y destino y reintentos idempotentes.
- Un modo de plaza persistente añade un servicio con autoridad, aislamiento de partidas, copias de respaldo y herramientas de moderación. Evitar transferir autoridad sobre el progreso a un cliente público. Mantener como opción la visita privada mediante invitación.

## Secuencia de entrega y pruebas

| Hito | Entregable y condición de avance |
|---|---|
| M0. Instrumentación | Documento de símbolos, fixtures de pueblo, recorrido A04b con guardado y recarga, y propiedad verificada del estado compartido antes de la exposición remota. |
| M1. Mismo PC | Dos mandos y dos actores con cámara compartida. Probar interacción simultánea, conflictos al recoger objetos, pausa, entradas neutrales y salida del invitado. Una partida individual debe superar la referencia del pueblo. |
| M2. Pantalla dividida | Dos cámaras observables en el mismo mapa y HUD independiente. Probar proporciones 1:1, 16:9 y ultrawide, orden de pases, escalado interno y transiciones. Medir p95 de frame y latencia de entrada con uno y dos paneles. |
| M3. P2P LAN | Crear sala, unirse, explorar el mismo pueblo y reconectar. Ensayar con 0/50/100/200 ms de RTT y 0/1/5 % de pérdida. Una transferencia confirmada debe aplicarse exactamente una vez tras reintentos. Registrar p95 de respuesta del anfitrión, desconexiones y divergencias. |
| M4. P2P Internet | Señalización autenticada y pruebas de rutas directas y relay entre redes distintas. Ensayar invitación vencida, rechazo desde la sala y recuperación de sesiones interrumpidas. |
| M5. Persistencia | Bajo reinicio durante cada fase de guardado, demostrar integridad del pueblo y recuperación del diario. Exportar progreso solo después de aprobar estas pruebas. |

Este documento describe un diseño incremental. Los controles y las opciones gráficas del fork actual siguen correspondiendo al cliente individual.
