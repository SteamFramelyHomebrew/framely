#!/usr/bin/env bash
set -euo pipefail
cli=$(realpath "${1:-media/bin/ffmpeg}")
[[ -x $cli ]] || { echo "Missing bundled FFmpeg: $cli" >&2; exit 1; }
dynamic=$(readelf -d "$cli")
if grep -Eq 'NEEDED.*lib(av(codec|format|util|filter|device)|sw(resample|scale)|postproc|vpx|opus|x26[45])\.so' <<<"$dynamic"; then
  echo 'Bundled FFmpeg must not load external FFmpeg or codec libraries' >&2
  exit 1
fi
version=$("$cli" -version)
[[ $version == 'ffmpeg version 7.1.5 '* ]] || { echo 'Unexpected bundled FFmpeg version' >&2; exit 1; }
check_features() {
  local listing item
  listing=$("$cli" -hide_banner "-$1" 2>&1)
  shift
  for item in "$@"; do
    grep -Eq "(^|[[:space:],])$item([[:space:],]|$)" <<<"$listing" || {
      echo "Missing FFmpeg feature: $item" >&2; exit 1;
    }
  done
}
check_features encoders libx264 libx265 libvpx libopus aac png
check_features decoders h264 hevc opus pcm_s16le
check_features demuxers rtsp h264 hevc pulse v4l2
check_features muxers rtsp mp4 image2pipe
check_features bsfs setts hevc_metadata
check_features filters asetpts amix fps scale pad format
# Exercise the packaged codecs, including audio conversion and fragmented MP4.
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
"$cli" -nostdin -v error -f lavfi -i testsrc2=size=320x240:rate=60 \
  -f lavfi -i sine=frequency=440:sample_rate=48000 -t 1 -c:v libx264 -preset ultrafast \
  -c:a aac -movflags +frag_keyframe+empty_moov+default_base_moof "$tmp/test.mp4"
"$cli" -nostdin -v error -xerror -i "$tmp/test.mp4" -map 0:v -map 0:a -f null -
