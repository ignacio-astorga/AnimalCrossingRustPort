# Carpeta de trabajo para texturas 4K

Reserva para un pack local. Esta versión del port sigue usando sus texturas originales. La escala interna del menú gráfico mejora la resolución de rasterizado, mientras que un pack reemplazaría imágenes individuales.

## Propuesta para el futuro cargador

- `manifest.json` declara una versión de esquema, un identificador de pack y la edición `GAFE01` revisión `0`. Cada entrada identifica una textura original por hash de los píxeles decodificados, sus dimensiones y el rol de la paleta cuando corresponda. Las direcciones de RAM y las claves de caché del renderer pueden cambiar durante una partida.
- `images/` contendrá PNG RGBA8 con rutas relativas al pack. El límite propuesto es 4096 píxeles por eje y un máximo inicial de 256 MiB de imágenes decodificadas residentes. Validar dimensiones, cálculo de bytes, hash del archivo de reemplazo y confinamiento al directorio antes de decodificar o subir a GPU.
- Conservar la proporción, transparencia, orientación, muestreo y envoltura de la textura original. Un reemplazo puede ser de mayor resolución que la imagen original sin cambiar los UV del invitado. EFB, vídeo y copias del framebuffer quedan fuera del índice inicial.
- Activar packs de forma explícita, con orden de prioridad visible. Si una entrada falta, resulta inválida o supera el presupuesto, el renderer conserva la imagen original. Una recarga válida se publica al cambiar de frame.

La carpeta no distribuye imágenes del juego. Los archivos locales de trabajo se ignoran en Git.
