use std::{ffi::OsStr, fs::File, process::Stdio, time::Duration};

use serde_json::{Value, json};
use tokio::{io::AsyncReadExt, process::Command};

pub(crate) const IMAGE_THUMB_MAX_EDGE: u32 = 480;
const IMAGE_THUMB_MAX_BYTES: usize = 512 * 1024;
const IMAGE_THUMB_TIMEOUT: Duration = Duration::from_secs(15);
const TIMELINE_PHOTO_MAX_BYTES: usize = 15 * 1024 * 1024;
const TIMELINE_PHOTO_TIMEOUT: Duration = Duration::from_secs(20);

async fn run(binary: &OsStr, file: File, args: &[&str], limit: usize) -> Option<Vec<u8>> {
    run_within(binary, file, args, limit, Duration::from_secs(30)).await
}

/// Hết giờ phải kill + wait tiến trình (không chỉ để `kill_on_drop` lo): trước đây `.await.ok()?` bỏ child ra khỏi phạm vi mà không thu hồi.
async fn run_within(binary: &OsStr, file: File, args: &[&str], limit: usize, within: Duration) -> Option<Vec<u8>> {
    let mut child = Command::new(binary).args(args).stdin(Stdio::from(file)).stdout(Stdio::piped())
        .stderr(Stdio::null()).kill_on_drop(true).spawn().ok()?;
    let stdout = child.stdout.take()?.take(limit as u64 + 1);
    let outcome = tokio::time::timeout(within, async {
        let mut data = Vec::new();
        let read_fut = async {
            let mut stdout = stdout;
            let res = stdout.read_to_end(&mut data).await;
            drop(stdout);
            res
        };
        let (read, status) = tokio::join!(read_fut, child.wait());
        read.ok()?;
        (status.ok()?.success() && data.len() <= limit).then_some(data)
    }).await;
    match outcome {
        Ok(result) => result,
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            None
        }
    }
}

// An unlinked regular file is inherited as stdin; the input path and allowed
// demuxers are fixed, so media playlists cannot open caller-supplied paths/URLs.
pub(crate) async fn probe(mut file: File) -> (Value, Option<Vec<u8>>) {
    let Some(probe_file) = file.try_clone().ok() else { return (json!({}), None); };
    let data = run(&crate::calls::video::ffprobe_bin(), probe_file, &["-v","error","-protocol_whitelist","file,pipe", "-format_whitelist","mov,matroska,webm",
        "-select_streams","v:0","-show_streams","-show_format","-of","json",crate::fd_path::STDIN_FILE],64*1024).await;
    let parsed = data.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()).unwrap_or(json!({}));
    let stream = &parsed["streams"][0];
    let number = |value: &Value| value.as_f64().or_else(|| value.as_str()?.parse::<f64>().ok()).filter(|value| value.is_finite()).unwrap_or(0.0);
    let (mut width, mut height) = (number(&stream["width"]) as u64, number(&stream["height"]) as u64);
    let mut rotation = number(&stream["tags"]["rotate"]) as i64;
    for entry in stream["side_data_list"].as_array().into_iter().flatten() {
        if let Some(value) = entry.get("rotation") { rotation = number(value) as i64; }
    }
    if rotation.unsigned_abs() % 180 == 90 { std::mem::swap(&mut width,&mut height); }
    let seconds = number(&parsed["format"]["duration"]);
    let duration = if seconds > 0.0 { seconds } else { number(&stream["duration"]) };
    let mut out = json!({});
    if width > 0 && height > 0 { out["width"] = json!(width); out["height"] = json!(height); }
    if duration > 0.0 { out["duration"] = json!((duration * 1000.0).round() as u64); }
    let seek = if duration > 1.5 { "0.5" } else { "0" };
    // macOS: /dev/fd/0 là dup nên ffprobe đã đẩy offset chung đi xa — tua về đầu cho ffmpeg (Linux mở lại tệp, vô hại).
    let _ = crate::fd_path::rewind(&mut file);
    let thumb = run(&crate::calls::video::ffmpeg_bin(), file, &["-hide_banner","-loglevel","error","-nostdin","-threads","1","-filter_threads","1",
        "-protocol_whitelist","file,pipe","-format_whitelist","mov,matroska,webm","-ss",seek,"-i",crate::fd_path::STDIN_FILE,
        "-frames:v","1","-vf","scale=min(640\\,iw):-2","-q:v","4","-f","image2pipe","-c:v","mjpeg","pipe:1"],2*1024*1024).await
        .filter(|bytes| bytes.len() > 100 && bytes.starts_with(b"\xff\xd8\xff"));
    (out,thumb)
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const MAX_SIPS_INPUT_BYTES: u64 = 150 * 1024 * 1024;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn sips_input_ext(head: &[u8]) -> &'static str {
    match super::image_size::format(head) {
        Some("png") => "png",
        Some("webp") => "webp",
        Some("bmp") => "bmp",
        Some("gif") => "gif",
        _ => "jpg",
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn sips_args(
    dims: (u32, u32),
    input: &std::path::Path,
    output: &std::path::Path,
) -> Vec<std::ffi::OsString> {
    let (w, h) = dims;
    let mut args: Vec<std::ffi::OsString> = Vec::with_capacity(11);
    if w == 0 || h == 0 || w.max(h) > IMAGE_THUMB_MAX_EDGE {
        args.push("-Z".into());
        args.push(IMAGE_THUMB_MAX_EDGE.to_string().into());
    }
    args.push("-s".into());
    args.push("format".into());
    args.push("jpeg".into());
    args.push("-s".into());
    args.push("formatOptions".into());
    args.push("75".into());
    args.push(input.as_os_str().to_os_string());
    args.push("--out".into());
    args.push(output.as_os_str().to_os_string());
    args
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct SipsTempDirGuard(std::path::PathBuf);

#[cfg(unix)]
impl Drop for SipsTempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn stage_sips_input(
    mut file: File,
) -> Option<(SipsTempDirGuard, std::path::PathBuf, std::path::PathBuf, (u32, u32))> {
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    crate::fd_path::rewind(&mut file).ok()?;
    let mut head: Vec<u8> = Vec::new();
    Read::by_ref(&mut file)
        .take(256 * 1024u64)
        .read_to_end(&mut head)
        .ok()?;
    let ext: &'static str = sips_input_ext(&head);
    let dims: (u32, u32) = super::image_size::image_size(&head);
    let token: String = crate::auth::random_token().ok()?;
    let dir: std::path::PathBuf =
        std::env::temp_dir().join(format!("ralo-sips-{}-{token}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    let guard = SipsTempDirGuard(dir.clone());
    let in_path: std::path::PathBuf = dir.join(format!("in.{ext}"));
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&in_path)
        .ok()?;
    let mut written: u64 = head.len() as u64;
    if written > MAX_SIPS_INPUT_BYTES {
        return None;
    }
    dst.write_all(&head).ok()?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n: usize = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        written = written.checked_add(n as u64)?;
        if written > MAX_SIPS_INPUT_BYTES {
            return None;
        }
        dst.write_all(&buf[..n]).ok()?;
    }
    dst.flush().ok()?;
    drop(dst);
    let out_path: std::path::PathBuf = dir.join("out.jpg");
    Some((guard, in_path, out_path, dims))
}

#[cfg(target_os = "macos")]
async fn make_image_thumb_sips(file: File) -> Option<Vec<u8>> {
    let (guard, in_path, out_path, dims) =
        tokio::task::spawn_blocking(move || stage_sips_input(file))
            .await
            .ok()??;

    let args: Vec<std::ffi::OsString> = sips_args(dims, &in_path, &out_path);
    let mut child = Command::new("/usr/bin/sips")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    match tokio::time::timeout(IMAGE_THUMB_TIMEOUT, child.wait()).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(_) => return None,
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return None;
        }
    }
    tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        let meta = std::fs::symlink_metadata(&out_path).ok()?;
        if !meta.is_file() || meta.len() <= 100 || meta.len() > IMAGE_THUMB_MAX_BYTES as u64 {
            return None;
        }
        let bytes = std::fs::read(&out_path).ok()?;
        let res = bytes.starts_with(b"\xff\xd8\xff").then_some(bytes);
        drop(guard);
        res
    })
    .await
    .ok()?
}

