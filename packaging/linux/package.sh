#!/bin/sh
# Packs a release build into:
#   - dist/crepuscolo-<version>-linux-x86_64.tar.gz (+ .sha256)
#   - dist/crepuscolo_<version>_amd64.deb (+ .sha256)
# Run from the repository root after `cargo build --release -p rustcord --bin crepuscolo`.
set -eu

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name="crepuscolo-$version-linux-x86_64"
stage="dist/$name"

mkdir -p dist
rm -rf "$stage"
mkdir -p "$stage/icons"

install -m 755 target/release/crepuscolo "$stage/crepuscolo"
install -m 644 apps/rustcord/assets/icon-256.png "$stage/crepuscolo.png"
for sz in 16 24 32 48 64 128 256; do
    install -m 644 "apps/rustcord/assets/icons/icon-${sz}.png" "$stage/icons/icon-${sz}.png"
done
install -m 644 packaging/linux/crepuscolo.desktop "$stage/crepuscolo.desktop"
install -m 755 packaging/linux/install.sh "$stage/install.sh"
install -m 644 LICENSE "$stage/LICENSE"
install -m 644 THIRD_PARTY_NOTICES.md "$stage/THIRD_PARTY_NOTICES.md"

tar -C dist -czf "dist/$name.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
rm -rf "$stage"
echo "dist/$name.tar.gz"

# Build optional Debian/Ubuntu/Zorin .deb package if dpkg-deb is present
if command -v dpkg-deb >/dev/null 2>&1; then
    deb_name="crepuscolo_${version}_amd64"
    deb_root="dist/.deb-stage-$deb_name"
    rm -rf "$deb_root"
    mkdir -p "$deb_root/DEBIAN" \
             "$deb_root/usr/bin" \
             "$deb_root/usr/share/applications" \
             "$deb_root/usr/share/doc/crepuscolo"

    install -m 755 target/release/crepuscolo "$deb_root/usr/bin/crepuscolo"
    install -m 644 packaging/linux/crepuscolo.desktop "$deb_root/usr/share/applications/crepuscolo.desktop"
    install -m 644 LICENSE "$deb_root/usr/share/doc/crepuscolo/LICENSE"
    install -m 644 THIRD_PARTY_NOTICES.md "$deb_root/usr/share/doc/crepuscolo/THIRD_PARTY_NOTICES.md"

    for sz in 16 24 32 48 64 128 256; do
        mkdir -p "$deb_root/usr/share/icons/hicolor/${sz}x${sz}/apps"
        install -m 644 "apps/rustcord/assets/icons/icon-${sz}.png" \
            "$deb_root/usr/share/icons/hicolor/${sz}x${sz}/apps/crepuscolo.png"
    done

    installed_kb=$(du -sk "$deb_root/usr" | awk '{print $1}')
    cat > "$deb_root/DEBIAN/control" <<EOF
Package: crepuscolo
Version: ${version}
Section: net
Priority: optional
Architecture: amd64
Installed-Size: ${installed_kb}
Depends: libc6 (>= 2.35), libgtk-3-0t64 | libgtk-3-0, libwebkit2gtk-4.1-0, libasound2t64 | libasound2, libdbus-1-3, libssl3t64 | libssl3, libglib2.0-0t64 | libglib2.0-0
Recommends: pipewire-audio-client-libraries | pulseaudio-utils, gstreamer1.0-pipewire, gstreamer1.0-plugins-base, gstreamer1.0-plugins-base-apps, gstreamer1.0-plugins-good, gstreamer1.0-libav, gstreamer1.0-tools, xdg-desktop-portal, libnotify-bin, hunspell-en-us | hunspell-dictionary
Maintainer: crepuscolohh <288745276+crepuscolohh@users.noreply.github.com>
Homepage: https://github.com/crepuscolohh/crepuscolo
Description: Native Discord client written in Rust
 Chat, voice and video calls, screen sharing, themes and plugins without
 Electron or a browser engine. Based on RustCord. Unofficial: not made or
 endorsed by Discord.
EOF

    cat > "$deb_root/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
EOF
    chmod 755 "$deb_root/DEBIAN/postinst"

    cat > "$deb_root/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t /usr/share/icons/hicolor >/dev/null 2>&1 || true
EOF
    chmod 755 "$deb_root/DEBIAN/postrm"

    dpkg-deb --root-owner-group -Zxz --build "$deb_root" "dist/${deb_name}.deb"
    (cd dist && sha256sum "${deb_name}.deb" > "${deb_name}.deb.sha256")
    rm -rf "$deb_root"
    echo "dist/${deb_name}.deb"
fi
