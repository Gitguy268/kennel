#!/bin/bash
# Builds the Mac engine: QEMU with an OpenGL window, for Apple silicon.
#   engine/build-mac.sh [work folder]    ->  <work folder>/kennel-engine-macos-arm64.tar.gz
# Needs: Command Line Tools, brew install glib pixman libpng zstd pkgconf ninja
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-$HOME/Library/Caches/kennel-engine}
out=$work/kennel-engine
mkdir -p "$work/get" "$work/src" && cd "$work"

# fetch <sha256> <url> <folder in the archive>
fetch() {
  local file=get/${1:0:12}-$(basename "$2")
  [ -f "$file" ] || curl -fL --retry 6 --retry-all-errors --retry-delay 15 -sS -o "$file" "$2" || { echo "No download: $2" >&2; exit 1; }
  echo "$1  $file" | shasum -a 256 -c - > /dev/null || { rm -f "$file"; echo "Wrong checksum: $2" >&2; exit 1; }
  [ -d "src/$3" ] || tar xf "$file" -C src
}
# checkout <commit> <repository> <folder>: for a site that shows build servers a robot check instead of the file
checkout() {
  [ -d "src/$3" ] && return
  git init -q "src/$3" && git -C "src/$3" fetch -q --depth 1 "$2" "$1" && git -C "src/$3" -c advice.detachedHead=false checkout -q "$1"
  git -C "src/$3" archive --prefix="$3/" "$1" | gzip > "get/$3.tar.gz"
}
QEMU=qemu-11.2.0 VIRGL=virglrenderer-1.3.0 SLIRP=libslirp-v4.9.8
EPOXY=libepoxy-d1f952c4565c389d82fd1657153e84e050f35b27
SPICE=spice-protocol-0.14.5
EGL=EGL-Registry-aa39a34729e6d20b0b982e279c351976a5c91075
fetch baae6eac4a6dbeffaff194e23f0fe7f72514480071bb2d0f0e9b70c3b4aaded5 https://download.qemu.org/$QEMU.tar.xz $QEMU
checkout ca50e008863837e094747a69974dde3ae148aeaa https://gitlab.freedesktop.org/virgl/virglrenderer.git $VIRGL
checkout 73e7e5f592966de8cda3479869328c3dd7a13ef8 https://gitlab.freedesktop.org/slirp/libslirp.git $SLIRP
fetch baf58449f6e89d19f475899ad5fb9196fdc46c03cc53233f4e39cf2978f9cff7 https://www.spice-space.org/download/releases/$SPICE.tar.xz $SPICE
fetch a6f08482749647394c36963c030ba97710ef49355677a1564e7d6c1211d628d5 https://github.com/anholt/libepoxy/archive/${EPOXY#libepoxy-}.tar.gz $EPOXY
fetch 30de85cedb5be74632ac283c9a645705016e2779845fc4e15d8bea0dd0ad44c4 https://github.com/KhronosGroup/EGL-Registry/archive/${EGL#EGL-Registry-}.tar.gz $EGL
# ANGLE (OpenGL ES on Metal) comes from Electron's own build.
# shortcut: Electron 43 is the last one with separate ANGLE files, and gets fixes until 2027-01-05. Build ANGLE in CI after that.
angle=get/electron-v43.10.1-darwin-arm64.zip
[ -f $angle ] || curl -fL --retry 3 -sS -o $angle https://github.com/electron/electron/releases/download/v43.10.1/${angle#get/}
echo "6f5c559b4ff713dbb87b38c28b128a2f26b824041bf1188ea8fa41f5188598ba  $angle" | shasum -a 256 -c - > /dev/null

[ -x venv/bin/meson ] || { python3 -m venv venv && venv/bin/pip -q install meson==1.12.0 pyyaml==6.0.3; }
export PATH=$work/venv/bin:$PATH MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-$(sw_vers -productVersion | cut -d. -f1).0}
export PKG_CONFIG_PATH=$work/deps/lib/pkgconfig:$work/deps/share/pkgconfig
build() { # build <source folder> <meson options...>
  local s=$1; shift
  [ -f "src/$s/.done" ] && return
  rm -rf "src/$s/build"
  meson setup "src/$s/build" "src/$s" --prefix="$work/deps" --libdir=lib --buildtype=release -Ddefault_library=static "$@" > "src/$s.log" 2>&1 \
    && meson install -C "src/$s/build" >> "src/$s.log" 2>&1 || { tail -40 "src/$s.log"; exit 1; }
  touch "src/$s/.done"
}
mkdir -p deps/include && cp -R "src/$EGL/api/EGL" "src/$EGL/api/KHR" deps/include/
build $SLIRP
build $SPICE
build $EPOXY -Degl=yes -Dglx=no -Dx11=false -Dtests=false "-Dc_args=-I$work/deps/include"
[ -f src/$VIRGL/.patched ] || { patch -sp1 -d src/$VIRGL < "$here/patches/virgl-integers.patch"; touch src/$VIRGL/.patched; }
build $VIRGL -Dplatforms=egl -Dtests=false "-Dc_args=-I$work/deps/include"

