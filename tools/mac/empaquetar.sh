#!/usr/bin/env bash
# Compila Zas en una Mac y arma dist/Zas.app, con firma local.
# Con --repartir la hace universal (Apple Silicon e Intel) y arma además dist/Zas-VERSION-mac.dmg. Necesita nasm.
set -euo pipefail
cd "$(dirname "$0")/../.."
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --locked --release -p zas-mac
binario=target/release/zas-mac
if [[ "${1:-}" == --repartir ]]; then
  rustup target add x86_64-apple-darwin aarch64-apple-darwin
  for t in x86_64-apple-darwin aarch64-apple-darwin; do cargo build --locked --release -p zas-mac --bin zas-mac --target $t; done
  binario=target/zas-universal
  lipo -create -output $binario target/{x86_64,aarch64}-apple-darwin/release/zas-mac
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/Zas.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp arte/zas.icns "$app/Contents/Resources/"
cp $binario "$app/Contents/MacOS/Zas"
sed "s/VERSION/$version/" tools/mac/Info.plist >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
if [[ "${1:-}" == --repartir ]]; then
  python3 tools/licencias.py zas-mac aarch64-apple-darwin "$app/Contents/Resources/LICENCIAS.txt"
  cp LICENSE "$app/Contents/Resources/"
fi
# Con el modo reforzado, macOS no deja que otros programas inyecten bibliotecas ni cambien su código.
codesign --force --options runtime --sign - "$app"
[[ "${1:-}" == --repartir ]] || exit 0

# El mínimo del plist también tiene que valer para las dos mitades del ejecutable.
ejecutable="$app/Contents/MacOS/Zas"
minimo=$(plutil -extract LSMinimumSystemVersion raw "$app/Contents/Info.plist")
lipo "$ejecutable" -verify_arch x86_64 arm64
for arq in x86_64 arm64; do
  version_minima=$(vtool -arch "$arq" -show-build "$ejecutable" | awk '$1 == "minos" {print $2}')
  if [[ "$version_minima" != "$minimo" && "$version_minima" != "$minimo.0" ]]; then
    echo "Zas para $arq pide macOS ${version_minima:-desconocido} y el plist declara $minimo" >&2
    exit 1
  fi
done
disco=$(mktemp -d)
trap 'rm -rf "$disco"' EXIT
cp -R "$app" "$disco/"
ln -s /Applications "$disco/Applications"
cp tools/mac/LEEME.txt "$disco/Leeme - Read me.txt"
dmg=dist/Zas-$version-mac.dmg
# La imagen se termina en el mismo volumen antes de reemplazar la anterior.
temporal=$(mktemp -d dist/.zas.XXXXXXXX)
trap 'rm -rf "$disco" "$temporal"' EXIT
# A veces macOS todavía está revisando la carpeta y dice «Resource busy».
for i in 1 2 3; do
  rm -f "$temporal/Zas.dmg"
  hdiutil create -quiet -volname "Zas $version" -srcfolder "$disco" -fs HFS+ -format ULFO "$temporal/Zas.dmg" && break
  [[ $i == 3 ]] && exit 1
  sleep 5
done
mv -f "$temporal/Zas.dmg" "$dmg"
ls -l "$dmg"
