#!/usr/bin/env bash
# docker run --rm -v "$PWD":/src ubuntu:24.04 /src/packaging/linux/build.sh
set -euo pipefail

nfpm=2.49.2
nfpm_sha256=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
runtime=20251108
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

src=$(cd "$(dirname "$0")/../.." && pwd)
source "$src/packaging/arch/PKGBUILD"

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
    build-essential ca-certificates clang cmake curl git pkg-config rustup \
    libwayland-dev libxkbcommon-dev libegl-dev libgl-dev \
    patchelf squashfs-tools xclip xdotool wl-clipboard

download() {
    curl -fsSL --retry 3 -o "$2" "https://github.com/$1"
    echo "$3  $2" | sha256sum -c
}
mkdir -p /build/tools
download "goreleaser/nfpm/releases/download/v$nfpm/nfpm_${nfpm}_Linux_x86_64.tar.gz" \
    /build/tools/nfpm.tar.gz "$nfpm_sha256"
download "AppImage/type2-runtime/releases/download/$runtime/runtime-x86_64" \
    /build/tools/runtime "$runtime_sha256"
tar -xzf /build/tools/nfpm.tar.gz -C /build/tools nfpm

mkdir "/build/$_reponame-$pkgver"
cd "/build/$_reponame-$pkgver"
tar -C "$src" --exclude=./target --exclude=./dist --exclude=./.git -c . | tar -x --no-same-owner

rustup toolchain install --no-self-update --profile minimal "$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml)"
cargo build --locked --release --package kingsmerchant

# The Arch recipe holds the one list of files to ship.
root=/build/root
(cd /build && pkgdir=$root package)
install -Dm644 /usr/share/common-licenses/GPL-3 "$root/usr/share/licenses/kingsmerchant/GPL-3.0.txt"

GLIBC=$(objdump -T "$root/usr/bin/kingsmerchant" | grep -oP '\(GLIBC_\K[0-9.]+' | sort -V | tail -1)
export GLIBC VERSION=$pkgver
echo "The binary needs glibc $GLIBC"

mkdir /build/dist
for format in deb rpm; do
    /build/tools/nfpm package -f packaging/linux/nfpm.yaml -p "$format" -t /build/dist
done

app=/build/AppDir
cp -R "$root" "$app"
install -m755 packaging/linux/AppRun "$app"
ln -s usr/share/applications/kingsmerchant.desktop usr/share/icons/hicolor/scalable/apps/kingsmerchant.svg "$app"
ln -s kingsmerchant.svg "$app/.DirIcon"

tools=(/usr/bin/xclip /usr/bin/xdotool /usr/bin/wl-paste)
mapfile -t libs < <(ldd /usr/bin/xclip /usr/bin/xdotool | awk '$2 == "=>" { print $3 }' |
    grep -vE '/lib(c|m)\.so' | sort -u)
rm -r "$app/usr/lib"
mkdir "$app/usr/lib"
cp -L "${tools[@]}" "$app/usr/bin"
cp -L "${libs[@]}" "$app/usr/lib"
# DT_RPATH also covers the libraries' own dependencies; DT_RUNPATH does not.
patchelf --force-rpath --set-rpath "\$ORIGIN/../lib" "$app"/usr/bin/{xclip,xdotool}

licenses=$app/usr/share/licenses/bundled
mkdir "$licenses"
for package in $(realpath "${tools[@]}" "${libs[@]}" | xargs dpkg -S | cut -d: -f1 | sort -u); do
    cp "/usr/share/doc/$package/copyright" "$licenses/$package.txt"
    dpkg-query -W -f "\${Package}: https://launchpad.net/ubuntu/+source/\${source:Package}/\${source:Version}\n" \
        "$package" | sort -u >> "$licenses/SOURCES.txt"
done
grep -ohP '/usr/share/common-licenses/\K[A-Z][A-Za-z]*(-[0-9.]*[0-9])?' "$licenses"/*.txt | sort -u |
    while read -r name; do cp "/usr/share/common-licenses/$name" "$licenses"; done

mksquashfs "$app" /build/app.squashfs -root-owned -noappend -quiet -comp zstd -Xcompression-level 22 -b 1M
appimage=/build/dist/kingsmerchant-$pkgver-x86_64.AppImage
cat /build/tools/runtime /build/app.squashfs > "$appimage"
chmod 755 "$appimage"

mkdir -p "$src/dist"
cp /build/dist/* "$src/dist"
chown -R --reference="$src/Cargo.toml" "$src/dist"
