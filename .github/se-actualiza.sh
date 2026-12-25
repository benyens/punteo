#!/bin/bash
# Instala la versión anterior, le aprieta Actualizar y espera que quede abierta $VERSION.
set -e
app="$HOME/Applications/Punteo.app"
mkdir -p "$HOME/Applications"
tar -xzf Punteo-mac.tar.gz -C "$HOME/Applications"
version() { defaults read "$app/Contents/Info.plist" CFBundleShortVersionString; }
antes=$(version)
open "$app"
sleep 15
vieja=$(pgrep -f "$app/Contents/MacOS/punteo")
# el botón se busca como lo haría un lector de pantalla
osascript <<'FIN'
on buscar(donde)
  tell application "System Events"
    repeat with cosa in (UI elements of donde)
      try
        if role of cosa is "AXButton" and (name of cosa is "Actualizar" or description of cosa is "Actualizar" or title of cosa is "Actualizar") then return contents of cosa
      end try
      set hallado to my buscar(cosa)
      if hallado is not missing value then return hallado
    end repeat
  end tell
  return missing value
end buscar

tell application "System Events" to set punteo to first process whose name is "punteo" or name is "Punteo"
repeat 20 times
  tell application "System Events" to set ventana to window 1 of punteo
  set boton to buscar(ventana)
  if boton is not missing value then
    tell application "System Events" to perform action "AXPress" of boton
    return "Apretado"
  end if
  delay 2
end repeat
tell application "System Events" to log (get name of entire contents of window 1 of punteo)
error "No apareció el botón Actualizar"
FIN
for _ in $(seq 60); do
  sleep 2
  abierta=$(pgrep -f "$app/Contents/MacOS/punteo" | grep -vx "$vieja" || true)
  if [ "$(version)" = "$VERSION" ] && [ -n "$abierta" ]; then
    codesign --verify --deep "$app"
    echo "De $antes a $(version), y quedó abierta"
    exit 0
  fi
done
echo "Quedó en $(version); vieja: $vieja; abiertas ahora: $(pgrep -f "$app/Contents/MacOS/punteo" | xargs)"
exit 1
