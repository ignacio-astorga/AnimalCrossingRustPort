# Asignación de entrada por slot

El runtime entrega cuatro estados de mando a `PADRead`, uno por puerto GameCube. Cada `PlayerSlot` contiene ID 0–3, origen (`Auto`, `Keyboard`, `Gamepad(n)`, `Network` o `None`), estado PAD, flancos de botones y marca local/remota. El juego recibe únicamente el estado PAD. El modo de pantalla dividida usa el puerto 1 para la cámara de observación. La lógica original del residente sigue leyendo el puerto 0.

`settings.json` acepta `players` como arreglo de cuatro dispositivos. Ejemplo:

```json
{
  "players": ["Keyboard", {"Gamepad": 0}, {"Gamepad": 1}, "None"]
}
```

Un archivo anterior sin `players` conserva el puerto 0 en **Automático**. Los demás puertos quedan desactivados. Automático reúne teclado y mandos no asignados a otro puerto. El menú **F2** cambia el dispositivo de cada vista durante la sesión. Si un mando ya está reservado, el selector lo omite para la otra vista.

`Gamepad(n)` guarda el ordinal de conexión. Durante una sesión, el registro retiene la posición del mando al desconectarlo y lo vuelve a activar cuando Bevy recupera su entidad. Entre arranques el orden depende del sistema. El menú muestra el nombre y el estado de conexión para confirmar una asignación. Las opciones se guardan en `settings.json`; cada vista conserva sus bindings en `controls.json`.

`Network` reserva el puerto para `PadShared::set_remote`. El prototipo TCP del directorio `net/` usa un estado de prueba. Conectarlo a los actores del pueblo es trabajo posterior. `AC_PAD_SCRIPT` sigue inyectando en el puerto 0.

## Verificación de código

- `gc-runtime` prueba aislamiento, input neutro sin dispositivo, flancos, desconexión/reconexión e inyección remota.
- `ac-bevy` prueba serialización, recarga y defaults de la sección `players`.
- Compilar y correr Miri sobre los módulos tocados. La prueba visual de mandos y hotplug corresponde al usuario.

El puerto de observación mueve una cámara secundaria. El [segundo residente](segundo-residente.md) requiere su propio actor e integración con el movimiento del pueblo.
