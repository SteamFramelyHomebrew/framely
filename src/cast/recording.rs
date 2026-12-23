//! MP4 recording shares the capture encoder, with AAC audio for compatibility.
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Seek, SeekFrom, Write},
    os::unix::{
        fs::{FileExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub struct Recording {
    child: Child,
    path: PathBuf,
    started: Instant,
    progress: PathBuf,
    log: PathBuf,
    pub id: String,
}
fn tail(path: &Path, limit: u64) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(
        file.metadata()?.len().saturating_sub(limit),
    ))?;
    let mut bytes = Vec::new();
    file.take(limit).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn remove_empty_output(path: &Path) {
    if fs::metadata(path).is_ok_and(|m| m.len() == 0) {
        let _ = fs::remove_file(path);
    }
}

fn counter(progress: &str, name: &str) -> Option<i64> {
    progress
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix(name))?
        .trim()
        .parse()
        .ok()
}

fn has_media(progress: &str) -> bool {
    // Stream copy can omit frame=. An explicit zero can mean only AAC has started.
    counter(progress, "frame=") != Some(0)
        && counter(progress, "out_time_us=").is_some_and(|n| n > 0)
        && counter(progress, "total_size=").is_some_and(|n| n > 0)
}

// With empty_moov + frag_keyframe, FFmpeg writes the first fragment at the
// next video keyframe. Check only the four box headers, never the payload.
// This is a fallback when the CLI omits or delays progress counters.
fn first_fragment_written(path: &Path) -> std::io::Result<bool> {
    let file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut offset = 0u64;
    for kind in [b"ftyp", b"moov", b"moof", b"mdat"] {
        if len - offset < 8 {
            return Ok(false);
        }
        let mut header = [0u8; 8];
        file.read_exact_at(&mut header, offset)?;
        let size = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
        if &header[4..] != kind || size <= 8 || size > len - offset {
            return Ok(false);
        }
        offset += size;
    }
    Ok(true)
}
impl Recording {
    pub fn start(
        binaries: &Path,
        rtsp_port: u16,
        directory: &Path,
        output: &Path,
        codec: super::settings::Codec,
    ) -> Result<Self> {
        Self::start_command(
            super::ffmpeg(binaries)?,
            rtsp_port,
            directory,
            output,
            codec,
        )
    }
    fn start_command(
        mut cmd: Command,
        rtsp_port: u16,
        directory: &Path,
        output: &Path,
        codec: super::settings::Codec,
    ) -> Result<Self> {
        fs::create_dir_all(output).context("无法创建录制目录")?;
        let id = hex::encode(rand::random::<[u8; 16]>());
        let path = output.join(format!(
            "Framely-{}-{}.mp4",
            crate::service::now_ms(),
            &id[..8]
        ));
        let progress = directory.join(format!("recording-{id}.progress"));
        let log = directory.join(format!("recording-{id}.log"));
        let stderr = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&log)
            .context("无法创建录屏日志")?;
        if let Err(error) = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            let _ = fs::remove_file(&log);
            return Err(error).context("无法创建录屏文件");
        }
        super::runtime::bind_to_session(&mut cmd);
        let spawned = cmd
            .process_group(0)
            .args([
                "-hide_banner",
                "-loglevel",
                "warning",
                "-y",
                "-fflags",
                "+genpts",
                "-analyzeduration",
                "1000000",
                // One second at the encoder's 120 Mbit/s peak, including
                // audio and overhead. A 1 MiB cap can stop at the first IDR.
                "-probesize",
                "16777216",
                "-rtsp_transport",
                "tcp",
                "-i",
                &format!("rtsp://127.0.0.1:{rtsp_port}/headset"),
                "-map",
                "0:v:0",
                "-map",
                "0:a?",
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-avoid_negative_ts",
                "make_zero",
                "-stats_period",
                "0.2",
                "-progress",
            ])
            .arg(&progress)
            // Fragmented MP4 remains usable without a final global index, and
            // avoids buffering an entire recording until it is stopped.
            .args([
                "-flush_packets",
                "1",
                "-movflags",
                "+frag_keyframe+empty_moov+default_base_moof",
                "-f",
                "mp4",
            ])
            .args(if codec == super::settings::Codec::H265 {
                vec!["-tag:v", "hvc1"]
            } else {
                vec![]
            })
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .context("启动录制程序失败");
        let child = match spawned {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_file(&path);
                let _ = fs::remove_file(&log);
                return Err(error);
            }
        };
        let mut recording = Self {
            child,
            path,
            started: Instant::now(),
            progress,
            log,
            id,
        };
        let ready = (|| -> Result<()> {
            let deadline = Instant::now() + Duration::from_secs(12);
            loop {
                if let Some(status) = recording.child.try_wait()? {
                    anyhow::bail!("录制程序启动失败（{status}）：{}", recording.detail());
                }
                let progress = tail(&recording.progress, 4096).unwrap_or_default();
                if has_media(&progress) || first_fragment_written(&recording.path).unwrap_or(false)
                {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    let value = |name| {
                        counter(&progress, name)
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "N/A".into())
                    };
                    anyhow::bail!(
                        "录制启动超时（文件 {} 字节，帧数 {}，进度 {} 微秒，报告 {} 字节）：{}",
                        fs::metadata(&recording.path)
                            .map(|m| m.len())
                            .unwrap_or_default(),
                        value("frame="),
                        value("out_time_us="),
                        value("total_size="),
                        recording.detail()
                    );
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })();
        if let Err(error) = ready {
            let _ = recording.finish();
            remove_empty_output(&recording.path);
            return Err(error);
        }
        Ok(recording)
    }
    pub fn status(&self) -> Value {
        json!({"active":true,"id":self.id,"path":self.path,"elapsedSeconds":self.started.elapsed().as_secs()})
    }
    pub fn exited(&mut self) -> Result<bool> {
        Ok(self.child.try_wait()?.is_some())
    }
    pub fn detail(&self) -> String {
        tail(&self.log, 2048).unwrap_or_default()
    }
    pub fn finish(&mut self) -> Result<PathBuf> {
        if self.child.try_wait()?.is_none() {
            if let Some(mut stdin) = self.child.stdin.take() {
                let _ = stdin.write_all(b"q\n");
            }
            let deadline = Instant::now() + Duration::from_secs(8);
            while self.child.try_wait()?.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
            }
            if self.child.try_wait()?.is_none() {
                unsafe {
                    libc::kill(-(self.child.id() as i32), libc::SIGINT);
                }
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while self.child.try_wait()?.is_none() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(25));
            }
            if self.child.try_wait()?.is_none() {
                unsafe {
                    libc::kill(-(self.child.id() as i32), libc::SIGKILL);
                }
                let _ = self.child.wait();
                anyhow::bail!("录制结束超时，已保留可恢复文件：{}", self.path.display());
            }
        }
        let status = self.child.wait()?;
        let size = fs::metadata(&self.path).context("无法读取录屏文件")?.len();
        if size == 0 {
            remove_empty_output(&self.path);
            anyhow::bail!("录制未写入数据（{status}）：{}", self.detail());
        }
        ensure!(
            status.success(),
            "录制异常结束（{status}），文件已保留：{}；{}",
            self.path.display(),
            self.detail()
        );
        Ok(self.path.clone())
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.finish();
        }
        let _ = fs::remove_file(&self.progress);
        let _ = fs::remove_file(&self.log);
    }
}

