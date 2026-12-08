# Packs de texturas HD

El cargador de la edición original **GAFE01, revisión 0** admite reemplazos DDS con nombres de Dolphin. ACHD V25 se instala desde tu copia local. La escala de resolución interna del menú sigue controlando la rasterización y se puede ajustar de forma independiente.

## Instalar ACHD V25

1. Abre la carpeta de datos del port de tu sistema.

   | Sistema | Carpeta de datos |
   | --- | --- |
   | Linux | `$XDG_DATA_HOME/AnimalCrossingRustPort`, o `~/.local/share/AnimalCrossingRustPort` si la variable está sin definir |
   | Windows | `%LOCALAPPDATA%\AnimalCrossingRustPort` |

2. Crea `texture_pack/` y copia dentro la carpeta `GAF` de ACHD V25, incluidos sus subdirectorios. La ruta resultante empieza con `texture_pack/GAF/`.
3. Abre el port con tu imagen GAFE01. Para volver a las texturas originales, cierra el port y retira la carpeta del pack.

También puedes indicar la ubicación del pack al ejecutar el port. Así puedes probar el pack donde ya lo tienes, sin copiarlo.

```bash
AC_TEXTURE_PACK="/ruta/a/ACHD V25" ./ac-bevy "/ruta/a/Animal Crossing (USA).nkit.iso"
```

```powershell
$env:AC_TEXTURE_PACK = 'C:\Packs\ACHD V25'
.\AnimalCrossing.exe 'C:\Discos\Animal Crossing (USA).nkit.iso'
```

## Formato

El índice utiliza el ancho, el alto y el formato GX originales, además del XXHash64 de los bytes del nivel base. Dolphin incluye un segundo hash para la porción de paleta utilizada por las texturas indexadas. Los nombres del estilo `tex1_<ancho>x<alto>_<hash>_<formato>.dds` permiten encontrar reemplazos sin depender de las direcciones que ocupan en memoria. [Código de nombres de Dolphin](https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoCommon/TextureInfo.cpp)

Se admiten BC1 (DXT1), BC3 (DXT5) y BC7. Cada DDS debe contener una imagen 2D que conserve la proporción original con un factor de escala entero. El archivo puede ocupar hasta 64 MiB y la imagen hasta 8192 píxeles por eje, dentro de los límites de la GPU y del presupuesto de memoria. El renderer usa el nivel base. Cuando falta un reemplazo válido o se alcanza el presupuesto, usa la textura original. Las copias internas del framebuffer siguen su ruta normal.

La carpeta `textures/packs/4k/` contiene esta guía. Los archivos DDS y la imagen del disco se mantienen en tu equipo.