pub(crate) async fn make_image_thumb(mut file: File) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    let fallback_file = file.try_clone().ok();
    let _ = crate::fd_path::rewind(&mut file);
    let via_ffmpeg = run_within(
        &crate::calls::video::ffmpeg_bin(),
        file,
        &[
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "file,pipe",
            "-format_whitelist",
            "image2,image2pipe,jpeg_pipe,png_pipe,webp_pipe,bmp_pipe,gif,gif_pipe,mjpeg",
            "-i",
            crate::fd_path::STDIN_FILE,
            "-frames:v",
            "1",
            "-map_metadata",
            "-1",
            "-vf",
            "scale=min(480\\,iw):min(480\\,ih):force_original_aspect_ratio=decrease,format=yuvj420p",
            "-q:v",
            "6",
            "-f",
            "image2pipe",
            "-c:v",
            "mjpeg",
            "pipe:1",
        ],
        IMAGE_THUMB_MAX_BYTES,
        IMAGE_THUMB_TIMEOUT,
    )
    .await
    .filter(|bytes| bytes.len() > 100 && bytes.starts_with(b"\xff\xd8\xff"));
    if via_ffmpeg.is_some() {
        return via_ffmpeg;
    }
    #[cfg(target_os = "macos")]
    if let Some(file) = fallback_file {
        return make_image_thumb_sips(file).await;
    }
    None
}

pub(crate) fn timeline_photo_ffmpeg_demuxer(fmt: &str) -> Option<&'static str> {
    match fmt {
        "jpg" => Some("jpeg_pipe"),
        "png" => Some("png_pipe"),
        "webp" => Some("webp_pipe"),
        _ => None,
    }
}

pub(crate) fn timeline_photo_ffmpeg_filter(orientation: u16) -> &'static str {
    match orientation {
        2 => "hflip,format=yuvj420p",
        3 => "hflip,vflip,format=yuvj420p",
        4 => "vflip,format=yuvj420p",
        5 => "transpose=0,format=yuvj420p",
        6 => "transpose=1,format=yuvj420p",
        7 => "transpose=3,format=yuvj420p",
        8 => "transpose=2,format=yuvj420p",
        _ => "format=yuvj420p",
    }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn timeline_photo_sips_args(
    orientation: u16,
    srgb_profile: Option<&std::path::Path>,
    input: &std::path::Path,
    output: &std::path::Path,
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::with_capacity(16);
    match orientation {
        2 => {
            args.push("-f".into());
            args.push("horizontal".into());
        }
        3 => {
            args.push("-r".into());
            args.push("180".into());
        }
        4 => {
            args.push("-f".into());
            args.push("vertical".into());
        }
        5 => {
            args.push("-f".into());
            args.push("horizontal".into());
            args.push("-r".into());
            args.push("270".into());
        }
        6 => {
            args.push("-r".into());
            args.push("90".into());
        }
        7 => {
            args.push("-f".into());
            args.push("horizontal".into());
            args.push("-r".into());
            args.push("90".into());
        }
        8 => {
            args.push("-r".into());
            args.push("270".into());
        }
        _ => {}
    }
    if let Some(profile) = srgb_profile {
        args.push("-m".into());
        args.push(profile.as_os_str().to_os_string());
    }
    args.push("-s".into());
    args.push("format".into());
    args.push("jpeg".into());
    args.push("-s".into());
    args.push("formatOptions".into());
    args.push("88".into());
    args.push(input.as_os_str().to_os_string());
    args.push("--out".into());
    args.push(output.as_os_str().to_os_string());
    args
}

