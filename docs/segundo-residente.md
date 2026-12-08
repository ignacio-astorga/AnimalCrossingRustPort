# Segundo residente controlable

El primer recorrido jugable propone que una visita aparezca al lado del anfitrión, camine por el mismo acre y se detenga ante una valla. Ambos se ven en una cámara compartida. La visita conserva una identidad de sesión y puede salir o recuperar su mando. Este recorrido comprueba que el pueblo contiene dos participantes antes de vincular cada uno a una vista. [Plan de pantalla dividida](plan-pantalla-dividida.md)

## Qué hay que desacoplar

El port ya escribe los cuatro estados de mando al ejecutar `PADRead`. En el juego, las consultas de botones como `chkTrigger` leen el puerto 0, y los ejes procesados del residente se guardan en un único `game->mcon`. El segundo puerto permite detectar al invitado. El movimiento de la visita necesita una entrada asociada explícitamente a su actor. [Puertos del runtime](input-slots.md) · [Control de movimiento y botones](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_controller.c)

La escena crea al residente mediante `Actor_info_ct`. Muchas rutinas recuperan al primer actor de la categoría de jugador, entre ellas el seguimiento de cámara y la actualización de acres. El constructor del residente también cambia banderas globales y solicita una configuración de cámara. Su destructor limpia banderas globales y cancela acciones de evento. El inventario y el aspecto tienen consumidores de `Now_Private`, que designa al perfil activo. Por ello, copiar el constructor y cambiar de mando puede desplazar al anfitrión como jugador activo, y eliminar la copia puede limpiar su estado. [Actores de la escena](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_actor.c) · [Ciclo de vida del jugador](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_player.c) · [Perfil activo](https://github.com/ACreTeam/ac-decomp/blob/master/include/m_common_data.h)

## Puntos de integración verificados para GAFE01 rev. 0

| Frontera | Símbolos en la tabla generada | Uso previsto |
|---|---|---|
| Entrada | `PADRead` `0x8008a9a8`, `mCon_main` `0x81825d0c`, `chkTrigger` `0x81825e38` | Leer el segundo puerto al comienzo del paso. Calcular flancos de botones para ese participante y conservar el estado procesado del anfitrión. |
| Actualización de la escena | `Game_play_move_fbdemo_not_move` `0x81aba768`, `Actor_info_call_actor` `0x81804eb4` | Localizar la fase de actualización de actores. El bucle original la ejecuta cuando el estado del submenú lo permite. Aplicar el movimiento de la visita una vez en esa fase, con suelo y colisión de la escena. |
| Alta y baja de actores | `Actor_info_make_actor` `0x81805670`, `Actor_info_delete` `0x81805ad4`, `get_player_actor_withoutCheck` `0x81869568` | Investigar un actor de visita con ciclo de vida propio. El alta consulta disponibilidad de recursos y puede fallar. Publicar la presencia después del alta y limpiar sus referencias al salir de escena. |
| Suelo y acres | `mCoBG_GetBgY_OnlyCenter_FromWpos2` `0x8181f8c0`, `mFI_FieldMove` `0x8183ac60` | La consulta de altura ayuda a ubicar la visita antes de comenzar a caminar. La colisión horizontal necesita su propia comprobación. `mFI_FieldMove` cambia carga y estado del mundo a partir de una sola posición. |
| Imagen | `Actor_info_draw_actor` `0x81805128`, `Game_play_draw` `0x81abb084`, `Camera2_process` `0x81813220` | Dibujar primero a la visita en el recorrido normal de actores. Asociar otra cámara al estado de la visita cuando se disponga de selección de objetos por vista. |

Las direcciones se cotejaron con `rust/crates/ac-recomp/src/table.rs` del workspace generado local. Al registrar un hook, comprobar nombre y dirección como hace el arranque actual. La tabla se regenera a partir del disco de la revisión documentada. [Verificación y registro de hooks](../rust/crates/ac-recomp/src/lib.rs)

## Pasos pequeños para implementarlo

1. **Detectar la incorporación.** Leer una copia del estado por puerto desde el hilo que actualiza el juego. Asignar un identificador de sesión al flanco de Start del segundo puerto en el exterior. Al abrir un menú global o perder el dispositivo, consumir entrada neutra. Hoy la pausa de lectura en el menú de PC neutraliza solo el puerto 0, de modo que la implementación debe cubrir el segundo puerto aunque conserve su última muestra. [Lectura de mandos](../rust/crates/ac-bevy/src/input.rs)
2. **Dar presencia a la visita.** Crear una entidad con identificador, posición, orientación y estado de animación propios. Ubicarla en suelo válido junto al anfitrión y dentro del área cargada. Usar los recursos que el juego ofrece mediante su flujo de actores y mantener al anfitrión como referencia para las consultas originales al residente que se identificaron arriba.
3. **Moverla dentro del mundo.** Pasar sus ejes por una etapa de movimiento y colisión. Con cámara compartida, limitar el recorrido inicial al acre cargado del anfitrión. La visita se detiene ante el límite hasta que exista una política común de carga. Dar de baja su actor si el pueblo se descarga y reconstruirlo solo cuando la nueva escena admita visitas.
4. **Añadir una acción compartida.** Consultar la casilla y el alcance de cada actor. Para recoger, confirmar ocupación e inventario de destino, escribir el cambio una vez y mostrar el resultado a ambos. La visita usa inventario de sesión en este hito. Su camino de escritura puede partir del contrato de `mFI_UtNumtoFGSet_common` `0x81837574` después de revisar qué notificaciones requiere que cambie una casilla. [Escrituras del terreno](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_field_info.c)

## Qué observar en el primer recorrido

| Caso | Resultado esperado |
|---|---|
| Incorporación y movimiento simultáneo | Start del segundo puerto crea una sola visita. Los mandos en direcciones opuestas mueven a sus respectivos residentes. Un Start mantenido conserva el actor creado. |
| Suelo, valla y borde | Ambos quedan a la altura del suelo. La visita se detiene ante la valla y en el límite previsto del acre, aunque el eje siga presionado. |
| Menús y pérdida de mando | Con el eje inclinado al abrir un menú o desconectar el mando, la visita deja de moverse. Volver al pueblo o reasignar el mando permite continuar como la misma visita. |
| Una recogida disputada | Dos solicitudes sobre la misma fruta generan un único retiro de la casilla y una única entrega. El anfitrión y la visita conservan sus inventarios separados. |
| Salida y modo individual | Al salir, desaparece la visita y el anfitrión sigue en el pueblo. Una sesión individual con la misma tarjeta de ensayo reproduce el recorrido de referencia. |

Este documento verifica puntos de entrada en código. El recorrido requiere implementar el actor de visita y probarlo dentro del pueblo con ambos mandos y una tarjeta de ensayo. [Rutas de tarjeta y guardado](guardado-gci-estado.md)
