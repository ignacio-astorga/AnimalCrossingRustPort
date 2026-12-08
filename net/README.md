# Prototipo de multijugador en localhost

`ac-net` es una biblioteca independiente con un protocolo versionado, un transporte TCP no bloqueante y una simulación autoritativa de prueba. Se compila sin la ISO ni el workspace generado. Solo admite direcciones de loopback. La simulación de prueba no inicia el juego ni accede a tarjetas, archivos de guardado o memoria del invitado.

```sh
cargo test --locked --manifest-path net/Cargo.toml
```

El decoder de entrada también tiene un harness de desarrollo libFuzzer separado del runtime:

```sh
cargo +nightly fuzz run decode -- -max_total_time=30
```

Este harness solo alimenta bytes al parser y no crea conexiones ni inicia el juego. Las dependencias del fuzzer están en `net/fuzz/Cargo.toml`, no en las dependencias del producto.

El test abre un host y dos clientes con sockets reales. Los clientes envían ejes o acciones y el host actualiza un pueblo sintético a 20 Hz. La prueba avanza un reloj controlado y verifica posiciones, recoger y dejar objetos, deduplicación de acciones, desconexión y una instantánea completa al volver a conectar.

Las tramas tienen un límite de 4 KiB y el host admite dos conexiones por sala. Cada peer tiene una cola de ocho tramas. Las acciones pendientes, la duración del saludo y la lectura de tramas parciales también están acotadas. Los mensajes contienen colecciones de tamaño fijo. El host asigna una identidad nueva al reconectar y devuelve al suelo los objetos que llevaba un jugador al salir de la simulación de prueba.

Para jugar faltan integrar el tick y el estado real del pueblo, la simulación de visitantes en el host, su representación en los clientes y un arranque dedicado del motor. El protocolo de localhost tampoco incluye autenticación o cifrado para Internet.