async fn normalize_timeline_photo_via_ffmpeg_bin(
    ffmpeg_bin: &OsStr,
    bytes: &[u8],
    fmt: &str,
    orientation: u16,
) -> Option<Vec<u8>> {
    use tokio::io::AsyncWriteExt as _;

    let demuxer = timeline_photo_ffmpeg_demuxer(fmt)?;
    let vf = timeline_photo_ffmpeg_filter(orientation);
    let mut child = Command::new(ffmpeg_bin)
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "pipe",
            "-format_whitelist",
            "image2pipe,jpeg_pipe,png_pipe,webp_pipe,mjpeg",
            "-noautorotate",
            "-f",
            demuxer,
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-map_metadata",
            "-1",
            "-vf",
            vf,
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "-c:v",
            "mjpeg",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;

    let mut stdin = child.stdin.take()?;
    let input: Vec<u8> = bytes.to_vec();
    let writer = tokio::spawn(async move {
        let _ = stdin.write_all(&input).await;
        let _ = stdin.shutdown().await;
        drop(stdin);
    });

    let stdout = child.stdout.take()?.take(TIMELINE_PHOTO_MAX_BYTES as u64 + 1);
    let outcome = tokio::time::timeout(TIMELINE_PHOTO_TIMEOUT, async {
        let mut data: Vec<u8> = Vec::new();
        let read_fut = async {
            let mut stdout = stdout;
            let res = stdout.read_to_end(&mut data).await;
            drop(stdout);
            res
        };
        let (read, status) = tokio::join!(read_fut, child.wait());
        read.ok()?;
        (status.ok()?.success() && data.len() > 100 && data.len() <= TIMELINE_PHOTO_MAX_BYTES)
            .then_some(data)
    })
    .await;

    match outcome {
        Ok(result) => {
            let _ = writer.await;
            result
        }
        Err(_) => {
            writer.abort();
            let _ = child.kill().await;
            let _ = child.wait().await;
            None
        }
    }
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn stage_timeline_sips_input(
    bytes: &[u8],
    fmt: &str,
    orientation: u16,
) -> Option<(SipsTempDirGuard, std::path::PathBuf, std::path::PathBuf)> {
    use std::io::Write as _;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

    let ext: &'static str = match fmt {
        "jpg" => "jpg",
        "png" => "png",
        "webp" => "webp",
        _ => return None,
    };
    let token: String = crate::auth::random_token().ok()?;
    let dir: std::path::PathBuf =
        std::env::temp_dir().join(format!("ralo-tl-sips-{}-{token}", std::process::id()));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).ok()?;
    let guard = SipsTempDirGuard(dir.clone());
    let in_path: std::path::PathBuf = dir.join(format!("in.{ext}"));
    let mut dst = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&in_path)
        .ok()?;
    if fmt == "jpg" && orientation != 1 {
        let mut staged: Vec<u8> = bytes.to_vec();
        super::image_size::reset_jpeg_exif_orientation(&mut staged);
        dst.write_all(&staged).ok()?;
    } else {
        dst.write_all(bytes).ok()?;
    }
    dst.flush().ok()?;
    drop(dst);
    let out_path: std::path::PathBuf = dir.join("out.jpg");
    Some((guard, in_path, out_path))
}

#[cfg(target_os = "macos")]
async fn normalize_timeline_photo_sips(
    bytes: &[u8],
    fmt: &str,
    orientation: u16,
) -> Option<Vec<u8>> {
    let staged_bytes: Vec<u8> = bytes.to_vec();
    let staged_fmt: &'static str = match fmt {
        "jpg" => "jpg",
        "png" => "png",
        "webp" => "webp",
        _ => return None,
    };
    let (guard, in_path, out_path) = tokio::task::spawn_blocking(move || {
        stage_timeline_sips_input(&staged_bytes, staged_fmt, orientation)
    })
    .await
    .ok()??;

    let srgb_path =
        std::path::Path::new("/System/Library/ColorSync/Profiles/sRGB Profile.icc");
    let args: Vec<std::ffi::OsString> = timeline_photo_sips_args(
        orientation,
        srgb_path.is_file().then_some(srgb_path),
        &in_path,
        &out_path,
    );
    let mut child = Command::new("/usr/bin/sips")
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    match tokio::time::timeout(TIMELINE_PHOTO_TIMEOUT, child.wait()).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(_) => return None,
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
            return None;
        }
    }
    tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        let meta = std::fs::symlink_metadata(&out_path).ok()?;
        if !meta.is_file() || meta.len() <= 100 || meta.len() > TIMELINE_PHOTO_MAX_BYTES as u64 {
            return None;
        }
        let raw: Vec<u8> = std::fs::read(&out_path).ok()?;
        drop(guard);
        Some(super::image_size::strip_jpeg_app_metadata(&raw).unwrap_or(raw))
    })
    .await
    .ok()?
}

