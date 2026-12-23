#!/usr/bin/env bash
# Private CLI for recording and casting. Keep GPL codecs out of gst-libav.
set -euo pipefail
base=$(cd -- "$(dirname -- "$0")/.." && pwd)
src="$base/media/source"
build="$src/ffmpeg-cli"
prefix="$build/install"
jobs=${FRAMELY_BUILD_JOBS:-4}
mkdir -p "$base/media/bin" "$build"/{x264,x265,opus,vpx,ffmpeg}
cmake -S "$src/x265_4.1/source" -B "$build/x265" -DCMAKE_INSTALL_PREFIX="$prefix" \
  -DCMAKE_BUILD_TYPE=Release -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_LIBNUMA=OFF \
  -DENABLE_SVE=OFF -DENABLE_SVE2=OFF -DENABLE_NEON_I8MM=OFF
cmake --build "$build/x265" -j"$jobs"
cmake --install "$build/x265"
(
  cd "$build/x264"
  "$src/x264-0.164.3108+git31e19f9/configure" --prefix="$prefix" --enable-static --disable-cli --disable-opencl
  make -j"$jobs"
  make install
)
(
  cd "$build/opus"
  "$src/opus-1.5.2/configure" --prefix="$prefix" --disable-shared --enable-static --disable-doc --disable-extra-programs
  make -j"$jobs"
  make install
)
(
  cd "$build/vpx"
  "$src/libvpx-1.15.0/configure" --prefix="$prefix" --target=arm64-linux-gcc \
    --disable-shared --enable-static --disable-examples --disable-tools --disable-docs \
    --disable-unit-tests --disable-vp9 --disable-vp8-decoder
  make -j"$jobs"
  make install
)
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
cd "$build/ffmpeg"
"$src/ffmpeg-7.1.5/configure" --prefix=/usr --disable-debug --disable-doc --disable-autodetect \
  --disable-shared --enable-static --disable-everything --enable-gpl --enable-ffmpeg --enable-ffprobe \
  --enable-libx264 --enable-libx265 --enable-libvpx --enable-libopus --enable-libpulse --enable-zlib \
  --extra-libs="-lstdc++ -lm -lpthread" --enable-network --enable-protocol=file,pipe,tcp,udp,rtp \
  --enable-indev=lavfi,v4l2,pulse --enable-demuxer=rtsp,rtp,sdp,h264,hevc,mov,ogg,rawvideo \
  --enable-parser=h264,hevc,opus,aac,mjpeg,vp8 --enable-decoder=h264,hevc,opus,aac,mjpeg,rawvideo,wrapped_avframe,pcm_s16le,vp8 \
  --enable-encoder=libx264,libx265,libvpx_vp8,libopus,aac,png,pcm_s16le,rawvideo,wrapped_avframe \
  --enable-muxer=rtsp,rtp,mp4,mov,image2pipe,rawvideo,pcm_s16le,null,framemd5,framecrc,h264,hevc,ogg \
  --enable-bsf=setts,hevc_metadata,h264_mp4toannexb,hevc_mp4toannexb,aac_adtstoasc,extract_extradata \
  --enable-filter=aresample,aformat,format,null,anull,scale,pad,fps,amix,asetpts,testsrc2,smptebars,sine
make -j"$jobs" ffmpeg ffprobe
install -m 755 ffmpeg "$base/media/bin/ffmpeg"
