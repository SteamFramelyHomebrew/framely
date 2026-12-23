#!/usr/bin/env bash
set -euo pipefail
base=$(cd -- "$(dirname -- "$0")/.." && pwd)
cd "$base"
cef=$(realpath "$1")
export CARGO_HOME=${CARGO_HOME:-/tmp/framely-cargo}
export npm_config_cache=${npm_config_cache:-/tmp/framely-npm-cache}
cargo build --release --locked
npm ci --no-audit --no-fund
npm run build
bash tools/build-native.sh "$cef"
if [[ ${FRAMELY_USE_PREBUILT_MEDIA:-0} == 1 ]]; then
  if [[ ${FRAMELY_REBUILD_CAPTURE_ONLY:-0} == 1 ]]; then
    [[ -z $(git status --porcelain -- media ':!media/capture') ]] || { echo 'Non-capture media sources changed; rebuild all media.' >&2; exit 1; }
    FRAMELY_CAPTURE_ONLY=1 bash tools/build-media.sh
  else
    [[ -z $(git status --porcelain -- media) ]] || { echo 'Media sources changed; rebuild media.' >&2; exit 1; }
  fi
  for file in media/bin/ffmpeg media/bin/framely-panel-grab media/bin/framely-capture media/bin/mediamtx media/bin/uxplay media/bin/framely-receiver media/bin/libgstframely.so media/bin/libgstlibav.so media/bin/LICENSE media/bin/LICENSE.uxplay media/bin/LICENSE.gst-libav media/bin/LICENSE.llhttp media/bin/LICENSE.gst-good media/bin/libgstlevel.so media/bin/libgstpulseaudio.so media/bin/libgstvideofilter.so media/bin/libgstisomp4.so media/bin/libgstsoup.so media/bin/libgstadaptivedemux2.so media/bin/libgstaudioparsers.so; do
    [[ -s $file ]] || { echo "Missing prebuilt media: $file" >&2; exit 1; }
  done
else
  bash tools/build-media.sh
fi
bash tools/check-ffmpeg.sh
bash tools/check-gst-libav.sh
binary=${CARGO_TARGET_DIR:-target}/release/framely
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
q2f_java=${Q2F_JAVA_HOME:-target/quest-conversion-jre}
q2f_cli=${Q2F_CLI_JAR:-target/overportcli-1.2.3-all.jar}
q2f_libraries=${Q2F_LIBRARIES_ZIP:-target/overport-libraries-3.4.3-23204ea.zip}
q2f_license=${Q2F_LICENSE:-target/overport-source/LICENSE}
q2f_source=${Q2F_SOURCE_ARCHIVE:-target/q2f-source.tar.gz}
framebridge_source=${Q2F_FRAMEBRIDGE_SOURCE:-target/q2f-framebridge/source.tar.gz}
framebridge_arm64=${Q2F_FRAMEBRIDGE_ARM64:-target/q2f-framebridge/artifacts/arm64-v8a/libopenxr_loader_generic.so}
framebridge_arm32=${Q2F_FRAMEBRIDGE_ARM32:-target/q2f-framebridge/artifacts/armeabi-v7a/libopenxr_loader_generic.so}
build_id="$version-$(find "$binary" target/native media/bin ui/dist sdk templates/plugin examples/showcase packaging tools docs assets/branding assets/search README.md README.zh-CN.md LICENSE "$q2f_java" "$q2f_cli" "$q2f_libraries" "$q2f_license" "$q2f_source" "$framebridge_source" "$framebridge_arm64" "$framebridge_arm32" -type f ! -path '*/__pycache__/*' -print0 | sort -z | xargs -0 sha256sum | sha256sum | cut -c1-12)"
stage="$base/release/framely-$build_id"
[[ ! -e $stage ]] || { echo 'Release already exists.' >&2; exit 1; }
mkdir -p "$stage"/{bin,lib/cef,lib/openvr,lib/media,share/ui,share/licenses,tools}
cp "$binary" "$stage/bin/"
cp media/bin/framely-panel-grab "$stage/bin/"
cp media/bin/ffmpeg media/bin/framely-capture media/bin/mediamtx media/bin/uxplay media/bin/framely-receiver media/bin/libgstframely.so media/bin/libgstlibav.so "$stage/lib/media/"
cp media/bin/libgst{level,pulseaudio,videofilter,isomp4,soup,adaptivedemux2,audioparsers}.so "$stage/lib/media/"
cp -a media/bin/upnp "$stage/lib/media/"
cp media/bin/LICENSE "$stage/share/licenses/mediamtx.txt"
cp media/bin/LICENSE.uxplay "$stage/share/licenses/uxplay.txt"
cp media/bin/LICENSE.gst-libav "$stage/share/licenses/gst-libav.txt"
cp media/source/ffmpeg-7.1.5/COPYING.LGPLv2.1 "$stage/share/licenses/ffmpeg.txt"
cp media/source/ffmpeg-7.1.5/COPYING.GPLv2 "$stage/share/licenses/ffmpeg-cli.txt"
cp media/source/x264-0.164.3108+git31e19f9/COPYING "$stage/share/licenses/x264.txt"
cp media/source/x265_4.1/COPYING "$stage/share/licenses/x265.txt"
cp media/source/libvpx-1.15.0/LICENSE "$stage/share/licenses/libvpx.txt"
cp media/source/libvpx-1.15.0/PATENTS "$stage/share/licenses/libvpx-patents.txt"
cp media/source/opus-1.5.2/COPYING "$stage/share/licenses/opus.txt"
cp media/bin/LICENSE.gst-good "$stage/share/licenses/gst-plugins-good.txt"
cp media/bin/LICENSE.llhttp "$stage/share/licenses/uxplay-llhttp.txt"
cp media/capture/LICENSE.framecorder "$stage/share/licenses/panel-capture.txt"
cp media/THIRD_PARTY_NOTICES.md "$stage/share/licenses/media-notices.md"
mkdir -p "$stage/share/source/media/capture" "$stage/share/source/tools" "$stage/share/source/native/vendor"
cp -a media/native media/upnp media/patch-uxplay.py media/dependencies.json "$stage/share/source/media/"
cp -a media/capture/src media/capture/shaders media/capture/Cargo.toml media/capture/Cargo.lock media/capture/build.rs media/capture/LICENSE.framecorder "$stage/share/source/media/capture/"
cp tools/build-media.sh tools/build-ffmpeg.sh tools/check-ffmpeg.sh tools/build-gst-libav.sh tools/check-gst-libav.sh tools/build-gst-good.sh tools/fetch-media.py "$stage/share/source/tools/"
cp native/vendor/json.hpp "$stage/share/source/native/vendor/"
tar -cJf "$stage/share/source/media/gst-plugins-good.tar.xz" -C media/source gst-plugins-good-1.24.13
tar -czf "$stage/share/source/media/ffmpeg-codecs.tar.gz" -C media/source x264-0.164.3108+git31e19f9 x265_4.1 libvpx-1.15.0 opus-1.5.2
tar -cJf "$stage/share/source/media/ffmpeg.tar.xz" -C media/source ffmpeg-7.1.5
tar -cJf "$stage/share/source/media/gst-libav.tar.xz" -C media/source gst-libav-1.24.13
tar -czf "$stage/share/source/media/uxplay.tar.gz" -C media/source UxPlay-1.73.7

