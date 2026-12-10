#!/usr/bin/env bash
# Standalone Linux binary tarball for x86_64/aarch64: stripped `dostoevsky` binary, desktop entry,
# icons, licenses, and an `install.sh` helper for ~/.local.
#
#   scripts/linux_tarball.sh            # target/bundle/dostoevsky-<version>-linux-<arch>.tar.gz
#   SKIP_BUILD=1 scripts/linux_tarball.sh  # reuse target/release/dostoevsky
set -euo pipefail
cd "$(dirname "$0")/.."

ID=app.dostoevsky.Dostoevsky
ARCH="$(uname -m)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
OUT=target/bundle
NAME="dostoevsky-$VERSION-linux-$ARCH"
STAGE="target/linux-tarball/$NAME"
TARBALL="$OUT/$NAME.tar.gz"
BIN=target/release/dostoevsky

if [ "${SKIP_BUILD:-0}" != 1 ] || [ ! -x "$BIN" ]; then
  FEATURES=""
  [ "${UPDATES:-}" = 1 ] && FEATURES=updates
  cargo build --release --locked -p dostoevsky ${FEATURES:+--features "$FEATURES"}
fi

rm -rf "$STAGE"
mkdir -p \
  "$STAGE/bin" \
  "$STAGE/share/applications" \
  "$STAGE/share/icons/hicolor/256x256/apps" \
  "$STAGE/share/icons/hicolor/512x512/apps" \
  "$STAGE/share/icons/hicolor/scalable/apps" \
  "$STAGE/share/doc/dostoevsky" \
  "$OUT"

install -m 755 "$BIN" "$STAGE/bin/dostoevsky"
strip "$STAGE/bin/dostoevsky" || true
install -m 755 "$STAGE/bin/dostoevsky" "$OUT/dostoevsky"

install -m 644 "packaging/linux/$ID.desktop" "$STAGE/share/applications/$ID.desktop"
install -m 644 "packaging/linux/icon-256.png" "$STAGE/share/icons/hicolor/256x256/apps/$ID.png"
install -m 644 "packaging/linux/icon-512.png" "$STAGE/share/icons/hicolor/512x512/apps/$ID.png"
install -m 644 "packaging/icon.svg" "$STAGE/share/icons/hicolor/scalable/apps/$ID.svg"
cp LICENSE NOTICE crates/app/assets/fonts/OFL-*.txt "$STAGE/share/doc/dostoevsky/"

cat > "$STAGE/install.sh" <<'INSTALL'
#!/usr/bin/env bash
set -euo pipefail
here="$(dirname "$(readlink -f "$0")")"
ID=app.dostoevsky.Dostoevsky
PREFIX="${PREFIX:-$HOME/.local}"

install -Dm755 "$here/bin/dostoevsky" "$PREFIX/bin/dostoevsky"
install -Dm644 "$here/share/icons/hicolor/256x256/apps/$ID.png" "$PREFIX/share/icons/hicolor/256x256/apps/$ID.png"
install -Dm644 "$here/share/icons/hicolor/512x512/apps/$ID.png" "$PREFIX/share/icons/hicolor/512x512/apps/$ID.png"
install -Dm644 "$here/share/icons/hicolor/scalable/apps/$ID.svg" "$PREFIX/share/icons/hicolor/scalable/apps/$ID.svg"
mkdir -p "$PREFIX/share/applications"
sed "s|^Exec=dostoevsky|Exec=$PREFIX/bin/dostoevsky|" \
  "$here/share/applications/$ID.desktop" > "$PREFIX/share/applications/$ID.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$PREFIX/share/applications" || true
fi
echo "Installed Dostoevsky to $PREFIX/bin/dostoevsky"
INSTALL
chmod 755 "$STAGE/install.sh"

tar -C "target/linux-tarball" -czf "$TARBALL" "$NAME"
echo "$TARBALL"
