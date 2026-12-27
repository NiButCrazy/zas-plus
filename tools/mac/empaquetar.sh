#!/usr/bin/env bash
# Compila Zas en una Mac y arma dist/Zas.app, con firma local.
# Con --repartir la hace universal (Apple Silicon e Intel) y arma además dist/Zas-VERSION-mac.dmg. Necesita nasm.
set -euo pipefail
cd "$(dirname "$0")/../.."
export MACOSX_DEPLOYMENT_TARGET=12.0
cargo build --release -p zas-mac
binario=target/release/zas-mac
if [[ "${1:-}" == --repartir ]]; then
  rustup target add x86_64-apple-darwin aarch64-apple-darwin
  for t in x86_64-apple-darwin aarch64-apple-darwin; do cargo build --release -p zas-mac --bin zas-mac --target $t; done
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
codesign --force --sign - "$app"
[[ "${1:-}" == --repartir ]] || exit 0

lipo -archs "$app/Contents/MacOS/Zas"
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
