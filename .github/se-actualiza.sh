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
# el botón está siempre en el mismo lugar de la ventana, que se abre de 1120 de ancho
osascript <<'FIN'
tell application "System Events"
  set punteo to first process whose name is "punteo" or name is "Punteo"
  set frontmost of punteo to true
  delay 1
  set {x, y} to position of window 1 of punteo
  set {ancho, alto} to size of window 1 of punteo
  log "ventana de " & ancho & " por " & alto
  click at {x + ancho - 103, y + (alto - 800) + 62}
end tell
FIN
for _ in $(seq 60); do
  sleep 2
  if [ "$(version)" = "$VERSION" ] && pgrep -f "$app/Contents/MacOS/punteo" >/dev/null; then
    codesign --verify --deep "$app"
    echo "De $antes a $(version), y quedó abierta"
    exit 0
  fi
done
screencapture -x ventana.png || true
echo "Quedó en $(version)"
exit 1
