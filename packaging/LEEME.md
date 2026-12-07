# Ejecutar el port

Necesitas tu imagen de **Animal Crossing (USA), GAFE01 revisión 0**. Usa un ISO de GameCube, un GCM equivalente o un CISO compatible. También se probó el archivo NKit local con los datos que usa el port.

- **Linux x86-64.** Desde una terminal, ejecuta `./Jugar.sh "/ruta/a/Animal Crossing (USA).iso"`. Si dejas tu imagen con el nombre `game.iso` junto al ejecutable, basta `./Jugar.sh`.
- **Windows x86-64.** Arrastra tu archivo de disco sobre `Jugar.cmd`. También puedes dejarlo con el nombre `game.iso` en esa carpeta y abrir `Jugar.cmd`.
- En ambos sistemas puedes invocar `AnimalCrossing` o `AnimalCrossing.exe` directamente con la ruta a tu imagen. Añade `--check-disc` antes de la ruta para comprobar el encabezado y la tabla de archivos sin abrir el juego. También se admite `AC_DISC`.

Guarda el paquete en una carpeta donde puedas escribir. Los lanzadores usan esa carpeta para la tarjeta `memcard/slotA.bin`. Conserva ese archivo al cambiar de versión. Los controles y ajustes se guardan en el perfil del usuario.

Pulsa **Enter** para Start, **X** para A y **Z** para B. Las flechas mueven el stick. **F2** abre los controles y **P** abre ajustes.

El build Linux se compiló para Fedora 45 x86-64 con glibc 2.44 y requiere un controlador gráfico compatible, sesión gráfica y las bibliotecas del sistema para ALSA, Wayland y udev. La portabilidad a distribuciones con glibc más antigua requiere reconstrucción en esa distribución. Para Windows usa un controlador gráfico actualizado compatible con Direct3D 12 o Vulkan.
