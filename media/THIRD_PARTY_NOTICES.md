# Media components

- Panel capture code in `capture/src/{encoder,gpu,gpu_copy,kms,lut,grab,openvr}.rs`
  and `capture/shaders/convert.comp` derives from [coah80/framecorder](https://github.com/coah80/framecorder), MIT.
  The original license is preserved in `capture/LICENSE.framecorder`.
  Framely adds streaming output, field-of-view offsets, browser-compatible H.264
  encoding and a core-managed framebuffer helper. It does not invoke or require
  the Framecorder application or plugin.
- [MediaMTX](https://github.com/bluenviron/mediamtx), MIT, supplies RTSP, WHEP/WebRTC
  and HLS transport. Its version, source URL and archive checksum are pinned in
  `dependencies.json`; the release includes its license.
- [UxPlay](https://github.com/FDH2/UxPlay), GPL-3.0-or-later, supplies AirPlay/RAOP
  reception. Its version and source checksum are pinned in `dependencies.json`.
  `patch-uxplay.py` adds session-end events and enforces one sending device.
  Releases include the patched source archive, build recipe and UxPlay/llhttp licenses.
- [gst-libav](https://gstreamer.freedesktop.org/modules/gst-libav.html), LGPL-2.1-or-later,
  statically links private [FFmpeg](https://ffmpeg.org/) libraries (LGPL-2.1-or-later).
  Both versions and checksums are pinned. The release includes both source archives,
  licenses and a build script for rebuilding and relinking the plugin.
  接收端 gst-libav 插件静态链接专用的 FFmpeg 库。发布包附带双方的源码、许可和重新链接脚本。
- [gst-plugins-good](https://gstreamer.freedesktop.org/modules/gst-plugins-good.html),
  LGPL-2.1-or-later, supplies the bundled level, PulseAudio, video filter,
  ISO MP4, HTTP source, HLS and audio parser plugins required by the receive pipelines.
  The version and checksum are pinned; source, build recipe and license ship with releases.
- Avahi core (LGPL) is linked as a system library to publish only the receiver’s
  AirPlay/RAOP records without changing system Avahi publishing settings.
- GStreamer and GUPnP are linked as system libraries (LGPL). GStreamer performs
  decoding, audio playback, rotation and pixel aspect correction; GUPnP provides
  UPnP discovery, SOAP and event subscriptions.
  The GStreamer core, GUPnP and their system libraries are not copied into Framely packages.
- The standalone `lib/media/ffmpeg` (FFmpeg 7.1.5, GPLv2 build) statically links
  x264, x265, libvpx and Opus. It uses the system PulseAudio client and zlib.
  The codec sources, FFmpeg sources, licenses and build scripts ship with each release.
  To rebuild on ARM64, extract `ffmpeg.tar.xz` and `ffmpeg-codecs.tar.gz` into
  `share/source/media/source/`, then run `bash share/source/tools/build-ffmpeg.sh`.
  独立的 FFmpeg 7.1.5 程序采用 GPLv2 构建，静态链接 x264、x265、libvpx 和 Opus，
  使用系统 PulseAudio 客户端和 zlib。发行包包含源码、许可证和构建脚本。
  在 ARM64 上重建时，将上述两个压缩包解压到 `share/source/media/source/`，
  再运行 `bash share/source/tools/build-ffmpeg.sh`。
- `native/json.hpp` is the existing nlohmann/json dependency (MIT), included with
  the main Framely release notices.

Framely's added code uses the repository's AGPL-3.0-only license. See
`docs/casting.md` for build dependencies and verification commands. Source and
licenses for the bundled media additions ship under `share/source/media` and
`share/licenses` in a release.