cd "src/$QEMU"
[ -f .patched ] || { for p in cocoa-opengl cocoa-frames screenshot ramfb cocoa-window; do patch -sp1 < "$here/patches/$p.patch"; done; touch .patched; }
if [ ! -f build/build.ninja ]; then
  ./configure --target-list=aarch64-softmmu,x86_64-softmmu --without-default-features \
    --enable-hvf --enable-tcg --enable-system --enable-tools --enable-cocoa --enable-opengl --enable-virglrenderer --enable-slirp \
    --enable-pixman --enable-png --enable-coreaudio --enable-spice-protocol --enable-zstd --enable-vdi --enable-vhdx --enable-vmdk --enable-vpc \
    --enable-fdt=internal --disable-docs --disable-werror --prefix=/kennel --with-pkgversion=Kennel \
    --extra-cflags="-I$work/deps/include" --extra-ldflags="-Wl,-rpath,@executable_path/../lib" > ../qemu-configure.log 2>&1 || { tail -40 ../qemu-configure.log; exit 1; }
fi
ninja -C build > ../qemu.log 2>&1 || { grep -A15 -m3 "FAILED\|error:" ../qemu.log; exit 1; }
cd "$work"

rm -rf "$out" && mkdir -p "$out/bin" "$out/lib" "$out/share/qemu" "$out/licences"
q=src/$QEMU
cp $q/build/qemu-system-aarch64-unsigned "$out/bin/qemu-system-aarch64"
cp $q/build/qemu-system-x86_64-unsigned "$out/bin/qemu-system-x86_64"
cp $q/build/qemu-img "$out/bin/"
cp $q/build/pc-bios/edk2-{aarch64-code,aarch64-vars,x86_64-code}.fd "$out/share/qemu/"
(cd $q/pc-bios && cp bios-256k.bin kvmvapic.bin linuxboot_dma.bin vgabios-{stdvga,virtio,ramfb}.bin efi-{virtio,e1000,e1000e}.rom "$out/share/qemu/")
unzip -qjo $angle '*/libEGL.dylib' '*/libGLESv2.dylib' -d "$out/lib"
unzip -qjo $angle LICENSES.chromium.html -d "$out/licences"

# Copies every library that is not part of macOS, and points the programs at the copies.
relocate() {
  local lib name
  for lib in $(otool -L "$1" | awk 'NR>1{print $1}' | grep -E '^(/opt/homebrew|/usr/local|@rpath|@loader_path)' || true); do
    name=$(basename "$lib")
    [ "$name" = "$(basename "$1")" ] && continue
    if [ ! -f "$out/lib/$name" ]; then
      [ -f "$lib" ] || lib=$(find /opt/homebrew/opt/*/lib -maxdepth 1 -name "$name" | head -1)
      cp "$lib" "$out/lib/$name" && chmod u+w "$out/lib/$name"
      install_name_tool -id "@rpath/$name" "$out/lib/$name"
      relocate "$out/lib/$name"
    fi
    install_name_tool -change "$(otool -L "$1" | awk 'NR>1{print $1}' | grep "/$name$" | head -1)" "@rpath/$name" "$1"
  done
}
for f in "$out"/bin/*; do relocate "$f" 2>/dev/null; strip -Sx "$f" 2>/dev/null; done
otool -l "$out/bin/qemu-img" | grep -q @executable_path || install_name_tool -add_rpath @executable_path/../lib "$out/bin/qemu-img"
codesign -f -s - "$out"/lib/*.dylib 2>/dev/null
codesign -f -s - "$out/bin/qemu-img" 2>/dev/null
for a in aarch64 x86_64; do codesign -f -s - --entitlements $q/accel/hvf/entitlements.plist "$out/bin/qemu-system-$a" 2>/dev/null; done
if otool -L "$out"/bin/* "$out"/lib/*.dylib | grep -E '^\s+/(opt|usr/local)'; then echo "Still points outside the engine" >&2; exit 1; fi

cp $q/COPYING "$out/licences/QEMU-GPL-2.0.txt"
cp $q/COPYING.LIB "$out/licences/LGPL-2.1.txt"
cp $q/pc-bios/edk2-licenses.txt "$out/licences/"
cp src/$VIRGL/COPYING "$out/licences/virglrenderer.txt"
cp src/$SLIRP/COPYRIGHT "$out/licences/libslirp.txt"
cp src/$EPOXY/COPYING "$out/licences/libepoxy.txt"
cp "$here/SOURCES.md" "$out/licences/"
tar czf kennel-engine-macos-arm64.tar.gz kennel-engine
ls -lh kennel-engine-macos-arm64.tar.gz
