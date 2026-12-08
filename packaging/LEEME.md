# Ejecutar el port

Necesitas tu imagen de **Animal Crossing (USA), GAFE01 revisión 0**. Usa un ISO de GameCube, un GCM equivalente o un CISO compatible. También se probó el archivo NKit local con los datos que usa el port.

- **Linux x86-64.** Ejecuta `./Jugar.sh`. Si el juego necesita mostrar un selector de disco, usa Zenity. También puedes pasar una ruta a `./Jugar.sh`.
- **Windows x86-64.** Abre `Jugar.cmd` o arrastra la imagen sobre el lanzador. El selector usa Windows PowerShell y el diálogo de archivos de Windows.
- En ambos sistemas puedes invocar `AnimalCrossing` o `AnimalCrossing.exe` directamente con la ruta a tu imagen. Añade `--check-disc` antes de la ruta para comprobar el encabezado y la tabla de archivos sin abrir el juego. También se admite `AC_DISC`.

El port busca `game.iso` y otras imágenes compatibles junto al ejecutable y desde la carpeta de lanzamiento. Si eliges una imagen externa, valida e intenta copiarla como `game.iso`. Si ya existe, la conserva. Si la carpeta no permite copiar, abre la imagen de origen.

La tarjeta virtual se guarda en el perfil del usuario para que sobreviva al reemplazo o cambio de carpeta del paquete. Linux usa `$XDG_DATA_HOME/AnimalCrossingRustPort/memcard/slotA.bin` o, si no está definido, `~/.local/share/AnimalCrossingRustPort/memcard/slotA.bin`. Windows usa `%LOCALAPPDATA%\AnimalCrossingRustPort\memcard\slotA.bin`. Al iniciar, si aún no existe ahí, el port busca una tarjeta anterior junto al ejecutable y la copia sin eliminar el original. También puedes fijar una ruta personalizada con `AC_MEMCARD`.

Pulsa **Enter** para Start, **X** para A y **Z** para B. Las flechas mueven el stick. **F2** abre los controles y **P** abre ajustes.

En **P**, elige **Window size → 3440 × 1440** y **Framing → Wide FOV (experimental)** para ampliar la proyección horizontal. **Camera zoom** al 85 % o 75 % abre también la perspectiva vertical. Se muestra la geometría que ya envía el juego, con posibles bordes vacíos. **Fit 4:3** recupera el encuadre original con el zoom al 100 %. **Fill** usa recorte centrado. La pantalla completa usa el modo del monitor. El directorio `textures/packs/4k/` está reservado para packs futuros.

**Smooth acres** adelanta la carga de vecinas y reduce el desplazamiento de cámara al cruzar. Actúa cuando el campo visual está ampliado o el zoom está alejado. Puedes desactivarlo desde el mismo menú. Los cruces de escena y sus eventos siguen el flujo del juego.

El build Linux se compiló para Fedora 45 x86-64 con glibc 2.44 y requiere un controlador gráfico compatible, sesión gráfica y las bibliotecas del sistema para ALSA, Wayland y udev. La portabilidad a distribuciones con glibc más antigua requiere reconstrucción en esa distribución. Para Windows usa un controlador gráfico actualizado compatible con Direct3D 12 o Vulkan.
