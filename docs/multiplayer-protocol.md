# Protocolo de multijugador (diseño; no integrado al juego)

## Estado

Este documento especifica una futura sesión host-autoritativa. `net/` es un prototipo de localhost con simulación sintética: no consume el `PlayerSlot` del runtime, no lee ni escribe saves y no se conecta a Internet. La nueva estructura `net::input_packet::InputFrame` es solo un tipo acotado y testeado; no hay un adaptador de juego que la envíe.

## Mensajes y autoridad

El host es la única autoridad para posición, colisiones, hora/clima, inventario, objetos, transiciones y persistencia. Un cliente envía intenciones tipadas, nunca un estado del mundo que el host deba aceptar. La conexión autentica/asigna la identidad de sesión y el host asigna el slot permitido; `slot_id` no es identidad ni autorización por sí solo.

Mensajes del protocolo futuro:

| Mensaje | Dirección | Regla |
|---|---|---|
| `Join` | cliente → host | versión/revisión compatible; requiere aceptación explícita |
| `InputFrame` | cliente → host | slot asignado, secuencia creciente, tick acotado, máscara/ejes/flancos |
| `ActionRequest` | cliente → host | acción tipada con idempotency key; host valida alcance, escena y permisos |
| `ActionResult` | host → cliente | resultado autoritativo y repetible por idempotency key |
| `Snapshot` | host → cliente | estado lógico completo y tick; se valida en temporal antes de aplicarse |
| `Delta` | host → cliente | referencia a tick base existente y tick creciente |
| `ResyncRequest` | cliente → host | informa tick conocido; el host limita solicitudes y devuelve snapshot completo |
| `Leave` | ambos | cerrar presencia de un jugador |

La entrada implementada en `net/src/input_packet.rs` usa una trama postcard de tamaño fijo máximo 64 bytes, versión, slot (0–3), secuencia de 32 bits, tick, máscara de botones, cuatro ejes `i8`, y máscaras de botones presionados/liberados. Los bits son placeholders acotados: el mapeo a constantes `PAD` todavía debe fijarse al integrar `gc-runtime`. La validación rechaza versión, slot, secuencia, ventana temporal, bits desconocidos, `-128` fuera de la normalización firmada `[-127,127]` y flancos contradictorios. El host debe enlazar la sesión autenticada al slot y verificar cada campo antes de aplicar una intención.

Parámetros iniciales propuestos (se deben congelar tras medición): máximo 4 slots, 20 ticks/s, ventana de entrada hasta 6 ticks futuros y 30 ticks de antigüedad, 64 bytes para entrada, 4 KiB por trama de localhost actual y 1 MiB por snapshot agregado. Cada tamaño se valida antes de reservar memoria; las colecciones de red tendrán límites explícitos. Los valores de ejes ya están acotados por `i8`; el adaptador debe normalizar stick/deadzone antes de codificar.

Los mensajes autenticados por transporte cifrado y el control de acceso son requisitos para Internet. Un CRC/hash detecta corrupción accidental, no autentica clientes. El servidor nunca debe permitir que un cliente elija un `slot_id` de otro jugador o confirme sus propias transacciones.

## Convergencia y resincronización

La prueba futura deberá alimentar host y réplica con el mismo tick controlado, comparar hashes de un estado lógico canónico en N ticks, y verificar que un delta se acepta solo con su tick base. Si se detecta gap, hash distinto o delta inválido, el cliente deja de aplicar deltas y solicita snapshot completo. Se valida el snapshot completamente antes de reemplazar estado activo. Saves, tarjeta emulada y `ACRECARD` no forman parte de mensajes de red.

Actualmente `net/tests/localhost.rs` verifica dos clientes contra una simulación de pueblo sintética y TCP loopback. En un tick fijo compara snapshots y sus bytes postcard; luego altera una réplica, detecta la desigualdad, envía `ResyncRequest` y comprueba que el host restaura el snapshot y los bytes autoritativos. El fixture limita a una solicitud por tick y solo prueba el contrato sintético. `net/src/input_packet.rs` añade tests de codec, slot no asignado, rangos de tick, secuencia, máscara, flancos y un corpus determinista de bytes malformados. Ninguno prueba convergencia del juego real o integración de input remoto. No debe describirse como multijugador jugable.

## Validación mínima del parser

```sh
cargo test --locked --manifest-path net/Cargo.toml
```

El corpus determinista unitario recorre longitudes de 0 a 72 con 128 buffers por tamaño (9.344 entradas por ejecución). Se instaló `cargo-fuzz 0.13.2` como herramienta de desarrollo. `net/fuzz/fuzz_targets/decode.rs` invoca solo `decode`; el corpus empezó con tres semillas (truncado, varint malformado y entrada de 80 bytes). `cargo +nightly fuzz run decode -- -max_total_time=30 -print_final_stats=1` terminó con código 0 tras 31 s: 13.164.791 ejecuciones, 424.670/s promedio, 183 unidades nuevas, cobertura 166 / 178 features, 521 MiB pico RSS y sin crash/artifact. El corpus minimizado/ampliado queda en `net/fuzz/corpus/decode/`. La campaña demuestra solo esta entrada sintética en esta corrida, no fuzzing continuo. El parser evita `unsafe` y no asigna a partir del tamaño no confiable.