#[cfg(test)]
pub(super) fn test_recording(directory: &Path, output: &Path, fail: bool) -> Recording {
    let script = directory.join("fake-ffmpeg.sh");
    fs::write(
        &script,
        r#"previous=''
for argument in "$@"; do
  if [ "$previous" = '-progress' ]; then progress="$argument"; fi
  previous="$argument"
done
printf 'header\n' > "$previous"
printf 'out_time_us=1000\ntotal_size=100\n' > "$progress"
if [ "$FAIL_LATER" = 1 ]; then sleep 0.4; exit 1; fi
read command
[ "$command" = q ] || exit 2
printf 'trailer\n' >> "$previous"
"#,
    )
    .unwrap();
    let mut command = Command::new("sh");
    command
        .arg(script)
        .env("FAIL_LATER", if fail { "1" } else { "0" });
    Recording::start_command(command, 1, directory, output, super::settings::Codec::H264).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    #[test]
    fn cast_recording_copy_progress_does_not_require_frame_count() {
        assert!(has_media(
            "total_size=38485\nout_time_us=1191811\nprogress=continue\n"
        ));
        assert!(!has_media("total_size=38485\nout_time_us=N/A\n"));
        assert!(!has_media("frame=1\ntotal_size=0\nout_time_us=0\n"));
        assert!(!has_media("frame=0\ntotal_size=1293\nout_time_us=277333\n"));
        assert!(has_media("frame=10\ntotal_size=1293\nout_time_us=469333\n"));
    }

    #[test]
    fn cast_recording_fragment_requires_complete_media_after_headers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("video.mp4");
        let mut bytes = Vec::new();
        for kind in [b"ftyp", b"moov", b"moof", b"mdat"] {
            bytes.extend_from_slice(&12u32.to_be_bytes());
            bytes.extend_from_slice(kind);
            bytes.extend_from_slice(b"mdat");
        }
        for end in 0..bytes.len() {
            fs::write(&path, &bytes[..end]).unwrap();
            assert!(!first_fragment_written(&path).unwrap());
        }
        fs::write(&path, &bytes).unwrap();
        assert!(first_fragment_written(&path).unwrap());
        bytes[28..32].copy_from_slice(b"free");
        fs::write(&path, &bytes).unwrap();
        assert!(!first_fragment_written(&path).unwrap());
    }

    #[test]
    fn cast_recording_finalizes_and_uses_unique_private_files() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("videos");
        let mut first = test_recording(dir.path(), &output, false);
        let path = first.finish().unwrap();
        assert_eq!(path.extension().unwrap(), "mp4");
        assert_eq!(fs::read_to_string(&path).unwrap(), "header\ntrailer\n");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let mut second = test_recording(dir.path(), &output, false);
        assert_ne!(first.id, second.id);
        assert_ne!(path, second.finish().unwrap());
    }
    #[test]
    fn cast_recording_drop_finalizes_and_cleans_progress() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("videos");
        let first = test_recording(dir.path(), &output, false);
        let path = first.path.clone();
        let progress = first.progress.clone();
        drop(first);
        assert_eq!(fs::read_to_string(path).unwrap(), "header\ntrailer\n");
        assert!(!progress.exists());
    }
    #[test]
    fn cast_recording_failed_start_preserves_only_nonempty_files_and_error_tail() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("videos");
        for partial in [false, true] {
            let mut cmd = Command::new("sh");
            cmd.args([
                "-c",
                r#"
                for last in "$@"; do :; done
                if [ "$PARTIAL" = 1 ]; then printf 'recoverable' > "$last"; fi
                printf 'muxer failure' >&2
                exit 42
            "#,
                "fake-ffmpeg",
            ])
            .env("PARTIAL", if partial { "1" } else { "0" });
            let err = Recording::start_command(
                cmd,
                1,
                dir.path(),
                &output,
                super::super::settings::Codec::H264,
            )
            .err()
            .unwrap()
            .to_string();
            assert!(err.contains("42") && err.contains("muxer failure"), "{err}");
            assert_eq!(fs::read_dir(&output).unwrap().count(), usize::from(partial));
        }
    }
    #[test]
    fn cast_recording_empty_output_cannot_report_success() {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            r#"
            for arg in "$@"; do
                if [ "$prev" = '-progress' ]; then progress="$arg"; fi
                prev="$arg"
            done
            printf 'out_time_us=5\ntotal_size=10\n' > "$progress"
            read command
        "#,
            "fake-ffmpeg",
        ]);
        let mut recording = Recording::start_command(
            cmd,
            1,
            dir.path(),
            dir.path(),
            super::super::settings::Codec::H264,
        )
        .unwrap();
        assert!(recording
            .finish()
            .unwrap_err()
            .to_string()
            .contains("未写入数据"));
        assert!(!recording.path.exists());
    }
    #[test]
    fn cast_recording_spawn_failure_cleans_empty_output() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("videos");
        assert!(Recording::start_command(
            Command::new("/framely-no-such-ffmpeg"),
            1,
            dir.path(),
            &output,
            super::super::settings::Codec::H264
        )
        .is_err());
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
    }

    #[test]
    #[ignore = "requires FFmpeg, ffprobe and MediaMTX; uses isolated test streams"]
    fn cast_recording_real_mux_preserves_video_audio_and_finalizes() {
        struct Worker(Child);
        impl Drop for Worker {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let port = || {
            std::net::TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port()
        };
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("videos");
        let rtsp = port();
        let api = port();
        let whep = port();
        let hls = port();
        let config = dir.path().join("mediamtx.yml");
        fs::write(&config,format!("logLevel: warn\nrtspAddress: 127.0.0.1:{rtsp}\nrtspTransports: [tcp]\napi: yes\napiAddress: 127.0.0.1:{api}\nrtmp: no\nhls: no\nhlsAddress: 127.0.0.1:{hls}\nwebrtc: no\nwebrtcAddress: 127.0.0.1:{whep}\nwebrtcLocalUDPAddress: :0\nwebrtcLocalTCPAddress: :0\nsrt: no\nmoq: no\npaths:\n  headset:\n    source: publisher\n")).unwrap();
        let binary = fs::canonicalize(std::env::var("FRAMELY_MEDIA_MTX").unwrap()).unwrap();
        let binaries = binary.parent().unwrap();
        let _server = Worker(
            Command::new(&binary)
                .arg(config)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let end = Instant::now() + Duration::from_secs(5);
        while std::net::TcpStream::connect(("127.0.0.1", rtsp)).is_err() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(50));
        }
        for (codec, audio) in [("h264", true), ("hevc", true), ("h264", false)] {
            let mut command = super::super::ffmpeg(binaries).unwrap();
            command.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-re",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=160x96:rate=15",
            ]);
            if audio {
                command.args([
                    "-re",
                    "-f",
                    "lavfi",
                    "-i",
                    "sine=frequency=440:sample_rate=48000",
                ]);
            }
            command.args([
                "-c:v",
                if codec == "hevc" {
                    "libx265"
                } else {
                    "libx264"
                },
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-threads",
                "1",
                "-g",
                "15",
            ]);
            if codec == "hevc" {
                command.args([
                    "-x265-params",
                    "log-level=error:pools=1:frame-threads=1:bframes=0",
                ]);
            }
            if audio {
                command.args(["-c:a", "libopus"]);
            } else {
                command.arg("-an");
            }
            let address = format!("rtsp://127.0.0.1:{rtsp}/headset");
            let _publisher = Worker(
                command
                    .args(["-f", "rtsp", "-rtsp_transport", "tcp", &address])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .unwrap(),
            );
            let end = Instant::now() + Duration::from_secs(8);
            loop {
                if ureq::get(&format!("http://127.0.0.1:{api}/v3/paths/get/headset"))
                    .timeout(Duration::from_millis(500))
                    .call()
                    .ok()
                    .and_then(|r| r.into_json::<Value>().ok())
                    .is_some_and(|v| v["ready"] == true)
                {
                    break;
                }
                assert!(Instant::now() < end, "publisher not ready");
                std::thread::sleep(Duration::from_millis(50));
            }
            let mut recording = Recording::start(
                binaries,
                rtsp,
                dir.path(),
                &output,
                if codec == "hevc" {
                    super::super::settings::Codec::H265
                } else {
                    super::super::settings::Codec::H264
                },
            )
            .unwrap();
            // Toggling viewing services must leave the RTSP publisher/recorder
            // intact. Record-only initially has no WebRTC or HLS listeners.
            assert!(std::net::TcpStream::connect(("127.0.0.1", whep)).is_err());
            for enabled in [true, false] {
                ureq::patch(&format!("http://127.0.0.1:{api}/v3/config/global/patch"))
                    .timeout(Duration::from_secs(3))
                    .send_json(json!({"webrtc":enabled,"hls":enabled}))
                    .unwrap();
                let end = Instant::now() + Duration::from_secs(3);
                while [whep, hls].iter().any(|port| {
                    std::net::TcpStream::connect(("127.0.0.1", *port)).is_ok() != enabled
                }) {
                    assert!(Instant::now() < end, "viewing listeners did not switch");
                    std::thread::sleep(Duration::from_millis(20));
                }
                // MediaMTX may rebind its HTTP API just after the viewing
                // listeners switch. Retry transport errors only, never a
                // response indicating that the RTSP path is no longer ready.
                let path: Value = loop {
                    let response =
                        ureq::get(&format!("http://127.0.0.1:{api}/v3/paths/get/headset"))
                            .timeout(Duration::from_secs(2))
                            .call();
                    match response {
                        Err(ureq::Error::Transport(_)) if Instant::now() < end => {
                            assert!(!recording.exited().unwrap());
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        result => break result.unwrap().into_json().unwrap(),
                    }
                };
                assert_eq!(path["ready"], true, "viewing toggle interrupted capture");
                assert!(!recording.exited().unwrap());
            }
            std::thread::sleep(Duration::from_millis(800));
            let path = recording.finish().unwrap();
            assert!(first_fragment_written(&path).unwrap());
            assert_eq!(path.extension().unwrap(), "mp4");
            let probe = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_streams",
                    "-show_format",
                    "-of",
                    "json",
                ])
                .arg(&path)
                .output()
                .unwrap();
            assert!(
                probe.status.success(),
                "{}",
                String::from_utf8_lossy(&probe.stderr)
            );
            let data: Value = serde_json::from_slice(&probe.stdout).unwrap();
            let streams = data["streams"].as_array().unwrap();
            assert!(
                data["format"]["format_name"]
                    .as_str()
                    .unwrap()
                    .contains("mp4"),
                "{data}"
            );
            if codec == "hevc" {
                assert!(
                    streams
                        .iter()
                        .any(|s| s["codec_name"] == "hevc" && s["codec_tag_string"] == "hvc1"),
                    "{data}"
                );
            }
            assert!(
                streams
                    .iter()
                    .any(|s| s["codec_name"] == codec && s["width"] == 160 && s["height"] == 96),
                "{data}"
            );
            assert_eq!(
                streams.iter().any(|s| s["codec_name"] == "aac"),
                audio,
                "{data}"
            );
            assert!(
                data["format"]["duration"]
                    .as_str()
                    .unwrap()
                    .parse::<f64>()
                    .unwrap()
                    > 0.5,
                "{data}"
            );
            let decoded = super::super::ffmpeg(binaries)
                .unwrap()
                .args(["-v", "error", "-xerror", "-i"])
                .arg(&path)
                .args(["-f", "null", "-"])
                .output()
                .unwrap();
            assert!(
                decoded.status.success(),
                "saved recording is not decodable: {}",
                String::from_utf8_lossy(&decoded.stderr)
            );
            if audio {
                let pcm = super::super::ffmpeg(binaries)
                    .unwrap()
                    .args(["-v", "error", "-i"])
                    .arg(&path)
                    .args(["-map", "0:a:0", "-t", "0.2", "-f", "s16le", "pipe:1"])
                    .output()
                    .unwrap();
                assert!(pcm.status.success());
                assert!(
                    pcm.stdout
                        .chunks_exact(2)
                        .any(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs() > 1000),
                    "recorded audio is silent"
                );
            }
            println!(
                "PASS: {codec}, audio={audio}, finalized {} bytes",
                fs::metadata(path).unwrap().len()
            );
            drop(recording);
            drop(_publisher);
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}
