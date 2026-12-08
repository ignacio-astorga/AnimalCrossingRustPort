# Asignación de entrada por slot

El runtime entrega cuatro estados de mando a `PADRead`, uno por puerto GameCube. Cada `PlayerSlot` contiene ID 0–3, origen (`Auto`, `Keyboard`, `Gamepad(n)`, `Network` o `None`), estado PAD, flancos de botones y marca local/remota. El juego recibe únicamente el estado PAD. Esta tarea no crea otro jugador, viewport ni conexión de red.

`settings.json` acepta `players` como arreglo de cuatro dispositivos. Ejemplo:

```json
{
  "players": ["Keyboard", {"Gamepad": 0}, {"Gamepad": 1}, "None"]
}
```

Un archivo existente sin `players` mantiene el comportamiento anterior: slot 0 `Auto` (teclado, ratón y mandos conectados); slots 1–3 `None`. `Auto` excluye mandos reservados por otros slots. Si dos slots piden el mismo `Gamepad(n)`, la primera asignación prevalece y la segunda queda `None` al cargar. `Gamepad(n)` es el ordinal cero basado en la lista de mandos conectados durante **esta sesión**, no una identidad persistente de hardware. La desconexión pone el estado del slot en neutro; al reconectar un mando en ese ordinal, vuelve a leerlo. Si el orden cambia por conectar varios dispositivos, revisa la asignación. Las deadzones y bindings siguen en `controls.json`, compartidos por los slots locales; todavía no hay bindings ni acordes independientes por jugador.

La asignación se carga al inicio de la sesión. El sistema de input lee el recurso `Settings` cada frame, de modo que una futura UI puede modificar la asignación en runtime, pero editar `settings.json` externamente no provoca hot reload. `Network` reserva el slot para `PadShared::set_remote`; no existe transporte ni autenticación en esta tarea. El preflight y `AC_PAD_SCRIPT` siguen inyectando solo en el puerto 0.

## Verificación de código

- `gc-runtime` prueba aislamiento, input neutro sin dispositivo, flancos, desconexión/reconexión e inyección remota.
- `ac-bevy` prueba serialización, recarga y defaults de la sección `players`.
- Compilar y correr Miri sobre los módulos tocados. La prueba visual de mandos y hotplug corresponde al usuario.

**Limitaciones:** no se demuestra aún que el juego cree y controle cuatro personajes; `PADRead` expone cuatro estados, pero la lógica del juego puede consumir solo el puerto 0. El ordinal de mando no da asociación estable cuando el orden de hotplug cambia. Antes de split screen se necesita identidad persistente por dispositivo y bindings por slot.
