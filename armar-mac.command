#!/bin/bash
# Arma Punteo en este Mac, la deja en tu carpeta Aplicaciones y la abre. Sirve con doble clic.
cd "$(dirname "$0")" || exit 1
# con doble clic no se cargan tus rutas de siempre (nvm, homebrew, cargo)
PATH="$(zsh -lic 'echo $PATH' 2>/dev/null | tail -1):$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
export PATH
exec > >(tee armado.log) 2>&1

termina() { echo; echo "$1"; exit "$2"; }

echo "macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string)"
xcode-select -p >/dev/null 2>&1 || termina "Faltan las herramientas de Apple. Corre: xcode-select --install" 1
command -v brew >/dev/null || HAY_BREW=no
for programa in cmake node cargo; do
  command -v $programa >/dev/null && continue
  [ "$programa" = cargo ] && termina "Falta Rust. Instálalo desde https://rustup.rs y vuelve a intentar." 1
  [ "$HAY_BREW" = no ] && termina "Falta $programa." 1
  echo "Instalando $programa con Homebrew"
  brew install $programa || termina "No se pudo instalar $programa." 1
done
version=$(cargo --version | awk '{print $2}')
[ "$(printf '%s\n' 1.94.0 "$version" | sort -V | head -1)" = 1.94.0 ] || termina "Tu Rust es $version y se necesita 1.94 o más nuevo. Corre: rustup update stable" 1
cargo --version; cmake --version | head -1; node --version

inicio=$SECONDS
(cd app && npx --yes @tauri-apps/cli@2 build --bundles app) || termina "No se pudo armar. El detalle quedó en armado.log." 1
mkdir -p "$HOME/Applications"
rm -rf "$HOME/Applications/Punteo.app"
ditto target/release/bundle/macos/Punteo.app "$HOME/Applications/Punteo.app" || termina "No se pudo copiar la app." 1
open "$HOME/Applications/Punteo.app"
termina "Lista en $((SECONDS - inicio)) segundos. Quedó en la carpeta Aplicaciones de tu usuario." 0