pub(crate) async fn normalize_timeline_photo(
    bytes: Vec<u8>,
) -> Result<(Vec<u8>, u32, u32), Vec<u8>> {
    let Some(fmt) = super::image_size::format(&bytes) else {
        return Err(bytes);
    };
    let jpeg_meta = if fmt == "jpg" {
        super::image_size::inspect_jpeg(&bytes)
    } else {
        None
    };
    if let Some(meta) = jpeg_meta {
        if meta.is_timeline_safe_baseline() {
            return Ok((bytes, meta.raw_width, meta.raw_height));
        }
    }
    let (expected_w, expected_h) = super::image_size::image_size(&bytes);
    let orientation: u16 = jpeg_meta.map_or(1_u16, |m| m.orientation);

    #[cfg(target_os = "macos")]
    let normalized = match normalize_timeline_photo_sips(&bytes, fmt, orientation).await {
        Some(out) => Some(out),
        None => {
            normalize_timeline_photo_via_ffmpeg_bin(
                &crate::calls::video::ffmpeg_bin(),
                &bytes,
                fmt,
                orientation,
            )
            .await
        }
    };
    #[cfg(not(target_os = "macos"))]
    let normalized = normalize_timeline_photo_via_ffmpeg_bin(
        &crate::calls::video::ffmpeg_bin(),
        &bytes,
        fmt,
        orientation,
    )
    .await;

    let Some(out) = normalized else {
        return Err(bytes);
    };
    if out.len() <= 100 || out.len() > TIMELINE_PHOTO_MAX_BYTES {
        return Err(bytes);
    }
    if super::image_size::format(&out) != Some("jpg") {
        return Err(bytes);
    }
    let Some(out_meta) = super::image_size::inspect_jpeg(&out) else {
        return Err(bytes);
    };
    if out_meta.raw_width == 0
        || out_meta.raw_height == 0
        || out_meta.orientation != 1
        || out_meta.sof_marker != 0xc0
        || out_meta.precision != 8
        || out_meta.components != 3
    {
        return Err(bytes);
    }
    if expected_w > 0
        && expected_h > 0
        && (out_meta.raw_width != expected_w || out_meta.raw_height != expected_h)
    {
        return Err(bytes);
    }
    Ok((out, out_meta.raw_width, out_meta.raw_height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn inherited_video_file_produces_dimensions_duration_and_jpeg_without_leaving_a_temp_file() {
        let output = Command::new("ffmpeg").args(["-hide_banner","-loglevel","error","-threads","1",
            "-f","lavfi","-i","color=c=black:s=32x24:r=5","-t","0.4","-an","-c:v","mpeg4",
            "-movflags","frag_keyframe+empty_moov","-f","mp4","pipe:1"]).output().await.unwrap();
        assert!(output.status.success());
        let root = crate::test_support::Fixture::new();
        let inbox = super::super::file_inbox::FileInbox::new(&root.0,"fake-own",super::super::http::ZaloEndpoints::default(),
            "zpw_sek=fake-cookie","fake-agent",std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
        let file = inbox.probe_file(&output.stdout).unwrap();
        let (data,thumb) = probe(file).await;
        assert_eq!(data["width"],32);
        assert_eq!(data["height"],24);
        assert!(data["duration"].as_u64().is_some_and(|duration| (300..=500).contains(&duration)));
        assert!(thumb.unwrap().starts_with(b"\xff\xd8\xff"));
        for dir in std::fs::read_dir(&root.0).unwrap().map(Result::unwrap) {
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(),0);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn run_closes_stdout_immediately_when_output_exceeds_limit() {
        let file = File::open("/dev/null").unwrap();
        let res = tokio::time::timeout(
            Duration::from_secs(2),
            run(OsStr::new("sh"), file, &["-c", "dd if=/dev/zero bs=4096 count=100 2>/dev/null"], 1024),
        )
        .await;
        assert_eq!(res.unwrap(), None);
    }

    // Tài nguyên (B-cuocgoi): hết giờ ⇒ kill + wait, không để zombie.
    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn run_timeout_kills_and_reaps_the_child() {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let pidfile = std::env::temp_dir().join(format!("ralo-test-probe-run-{}-{nonce}.pid", std::process::id()));
        let script = format!("echo $$ > '{}'; exec sleep 30", pidfile.display());
        let started = std::time::Instant::now();
        let res = run_within(OsStr::new("sh"), File::open("/dev/null").unwrap(), &["-c", script.as_str()], 1024, Duration::from_millis(1500)).await;
        let pid = std::fs::read_to_string(&pidfile).unwrap_or_default().trim().to_owned();
        let _ = std::fs::remove_file(&pidfile);
        assert_eq!(res, None);
        assert!(started.elapsed() < Duration::from_secs(10), "không được chờ sleep 30");
        assert!(!pid.is_empty(), "sh chưa kịp ghi pid");
        assert!(!std::path::Path::new(&format!("/proc/{pid}")).exists(), "tiến trình hết giờ phải bị kill và wait (không còn zombie)");
    }

    #[tokio::test]
    async fn make_image_thumb_scales_portrait_and_landscape_preserving_ratio() {
        let root = crate::test_support::Fixture::new();
        for (name, src, expected) in [
            ("portrait.jpg", "testsrc2=s=960x1280", (360, 480)),
            ("landscape.jpg", "testsrc2=s=1280x720", (480, 270)),
        ] {
            let output = Command::new("ffmpeg")
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-threads",
                    "1",
                    "-f",
                    "lavfi",
                    "-i",
                    src,
                    "-frames:v",
                    "1",
                    "-q:v",
                    "2",
                    "-f",
                    "image2pipe",
                    "-c:v",
                    "mjpeg",
                    "pipe:1",
                ])
                .output()
                .await
                .unwrap();
            assert!(output.status.success(), "{name}: ffmpeg fixture failed");
            let orig = output.stdout;
            let path = root.0.join(name);
            std::fs::write(&path, &orig).unwrap();
            let file = File::open(&path).unwrap();
            let thumb = make_image_thumb(file).await.expect("thumb should be generated");
            assert!(thumb.starts_with(b"\xff\xd8\xff"), "{name}: not jpeg");
            assert!(thumb.len() < orig.len(), "{name}: thumb should be smaller than original");
            assert_eq!(
                crate::zalo::image_size::image_size(&thumb),
                expected,
                "{name}: unexpected thumb dimensions"
            );
        }
    }

    fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
        let len: u32 = u32::try_from(data.len()).unwrap();
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(data);
        let mut crc = flate2::Crc::new();
        crc.update(tag);
        crc.update(data);
        out.extend_from_slice(&crc.sum().to_be_bytes());
    }

    fn build_textured_png(width: u32, height: u32) -> Vec<u8> {
        use std::io::Write as _;
        use flate2::{Compression, write::ZlibEncoder};

        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

        let mut ihdr: Vec<u8> = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8u8, 2u8, 0u8, 0u8, 0u8]);
        png_chunk(&mut out, b"IHDR", &ihdr);

        let row_bytes: usize = 1 + (width as usize) * 3;
        let mut raw: Vec<u8> = Vec::with_capacity(row_bytes * (height as usize));
        for y in 0..height {
            raw.push(0u8);
            for x in 0..width {
                let r: u8 = (x.wrapping_mul(17) ^ y.wrapping_mul(31)) as u8;
                let g: u8 = (x.wrapping_mul(29).wrapping_add(y.wrapping_mul(13))) as u8;
                let b: u8 = ((x.wrapping_add(y)).wrapping_mul(19) ^ (x >> 2)) as u8;
                raw.push(r);
                raw.push(g);
                raw.push(b);
            }
        }

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(&raw).unwrap();
        let idat: Vec<u8> = enc.finish().unwrap();
        png_chunk(&mut out, b"IDAT", &idat);
        png_chunk(&mut out, b"IEND", &[]);
        out
    }

    fn fallback_webp_1280x720() -> Vec<u8> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        STANDARD
            .decode("UklGRk4AAABXRUJQVlA4TEEAAAAv/8SzAAdQvKIUuf8BBW3bMOUPvzuO6H+G//znP//5z3/+85///Oc///nPf/7zn//85z//+c9//vOf//znP/+rAQA=")
            .expect("valid base64 webp fixture")
    }

    #[test]
    fn sips_helpers_detect_extensions_and_avoid_upscaling_small_images() {
        assert_eq!(sips_input_ext(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"), "png");
        assert_eq!(sips_input_ext(b"RIFF\0\0\0\0WEBPVP8 "), "webp");
        assert_eq!(sips_input_ext(b"BM\x36\0\0\0"), "bmp");
        assert_eq!(sips_input_ext(b"GIF89a\x01\0\x01\0"), "gif");
        assert_eq!(sips_input_ext(b"\xff\xd8\xff\xe0\0\x10JFIF"), "jpg");
        assert_eq!(sips_input_ext(b"unknown-header"), "jpg");

        let input = std::path::Path::new("in.png");
        let output = std::path::Path::new("out.jpg");
        let max_edge: String = IMAGE_THUMB_MAX_EDGE.to_string();
        let expected_resized: Vec<std::ffi::OsString> = vec![
            "-Z".into(),
            max_edge.as_str().into(),
            "-s".into(),
            "format".into(),
            "jpeg".into(),
            "-s".into(),
            "formatOptions".into(),
            "75".into(),
            input.as_os_str().to_os_string(),
            "--out".into(),
            output.as_os_str().to_os_string(),
        ];
        assert_eq!(sips_args((960u32, 1280u32), input, output), expected_resized);
        assert_eq!(sips_args((0u32, 0u32), input, output), expected_resized);

        let expected_no_resize: Vec<std::ffi::OsString> = expected_resized[2..].to_vec();
        assert_eq!(sips_args((320u32, 240u32), input, output), expected_no_resize);
    }

    #[cfg(unix)]
    #[test]
    fn stage_sips_input_rewinds_streams_over_256k_and_cleans_temp_dir() {
        use std::io::{Seek, SeekFrom};
        use std::os::unix::fs::PermissionsExt;

        let mut payload: Vec<u8> = build_textured_png(960, 1280);
        if payload.len() <= 256 * 1024 + 4096 {
            payload.resize(256 * 1024 + 8192, 0x5au8);
        }
        let root = crate::test_support::Fixture::new();
        let src_path = root.0.join("src.png");
        std::fs::write(&src_path, &payload).unwrap();
        let mut file = File::open(&src_path).unwrap();
        file.seek(SeekFrom::Start(64u64)).unwrap();

        let (guard, in_path, out_path, dims) =
            stage_sips_input(file).expect("stage_sips_input should succeed");
        assert_eq!(in_path.file_name(), Some(OsStr::new("in.png")));
        assert_eq!(out_path.file_name(), Some(OsStr::new("out.jpg")));
        assert_eq!(dims, (960u32, 1280u32));
        assert_eq!(std::fs::read(&in_path).unwrap(), payload);

        let dir = guard.0.clone();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&in_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(guard);
        assert!(!dir.exists(), "temp dir must be removed on drop");
    }

    #[tokio::test]
    async fn make_image_thumb_scales_real_png_and_webp_preserving_ratio() {
        let root = crate::test_support::Fixture::new();
        let png_bytes: Vec<u8> = build_textured_png(960, 1280);
        let webp_path = root.0.join("src.webp");
        let webp_bytes: Vec<u8> = match Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-threads",
                "1",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=1280x720",
                "-frames:v",
                "1",
                "-c:v",
                "libwebp",
                "-f",
                "webp",
            ])
            .arg(&webp_path)
            .output()
            .await
        {
            Ok(out) if out.status.success() => std::fs::read(&webp_path)
                .ok()
                .filter(|b| !b.is_empty())
                .unwrap_or_else(fallback_webp_1280x720),
            _ => fallback_webp_1280x720(),
        };

        for (name, orig, expected_fmt, expected_src_dims, expected_thumb_dims) in [
            ("portrait.png", png_bytes, "png", (960u32, 1280u32), (360u32, 480u32)),
            ("landscape.webp", webp_bytes, "webp", (1280u32, 720u32), (480u32, 270u32)),
        ] {
            assert_eq!(
                crate::zalo::image_size::format(&orig),
                Some(expected_fmt),
                "{name}: unexpected format"
            );
            assert_eq!(
                crate::zalo::image_size::image_size(&orig),
                expected_src_dims,
                "{name}: unexpected source dimensions"
            );
            let path = root.0.join(name);
            std::fs::write(&path, &orig).unwrap();
            let file = File::open(&path).unwrap();
            let thumb = make_image_thumb(file).await.expect("thumb should be generated");
            assert!(thumb.starts_with(b"\xff\xd8\xff"), "{name}: not jpeg");
            assert_eq!(
                crate::zalo::image_size::image_size(&thumb),
                expected_thumb_dims,
                "{name}: unexpected thumb dimensions"
            );
            if orig.len() > 16 * 1024 {
                assert!(thumb.len() < orig.len(), "{name}: thumb should be smaller than original");
            }
        }
    }

    fn build_quadrant_rgb24(
        width: u32,
        height: u32,
        tl: [u8; 3],
        tr: [u8; 3],
        bl: [u8; 3],
        br: [u8; 3],
    ) -> Vec<u8> {
        let mut rgb: Vec<u8> = Vec::with_capacity((width as usize) * (height as usize) * 3);
        let half_w: u32 = width / 2;
        let half_h: u32 = height / 2;
        for y in 0..height {
            for x in 0..width {
                let px = match (x < half_w, y < half_h) {
                    (true, true) => tl,
                    (false, true) => tr,
                    (true, false) => bl,
                    (false, false) => br,
                };
                rgb.extend_from_slice(&px);
            }
        }
        rgb
    }

    fn build_quadrant_png(width: u32, height: u32) -> Vec<u8> {
        use std::io::Write as _;
        use flate2::{Compression, write::ZlibEncoder};

        let mut out: Vec<u8> = Vec::new();
        out.extend_from_slice(b"\x89PNG\r\n\x1a\n");

        let mut ihdr: Vec<u8> = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8_u8, 2_u8, 0_u8, 0_u8, 0_u8]);
        png_chunk(&mut out, b"IHDR", &ihdr);

        let rgb = build_quadrant_rgb24(
            width,
            height,
            [255_u8, 0_u8, 0_u8],
            [0_u8, 255_u8, 0_u8],
            [0_u8, 0_u8, 255_u8],
            [255_u8, 255_u8, 0_u8],
        );
        let stride: usize = (width as usize) * 3;
        let mut raw: Vec<u8> = Vec::with_capacity((stride + 1) * (height as usize));
        for y in 0..(height as usize) {
            raw.push(0_u8);
            raw.extend_from_slice(&rgb[y * stride..(y + 1) * stride]);
        }

        let mut enc = ZlibEncoder::new(Vec::new(), Compression::fast());
        enc.write_all(&raw).unwrap();
        let idat: Vec<u8> = enc.finish().unwrap();
        png_chunk(&mut out, b"IDAT", &idat);
        png_chunk(&mut out, b"IEND", &[]);
        out
    }

    fn exif_app1_orient6_le() -> Vec<u8> {
        let mut seg: Vec<u8> = Vec::with_capacity(36);
        seg.extend_from_slice(&[0xff_u8, 0xe1_u8]);
        seg.extend_from_slice(&34_u16.to_be_bytes());
        seg.extend_from_slice(b"Exif\0\0");
        seg.extend_from_slice(b"II");
        seg.extend_from_slice(&0x002a_u16.to_le_bytes());
        seg.extend_from_slice(&8_u32.to_le_bytes());
        seg.extend_from_slice(&1_u16.to_le_bytes());
        seg.extend_from_slice(&0x0112_u16.to_le_bytes());
        seg.extend_from_slice(&3_u16.to_le_bytes());
        seg.extend_from_slice(&1_u32.to_le_bytes());
        seg.extend_from_slice(&6_u16.to_le_bytes());
        seg.extend_from_slice(&[0_u8, 0_u8]);
        seg.extend_from_slice(&0_u32.to_le_bytes());
        seg
    }

    async fn encode_rgb24_to_jpeg(
        rgb: &[u8],
        width: u32,
        height: u32,
        vf: Option<&str>,
    ) -> Vec<u8> {
        use tokio::io::AsyncWriteExt as _;

        let size: String = format!("{width}x{height}");
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
        ])
        .arg(&size)
        .args(["-i", "pipe:0", "-frames:v", "1"]);
        if let Some(filter) = vf {
            cmd.args(["-vf", filter]);
        }
        let mut child = cmd
            .args(["-q:v", "2", "-f", "image2pipe", "-c:v", "mjpeg", "pipe:1"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("spawn ffmpeg encoder");

        let mut stdin = child.stdin.take().expect("stdin piped");
        let input: Vec<u8> = rgb.to_vec();
        let writer = tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        });
        let output = child
            .wait_with_output()
            .await
            .expect("ffmpeg encoder output");
        let _ = writer.await;
        assert!(output.status.success(), "ffmpeg encoder failed");
        output.stdout
    }

    async fn decode_jpeg_rgb24(jpeg: &[u8]) -> Vec<u8> {
        use tokio::io::AsyncWriteExt as _;

        let mut child = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-threads",
                "1",
                "-noautorotate",
                "-f",
                "jpeg_pipe",
                "-i",
                "pipe:0",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("spawn ffmpeg decoder");

        let mut stdin = child.stdin.take().expect("stdin piped");
        let input: Vec<u8> = jpeg.to_vec();
        let writer = tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        });
        let output = child
            .wait_with_output()
            .await
            .expect("ffmpeg decoder output");
        let _ = writer.await;
        assert!(output.status.success(), "ffmpeg decoder failed");
        output.stdout
    }

    fn sample_rgb(rgb: &[u8], width: u32, x: u32, y: u32) -> [u8; 3] {
        let idx: usize = ((y as usize) * (width as usize) + (x as usize)) * 3;
        [rgb[idx], rgb[idx + 1], rgb[idx + 2]]
    }

    fn assert_rgb_near(actual: [u8; 3], expected: [u8; 3], tol: u8, label: &str) {
        for c in 0..3 {
            assert!(
                actual[c].abs_diff(expected[c]) <= tol,
                "{label}: channel {c} actual={actual:?} expected={expected:?} (tol={tol})"
            );
        }
    }

    fn assert_quadrants_upright(rgb: &[u8], width: u32, height: u32, case: &str) {
        assert_eq!(rgb.len(), (width as usize) * (height as usize) * 3, "{case}: size mismatch");
        assert_rgb_near(sample_rgb(rgb, width, width / 4, height / 4), [255, 0, 0], 35, &format!("{case} TL"));
        assert_rgb_near(sample_rgb(rgb, width, width * 3 / 4, height / 4), [0, 255, 0], 35, &format!("{case} TR"));
        assert_rgb_near(sample_rgb(rgb, width, width / 4, height * 3 / 4), [0, 0, 255], 35, &format!("{case} BL"));
        assert_rgb_near(sample_rgb(rgb, width, width * 3 / 4, height * 3 / 4), [255, 255, 0], 35, &format!("{case} BR"));
    }

    #[test]
    fn timeline_photo_filter_and_sips_args_cover_all_8_exif_orientations() {
        assert_eq!(timeline_photo_ffmpeg_demuxer("jpg"), Some("jpeg_pipe"));
        assert_eq!(timeline_photo_ffmpeg_demuxer("png"), Some("png_pipe"));
        assert_eq!(timeline_photo_ffmpeg_demuxer("webp"), Some("webp_pipe"));
        assert_eq!(timeline_photo_ffmpeg_demuxer("gif"), None);
        assert_eq!(timeline_photo_ffmpeg_demuxer("bmp"), None);

        let expected_filters: [(u16, &str); 10] = [
            (0, "format=yuvj420p"),
            (1, "format=yuvj420p"),
            (2, "hflip,format=yuvj420p"),
            (3, "hflip,vflip,format=yuvj420p"),
            (4, "vflip,format=yuvj420p"),
            (5, "transpose=0,format=yuvj420p"),
            (6, "transpose=1,format=yuvj420p"),
            (7, "transpose=3,format=yuvj420p"),
            (8, "transpose=2,format=yuvj420p"),
            (9, "format=yuvj420p"),
        ];
        for (orient, expected) in expected_filters {
            assert_eq!(
                timeline_photo_ffmpeg_filter(orient),
                expected,
                "orientation {orient}"
            );
        }

        let input = std::path::Path::new("in.jpg");
        let output = std::path::Path::new("out.jpg");
        let profile = std::path::Path::new("/System/Library/ColorSync/Profiles/sRGB Profile.icc");
        let expected_ops: [(u16, &[&str]); 8] = [
            (1, &[]),
            (2, &["-f", "horizontal"]),
            (3, &["-r", "180"]),
            (4, &["-f", "vertical"]),
            (5, &["-f", "horizontal", "-r", "270"]),
            (6, &["-r", "90"]),
            (7, &["-f", "horizontal", "-r", "90"]),
            (8, &["-r", "270"]),
        ];
        for (orient, ops) in expected_ops {
            let mut with_profile: Vec<std::ffi::OsString> =
                ops.iter().map(|s| (*s).into()).collect();
            with_profile.extend([
                "-m".into(),
                profile.as_os_str().to_os_string(),
                "-s".into(),
                "format".into(),
                "jpeg".into(),
                "-s".into(),
                "formatOptions".into(),
                "88".into(),
                input.as_os_str().to_os_string(),
                "--out".into(),
                output.as_os_str().to_os_string(),
            ]);
            assert_eq!(
                timeline_photo_sips_args(orient, Some(profile), input, output),
                with_profile,
                "sips args with profile for orientation {orient}"
            );

            let mut without_profile: Vec<std::ffi::OsString> =
                ops.iter().map(|s| (*s).into()).collect();
            without_profile.extend([
                "-s".into(),
                "format".into(),
                "jpeg".into(),
                "-s".into(),
                "formatOptions".into(),
                "88".into(),
                input.as_os_str().to_os_string(),
                "--out".into(),
                output.as_os_str().to_os_string(),
            ]);
            assert_eq!(
                timeline_photo_sips_args(orient, None, input, output),
                without_profile,
                "sips args without profile for orientation {orient}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn stage_timeline_sips_input_resets_exif_orientation_and_cleans_up() {
        use std::os::unix::fs::PermissionsExt;

        let mut jpeg: Vec<u8> = vec![0xff_u8, 0xd8_u8];
        jpeg.extend_from_slice(&exif_app1_orient6_le());
        jpeg.extend_from_slice(&[
            0xff_u8, 0xc0_u8, 0x00_u8, 0x11_u8, 0x08_u8, 0x04_u8, 0x9b_u8, 0x09_u8, 0xfc_u8,
            0x03_u8, 0x01_u8, 0x22_u8, 0x00_u8, 0x02_u8, 0x11_u8, 0x01_u8, 0x03_u8, 0x11_u8,
            0x01_u8, 0xff_u8, 0xda_u8, 0x00_u8, 0x04_u8, 0x00_u8, 0x00_u8, 0xff_u8, 0xd9_u8,
        ]);
        assert_eq!(
            super::super::image_size::inspect_jpeg(&jpeg)
                .expect("input meta")
                .orientation,
            6
        );

        let (guard, in_path, out_path) =
            stage_timeline_sips_input(&jpeg, "jpg", 6).expect("stage_timeline_sips_input");
        assert_eq!(in_path.file_name(), Some(OsStr::new("in.jpg")));
        assert_eq!(out_path.file_name(), Some(OsStr::new("out.jpg")));
        let dir = guard.0.clone();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&in_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let staged = std::fs::read(&in_path).unwrap();
        assert_eq!(
            super::super::image_size::inspect_jpeg(&staged)
                .expect("staged meta")
                .orientation,
            1
        );
        assert_eq!(
            super::super::image_size::inspect_jpeg(&jpeg)
                .expect("original meta untouched")
                .orientation,
            6
        );
        drop(guard);
        assert!(!dir.exists(), "temp dir must be removed on drop");
    }

    #[tokio::test]
    async fn normalize_timeline_photo_preserves_pixels_and_dims_for_odd_1179x2556_png_and_exif6_jpeg() {
        let png = build_quadrant_png(1179, 2556);
        let (out_png, w_png, h_png) = normalize_timeline_photo(png)
            .await
            .expect("normalize 1179x2556 png");
        assert_eq!((w_png, h_png), (1179, 2556));
        let meta_png = super::super::image_size::inspect_jpeg(&out_png).expect("png out meta");
        assert!(meta_png.is_timeline_safe_baseline());
        assert_eq!((meta_png.raw_width, meta_png.raw_height), (1179, 2556));
        assert_eq!(meta_png.orientation, 1);
        let rgb_png = decode_jpeg_rgb24(&out_png).await;
        assert_quadrants_upright(&rgb_png, 1179, 2556, "png 1179x2556");

        // EXIF=6 rotates 90° CW: (x_src, y_src) on (2556x1179) -> (1178 - y_src, x_src) on (1179x2556).
        // So sensor TL->TR (green), TR->BR (yellow), BL->TL (red), BR->BL (blue).
        let sensor_rgb = build_quadrant_rgb24(
            2556,
            1179,
            [0_u8, 255_u8, 0_u8],
            [255_u8, 255_u8, 0_u8],
            [255_u8, 0_u8, 0_u8],
            [0_u8, 0_u8, 255_u8],
        );
        let raw_jpeg = encode_rgb24_to_jpeg(&sensor_rgb, 2556, 1179, None).await;
        assert!(raw_jpeg.starts_with(b"\xff\xd8"));
        let mut exif6_jpeg: Vec<u8> = Vec::with_capacity(raw_jpeg.len() + 36);
        exif6_jpeg.extend_from_slice(b"\xff\xd8");
        exif6_jpeg.extend_from_slice(&exif_app1_orient6_le());
        exif6_jpeg.extend_from_slice(&raw_jpeg[2..]);
        let in_meta = super::super::image_size::inspect_jpeg(&exif6_jpeg).expect("exif6 in meta");
        assert_eq!((in_meta.raw_width, in_meta.raw_height), (2556, 1179));
        assert_eq!((in_meta.display_width, in_meta.display_height), (1179, 2556));
        assert_eq!(in_meta.orientation, 6);
        assert!(!in_meta.is_timeline_safe_baseline());

        let (out_exif, w_exif, h_exif) = normalize_timeline_photo(exif6_jpeg)
            .await
            .expect("normalize exif6 jpeg");
        assert_eq!((w_exif, h_exif), (1179, 2556));
        let meta_exif = super::super::image_size::inspect_jpeg(&out_exif).expect("exif6 out meta");
        assert!(meta_exif.is_timeline_safe_baseline());
        assert_eq!((meta_exif.raw_width, meta_exif.raw_height), (1179, 2556));
        assert_eq!(meta_exif.orientation, 1);
        let rgb_exif = decode_jpeg_rgb24(&out_exif).await;
        assert_quadrants_upright(&rgb_exif, 1179, 2556, "exif6 2556x1179->1179x2556");

        let rgb_444_src = build_quadrant_rgb24(
            333,
            555,
            [255_u8, 0_u8, 0_u8],
            [0_u8, 255_u8, 0_u8],
            [0_u8, 0_u8, 255_u8],
            [255_u8, 255_u8, 0_u8],
        );
        let jpeg_444 =
            encode_rgb24_to_jpeg(&rgb_444_src, 333, 555, Some("format=yuvj444p")).await;
        let in_444_meta =
            super::super::image_size::inspect_jpeg(&jpeg_444).expect("yuv444 in meta");
        assert!(!in_444_meta.is_yuv420);
        assert!(!in_444_meta.is_timeline_safe_baseline());

        let (out_444, w_444, h_444) = normalize_timeline_photo(jpeg_444)
            .await
            .expect("normalize yuv444 333x555 jpeg");
        assert_eq!((w_444, h_444), (333, 555));
        let meta_444 = super::super::image_size::inspect_jpeg(&out_444).expect("yuv444 out meta");
        assert!(meta_444.is_timeline_safe_baseline());
        assert!(meta_444.is_yuv420);
        assert_eq!((meta_444.raw_width, meta_444.raw_height), (333, 555));
        let rgb_444 = decode_jpeg_rgb24(&out_444).await;
        assert_quadrants_upright(&rgb_444, 333, 555, "yuv444 333x555");
    }
}