cp target/native/framely-vr "$stage/lib/cef/"
cp -a "$cef/Release/." "$stage/lib/cef/"
cp -a "$cef/Resources/." "$stage/lib/cef/"
rm -f "$stage/lib/cef/framely-probe" "$stage/lib/cef/framely-browser-probe"
# Remove distribution debug information; browser functionality is unchanged.
strip --strip-debug "$stage/lib/cef/libcef.so"
cp native/vendor/openvr/lib/linuxarm64/libopenvr_api.so "$stage/lib/openvr/"
cp target/native/framely-gamepad target/native/libframely-gamepad-grab.so target/native/libFramelyFBOCompat.so "$stage/lib/openvr/"
cp -a ui/dist/. "$stage/share/ui/"
cp -a assets/search "$stage/share/"
cp assets/search/COPYING "$stage/share/licenses/ipadic.txt"
cp assets/search/NOTICE "$stage/share/licenses/ipadic-notice.txt"
cp -a native/input "$stage/share/"
cp "$cef/LICENSE.txt" "$stage/share/licenses/cef.txt"
cp native/vendor/openvr/LICENSE "$stage/share/licenses/openvr.txt"
cp node_modules/@tabler/icons-react/LICENSE "$stage/share/licenses/tabler-icons.txt"
[[ ! -f $cef/CREDITS.html ]] || cp "$cef/CREDITS.html" "$stage/share/licenses/cef-credits.html"
cp native/vendor/json.hpp "$stage/share/licenses/nlohmann-json.hpp"
cp packaging/*.sh "$stage/"
cp README.md README.zh-CN.md "$stage/"
mkdir -p "$stage/assets"
cp -a assets/branding "$stage/assets/"
cp LICENSE "$stage/LICENSE"
mkdir -p "$stage/tools/source/examples" "$stage/tools/source/tools" "$stage/tools/source/ui"
cp package.json package-lock.json tsconfig.json LICENSE "$stage/tools/source/"
cp -a sdk "$stage/tools/source/"
mkdir -p "$stage/tools/source/templates"
cp -a templates/plugin "$stage/tools/source/templates/"
mkdir -p "$stage/tools/source/assets"
cp -a assets/branding "$stage/tools/source/assets/"
cp -a examples/showcase "$stage/tools/source/examples/"
cp -a ui/src ui/locales ui/index.html ui/package.json "$stage/tools/source/ui/"
cp tools/build-ui.mjs tools/build-code-editor.mjs tools/build-branding.mjs tools/plugin-dev.mjs "$stage/tools/source/tools/"
cp tools/android-memory.py tools/extract-release.py tools/bootstrap.py tools/cef-runtime.py tools/q2f-runtime.py tools/export-diagnostics.py "$stage/tools/"
find "$stage/tools/source" -type d -name __pycache__ -prune -exec rm -rf -- {} +
cp -a docs "$stage/share/"
printf '%s\n' "$build_id" > "$stage/VERSION"
chmod 755 "$stage"/*.sh "$stage/bin/"* "$stage/lib/cef/framely-vr"
python3 tools/package-q2f.py --stage "$stage" --output release \
  --java-home "$q2f_java" --cli-jar "$q2f_cli" \
  --libraries-zip "$q2f_libraries" --license "$q2f_license" \
  --source-archive "$q2f_source" \
  --framebridge-source "$framebridge_source" \
  --framebridge-arm64 "$framebridge_arm64" --framebridge-arm32 "$framebridge_arm32" \
  --repo "${RELEASE_REPO:-SteamFramelyHomebrew/framely}" --tag "${RELEASE_TAG:-v$version}"
python3 tools/package-runtime.py "$stage" "$cef" "${RELEASE_REPO:-SteamFramelyHomebrew/framely}" "${RELEASE_TAG:-v$version}"
echo "Package: release/framely-$build_id-linux-arm64.tar.gz"
