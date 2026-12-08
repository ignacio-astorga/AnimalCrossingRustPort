#!/bin/sh
set -eu

package=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export AC_LAUNCH_DIR="$package"
case $# in
  0)
    cd -- "$package"
    exec ./AnimalCrossing
    ;;
  1)
    disc=$1
    case "$disc" in
      /*) ;;
      *) disc="$(pwd)/$disc" ;;
    esac
    cd -- "$package"
    exec ./AnimalCrossing "$disc"
    ;;
  *)
    printf 'Uso: %s [ruta a la imagen GAFE01]\n' "$0" >&2
    exit 2
    ;;
esac
