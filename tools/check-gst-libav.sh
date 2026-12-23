#!/usr/bin/env bash
set -euo pipefail
plugin=$(realpath "${1:-media/bin/libgstlibav.so}")
dynamic=$(readelf -d "$plugin")
if grep -Eq 'NEEDED.*lib(av(codec|format|util|filter|device)|sw(resample|scale)|postproc)\.so' <<<"$dynamic"; then
  echo "gst-libav must not require the device's FFmpeg libraries" >&2
  exit 1
fi
# A system plugin or warm registry must not mask an unloadable release binary.
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
ln -s "$plugin" "$tmp/libgstlibav.so"
export GST_PLUGIN_PATH_1_0="$tmp" GST_PLUGIN_SYSTEM_PATH_1_0="" GST_REGISTRY_1_0="$tmp/registry.bin"
for element in avdec_aac avdec_alac avdec_h264 avdec_h265; do
  gst-inspect-1.0 "$element" >/dev/null
done
