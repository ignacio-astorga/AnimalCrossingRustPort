# Evaluación de `borderless acres` para el runtime Rust

## Resultado

La opción permanece **Planificado**. No añadí un toggle operativo ni cambié la lógica de movimiento/streaming: la característica de Nookery no corresponde a un hook aislado y no es seguro atribuir el comportamiento completo a los hooks widescreen existentes.

La UI/settings puede reservar `borderless_acres` con default `false`, pero no debe exponerlo como seleccionable hasta que exista la implementación y las pruebas del flujo completo. El nombre compartido acordado con `ui_parity` es `Settings.borderless_acres`.

## Evidencia de Nookery / decomp GAFE01 Rev 0

Inspección local de `Nookery-master/src` y `Nookery-master/config/GAFE01_00/foresta/symbols.txt`; no se copió código.

| Comportamiento afectado | Evidencia fuente | Implicación |
|---|---|---|
| Salir de la acre sin activar el cruce bloqueado | `src/game/m_player_common.c_inc::Player_actor_Set_ScrollDemo_forWade` compara acre del actor con `play->block_table`, ajusta dirección, fija el actor de límite y arranca estado `mPlayer_INDEX_WADE` cuando está habilitado. | Requiere cambiar semántica de movement/transition, no solo cámara. |
| Límites de cámara | `src/game/m_camera2.c::Camera2_BorderSize` y `Camera2_GetBorderScale` ajustan tamaño y bordes de cámara en el pueblo cuando `mPlib_IsWadeDisabled()`. | Debe coordinarse con la carga y el nuevo acre para evitar cámara fuera de los datos válidos. |
| Retención y spawn de actores de acres vecinas | `src/game/m_actor.c::Actor_delete_check` amplía `keep_range`; `src/actor/ac_birth_control.c` conserva actores vecinos, invalida el cuadrante y llama `aBC_spawn_actors_in_nearby_blocks` / `aBC_setup_nearby_move_actors`. | Hace falta el ciclo completo de creación, actualización, cleanup y datos; evitar duplicar actores es requisito. |
| Eventos/objetos en acres colindantes | `src/actor/ac_event_manager.c::aEvMgr_check_in_nearby_area` acepta tres acres vecinas solo con la opción activa. `m_actor.c` cambia culling de actores. | Hay consumidores de gameplay además de render. |
| Excepciones de estado | `src/game/m_player_lib.c::mPlib_SuspendWade`, `mPlib_IsWadeDisabled`; `src/game/m_event.c` desactiva o recalcula el estado durante intro; `src/actor/ac_boat_demo*` suspende el modo durante la animación del barco. | Deben preservarse la introducción y las transiciones/cutscenes. |

El mapa GAFE01 lista, entre otros, `Actor_cull_check` (REL `.text` `0x4894`), `Actor_delete_check` (`0x48E4`), `Camera2_BorderSize` (`0xDF18`), `Camera2_GetBorderScale` (`0xDF60`), `aBC_setupActor` (`0xA44A8`) y `Player_actor_Set_ScrollDemo_forWade` (`0x1698DC`). Esos símbolos identifican áreas de trabajo; no demuestran que sus entradas/ABI/estado sean seguras para sobreescribir desde un hook de recompilación.

## Diferencia con el código Rust disponible

`gc-runtime/src/view_options.rs` solo mantiene opciones de proyección, ajuste de camera/culling asociado al FOV y refresh/preload para suavizar acres. `gc-runtime/src/acre_trace.rs` observa los cuatro slots de fondo y el orden de DMA, sin modificar su propiedad. No implementa los estados de movimiento “wade”, spawn de actores vecinos, gestión de sus listas, eventos en acres vecinas ni suspensión/restauración de transiciones.

Por ello, ampliar la escala de culling o la precarga visual no eliminaría la barrera real entre acres y podría mostrar espacio sin estado de juego correspondiente. Reutilizar el toggle `smooth_acres` para nombrarlo `borderless_acres` sería engañoso.

## Condición para implementarlo

Una tarea futura debe portar y testear como cambio atómico: cruce del actor y cámara; suspensión/restauración en introducción, barco y puertas; creación y eliminación idempotente de actores de las acres vecinas; dependencias de evento/movimiento; y rollback a vanilla cuando el ajuste esté desactivado. Debe acompañarse de fixtures deterministas que simulen entrada/salida de una acre, sin dobles instancias de actores y sin modificar saves. Hasta verificar esos puntos contra `GAFE01` Rev 0, la opción sigue deshabilitada y etiquetada **Planificado**.
