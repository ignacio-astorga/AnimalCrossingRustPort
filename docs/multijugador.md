# Diseño técnico del multijugador

## Experiencia de juego

| Modo | Flujo del jugador | Límite propuesto |
|---|---|---|
| Cooperativo en el mismo PC | Desde el pueblo, el anfitrión selecciona **Añadir jugador local**. El invitado pulsa Start en un segundo mando, elige nombre y aparece junto al anfitrión. Al inicio comparten cámara y pueden caminar en el mismo mapa. | Dos personas, una economía y un reloj. Bloquear los cambios de mapa hasta acordar una transición común. |
| Pantalla dividida | El mismo segundo jugador puede usar una cámara y un HUD propios. Usar paneles verticales en monitores anchos y horizontales cuando cada panel gane superficie útil. Cada cámara sigue a su jugador. | Primero dos cámaras en el mismo mapa. Viajes simultáneos a escenas diferentes requieren desacoplar los recursos de escena y la carga de mapas. |
| Cooperativo P2P | **Abrir mi pueblo** inicia una sala privada. El invitado selecciona **Unirme**, usa una invitación de corta duración y espera la aceptación. Cada PC muestra una vista propia. Tras una desconexión corta, el huésped puede reconectar al mismo jugador. | Anfitrión autoritativo, dos jugadores en el primer hito y hasta cuatro solo tras medir. Las visitas terminan si el anfitrión cierra la sala. |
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
