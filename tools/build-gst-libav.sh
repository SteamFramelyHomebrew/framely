#!/usr/bin/env bash
set -euo pipefail
base=$(cd -- "$(dirname -- "$0")/.." && pwd)
cd "$base"
# Keep the decoder ABI private to gst-libav. SteamOS may replace its FFmpeg
# shared libraries independently of Framely.
jobs=${FRAMELY_BUILD_JOBS:-4}
build="$base/media/source/ffmpeg-static"
mkdir -p "$build" media/bin
(
  cd "$build"
  ../ffmpeg-7.1.5/configure --prefix="$build/install" \
    --enable-static --disable-shared --enable-pic --disable-autodetect \
    --disable-programs --disable-doc --disable-debug --disable-network \
    --disable-avdevice --disable-encoders --disable-muxers --disable-protocols \
    --disable-filters --enable-filter=buffer,buffersink,yadif
  make -j"$jobs"
  make install
)
export PKG_CONFIG_PATH="$build/install/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
# Don't reuse a Meson dependency cache from a system-linked build.
meson setup media/source/gst-libav-static-build media/source/gst-libav-1.24.13 \
  --prefix=/usr --libdir=lib --buildtype=release --wrap-mode=nofallback -Dtests=disabled -Ddoc=disabled
ninja -C media/source/gst-libav-static-build -j"$jobs"
DESTDIR="$base/media/source/gst-libav-install" meson install -C media/source/gst-libav-static-build --no-rebuild
cp media/source/gst-libav-install/usr/lib/gstreamer-1.0/libgstlibav.so media/bin/
cp media/source/gst-libav-1.24.13/COPYING media/bin/LICENSE.gst-libav
