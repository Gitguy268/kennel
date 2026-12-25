#!/bin/bash
# Builds the Windows engine: QEMU for 64-bit Intel and AMD computers.
#   Run it in an MSYS2 UCRT64 shell. It needs these packages, each with mingw-w64-ucrt-x86_64- in
#   front: gcc ninja pkgconf python glib2 pixman libpng zstd libslirp virglrenderer angleproject
#   libepoxy SDL2 dtc spice-protocol meson python-yaml; and also: bison flex diffutils patch make git
#   engine/build-windows.sh [work folder]    ->  <work folder>/kennel-engine-windows-x64.tar.gz
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=${1:-$PWD/engine-build}
out=$work/kennel-engine
mkdir -p "$work" && cd "$work"
QEMU=qemu-11.2.0
[ -f $QEMU.tar.xz ] || curl -fL --retry 3 -sS -O https://download.qemu.org/$QEMU.tar.xz
echo "baae6eac4a6dbeffaff194e23f0fe7f72514480071bb2d0f0e9b70c3b4aaded5  $QEMU.tar.xz" | sha256sum -c -
# Links to files that come later in the archive can't be made on Windows, so a second run adds those.
# The firmware sources in roms are not needed: QEMU comes with the finished firmware.
[ -d $QEMU ] || tar xf $QEMU.tar.xz --exclude=$QEMU/roms 2> /dev/null || tar xf $QEMU.tar.xz --exclude=$QEMU/roms --skip-old-files || true
apply() { tr -d '\r' < "$here/patches/$2.patch" | patch -sp1 -d "$1" && touch "$1/.$2"; }

# The virglrenderer of MSYS2 without the patch loses all text of Flutter apps.
VIRGL=virglrenderer-1.3.0
if [ ! -d $VIRGL ]; then
  git init -q $VIRGL
  git -C $VIRGL fetch -q --depth 1 https://gitlab.freedesktop.org/virgl/virglrenderer.git ca50e008863837e094747a69974dde3ae148aeaa
  git -C $VIRGL -c advice.detachedHead=false -c core.autocrlf=false checkout -q FETCH_HEAD
  sed -i '/sys\/ioccom.h/d' $VIRGL/src/drm/drm-uapi/drm.h # Windows has no such file
fi
[ -f $VIRGL/.virgl-integers ] || apply $VIRGL virgl-integers
[ -f $VIRGL/build/build.ninja ] || meson setup $VIRGL/build $VIRGL --buildtype=release -Dtests=false > virgl.log 2>&1 || { tail -40 virgl.log; exit 1; }
ninja -C $VIRGL/build >> virgl.log 2>&1 || { grep -A15 -m3 "FAILED\|error:" virgl.log; exit 1; }

cd $QEMU
[ -f .sdl-mouse ] || apply . sdl-mouse
[ -f build/build.ninja ] || ./configure --target-list=x86_64-softmmu --without-default-features \
  --enable-whpx --enable-tcg --enable-system --enable-tools --enable-sdl --enable-opengl --enable-virglrenderer --enable-slirp \
  --enable-pixman --enable-png --enable-dsound --enable-spice-protocol --enable-zstd --enable-vdi --enable-vhdx --enable-vmdk --enable-vpc \
  --enable-fdt=system --disable-docs --disable-werror --with-pkgversion=Kennel > ../configure.log 2>&1 || { tail -60 ../configure.log; exit 1; }
grep -E "WHPX|virglrenderer|OpenGL|SDL support|slirp|dsound" ../configure.log || true
date +"Building since %T"
ninja -C build qemu-system-x86_64.exe qemu-img.exe > ../qemu.log 2>&1 || { grep -A15 -m3 "FAILED\|error:" ../qemu.log; exit 1; }
date +"Built at %T"

rm -rf "$out" && mkdir -p "$out/share" "$out/licences"
cp build/qemu-system-x86_64.exe build/qemu-img.exe "$out/"
strip "$out"/*.exe
bunzip2 -kc pc-bios/edk2-x86_64-code.fd.bz2 > "$out/share/edk2-x86_64-code.fd"
cp pc-bios/{bios-256k.bin,kvmvapic.bin,linuxboot_dma.bin,vgabios-stdvga.bin,vgabios-virtio.bin,vgabios-ramfb.bin,efi-virtio.rom,efi-e1000.rom,efi-e1000e.rom} "$out/share/"

# Every library that is not part of Windows. ANGLE and SDL3 are loaded by name, so ldd does not see them.
cp /ucrt64/bin/{libEGL,libGLESv2,SDL3}.dll "$out/"
cp "$(find "$work/$VIRGL/build" -name libvirglrenderer-1.dll | head -1)" "$out/"
strip "$out/libvirglrenderer-1.dll"
copy_libraries() { ldd "$1" | awk '/\/ucrt64\/bin\//{print $3}' | while read -r lib; do [ -f "$out/$(basename "$lib")" ] || cp "$lib" "$out/"; done; }
for f in "$out"/*.exe "$out"/{libEGL,libGLESv2,SDL3}.dll; do copy_libraries "$f"; done

cp COPYING "$out/licences/QEMU-GPL-2.0.txt"
cp COPYING.LIB "$out/licences/LGPL-2.1.txt"
cp pc-bios/edk2-licenses.txt "$out/licences/"
cp "$here/SOURCES.md" "$out/licences/"
{
  echo "Libraries from MSYS2 (https://packages.msys2.org). Each page links to the source and the build recipe."
  for f in "$out"/*.dll; do pacman -Qo "/ucrt64/bin/$(basename "$f")" | sed 's/.* is owned by //'; done | sort -u
} > "$out/licences/MSYS2-packages.txt"
for p in $(awk 'NR>1{print $1}' "$out/licences/MSYS2-packages.txt"); do
  name=${p#mingw-w64-ucrt-x86_64-}
  [ -d "/ucrt64/share/licenses/$name" ] && cp -r "/ucrt64/share/licenses/$name" "$out/licences/" || echo "$name: no licence folder in the package"
done
(cd "$work" && tar czf kennel-engine-windows-x64.tar.gz kennel-engine && ls -lh kennel-engine-windows-x64.tar.gz)

# It has to work without MSYS2 around it. Windows waits for a click when a library is missing, so look for those first.
missing=$(cd "$out" && for f in *.exe *.dll; do objdump -p "$f" | awk -v f="$f" '/DLL Name:/{print $3, f}'; done | sort -u | while read -r lib by; do
  case "${lib,,}" in api-ms-*|ext-ms-*) continue;; esac
  [ -f "$lib" ] || [ -n "$(find /c/Windows/System32 -maxdepth 1 -iname "$lib" -print -quit)" ] || echo "$by needs $lib"
done)
[ -z "$missing" ] || { echo "$missing"; exit 1; }
cd "$out"
for test in --version "-accel help" "-display help"; do
  timeout 60 env PATH=/c/Windows/System32:/c/Windows ./qemu-system-x86_64.exe $test < /dev/null || { echo "qemu-system-x86_64 $test ended with $?"; exit 1; }
done
# What qemu.rs asks for has to be in it.
./qemu-system-x86_64.exe -chardev help | grep qemu-vdagent > /dev/null || { echo "The clipboard is missing"; exit 1; }
./qemu-system-x86_64.exe -audiodev help | grep dsound > /dev/null || { echo "The sound is missing"; exit 1; }
