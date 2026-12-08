# Plan de pantalla dividida local

**Objetivo de juego.** Dos personas recorren el mismo pueblo desde un PC. Cada una mueve a su residente y puede ver lo que hace la otra si entra en su campo visual. Comparten hora, sucesos y música. La primera versión jugable admite el mismo exterior para ambos. Entrar en una casa exige reunir al grupo.

**Punto de partida.** Fork Rust `portable-pc`, revisión `83335ef`, para GAFE01 rev. 0. El juego entrega a Bevy un fotograma GX con la geometría que decidió dibujar. Ya hay cuatro puertos de mando. Para llegar al objetivo hacen falta tres capacidades distintas: asociar un puerto a un actor, decidir qué ve cada cámara y componer ambas imágenes en una ventana. La rama experimental empieza por la última porque puede probarse durante el desarrollo del jugador invitado. [Puertos existentes](input-slots.md) · [Diseño general de multijugador](multijugador.md)

## Decisión de arquitectura

```mermaid
flowchart LR
  A[Mando del residente] --> S[Un paso del pueblo]
  B[Mando de la visita] --> S
  S --> W[Estado compartido al final del paso]
  W --> C1[Cámara del residente]
  W --> C2[Cámara de la visita]
  C1 --> V1[Visibilidad, HUD y buffers A]
  C2 --> V2[Visibilidad, HUD y buffers B]
  V1 --> P[Una ventana]
  V2 --> P
  S --> O[Una mezcla de audio]
  S --> G[Una tarjeta a cargo del anfitrión]
```

El diagrama describe el destino. El segundo panel inicial será una **vista de observación**. Volverá a dibujar la geometría disponible con un desplazamiento lateral en perspectiva y buffers propios. Permitirá distinguir un objeto cercano frente al fondo, comprobar las bandas, el tamaño de ventana y los efectos de copia. El juego base decide qué actores y acres llegan al fotograma. Un invitado fuera de ese conjunto necesitará su propia fase de visibilidad.

## Investigación que guía el plan

- Bevy asigna rectángulos en píxeles físicos a sus cámaras y los recalcula al redimensionar. Aquí la escena de Animal Crossing llega a Bevy ya transformada por GX. Aplicaremos el reparto de píxeles en el pase que realmente presenta esas imágenes. [Ejemplo oficial para Bevy 0.20.1](https://github.com/bevyengine/bevy/blob/v0.20.1/examples/3d/split_screen.rs) · [Pase GX del fork](../rust/crates/ac-bevy/src/gxrender.rs)
- En wgpu, el viewport transforma coordenadas de dibujo y el scissor acota los píxeles que se pueden escribir. Cada panel necesita un rectángulo propio. El segundo pase debe cargar la imagen compuesta hasta ese momento para conservar el primero. [API de RenderPass](https://wgpu.rs/doc/wgpu/struct.RenderPass.html)
- En la referencia decompilada, `play_main` separa `Game_play_move` de `Game_play_draw`. A su vez, `get_player_actor_withoutCheck` obtiene el primer actor de la categoría de jugador. Son dos puntos para investigar la propiedad del residente y los efectos secundarios al dibujar. Cada símbolo se deberá cotejar con la tabla generada de esta revisión. [Bucle del juego](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_play.c) · [Acceso al jugador](https://github.com/ACreTeam/ac-decomp/blob/master/src/game/m_player_lib.c)
- La referencia C de multijugador separa la representación de visitantes del código de sesión. Sirve para estudiar qué estado necesita un avatar visible. El fork Rust puede probar la identidad local antes de introducir transporte. [Fuentes del port multijugador](https://github.com/vsimochi/ACGC-PC-Multiplayer/tree/e44f2e04ab931f480f9e124fdbf234a825b670b9/pc/src)

## Hitos y criterios de salida

| Hito | Cambio y dependencia | Evidencia para aceptarlo |
|---|---|---|
| A · Prototipo de presentación | Reproducir un fotograma GX en dos superficies, mover lateralmente el punto de observación en la segunda y conservar una sola simulación. Activación explícita. | A 4:3, 16:9 y ultrapanorámico, los paneles caben al redimensionar. Un desplazamiento cambia la perspectiva del segundo. Un fundido y la interfaz ortográfica permanecen centrados. Arranque individual de control. |
| B · Dos residentes | En el hilo del juego, identificar jugador, entrada, colisión y destrucción de actores. Asociar la visita al segundo puerto y darle identidad de sesión. Probar primero con cámara compartida. | Dos personas caminan en direcciones opuestas. Desconectar el segundo mando deja quieta a la visita. Si ambos recogen el mismo objeto, se produce una única entrega. |
| C · Dos cámaras de juego | Desde el mismo paso lógico generar dos listas de dibujo. Resolver por jugador seguimiento, culling, diálogo y HUD. Dar a cada vista profundidad y copias EFB independientes. Depende de B y del compositor de A. | Un residente se queda frente a su casa mientras el otro se aleja. Cada panel conserva su referencia al girar y ve al otro al acercarse. El reloj, el audio y los actores avanzan una vez. |
| D · Límites del pueblo | Definir la unión de los acres visibles dentro del presupuesto de carga. Al alcanzar el límite, reunir al grupo para cambiar de escena. Decidir quién puede abrir un menú global y quién confirma puertas. | Cruzar una frontera en sentidos opuestos, abrir inventario y entrar juntos a una casa. Comprobar suelo, colisión, HUD y música desde ambos lados. |
| E · Guardado y rendimiento | El anfitrión guarda el pueblo en una tarjeta de prueba. Integrar los cambios HD/audio ya estabilizados. Medir el coste por cámara y reutilizar recursos gráficos inmutables. | Guardar, salir y recargar con ambos inventarios según la regla elegida. Repetir un recorrido de 60 s con 1 y 2 vistas, escala 1× y 2×, con y sin HD. Registrar p50/p95 del tiempo por cuadro, memoria máxima y vaciados de audio en el mismo equipo. |

**Orden de integración.** A y B pueden evolucionar por separado. C une ambas líneas. D y E cierran la experiencia jugable. El transporte de red es otra línea de trabajo que puede reutilizar las identidades y reglas de B. Para revertir una prueba, iniciar en modo individual y usar una tarjeta de ensayo indicada con `AC_MEMCARD`.

**Primera decisión de producto pendiente.** Para la prueba de B, la visita tendrá inventario de sesión. Antes de E hay que decidir si ese inventario pertenece a un residente persistente del anfitrión o si se descarta al salir. Esa decisión cambia qué debe prometer y verificar la pantalla de guardado.

[Prototipo de presentación](prototipo-pantalla-dividida.md) · [Puntos de integración del segundo residente](segundo-residente.md)
