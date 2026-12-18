use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::gui::views::player_view::format_file_size;

fn copy_to_clipboard(text: &str) {
    let t = text.to_string();
    std::thread::spawn(move || {
        let Ok(mut clipboard) = arboard::Clipboard::new() else { return };
        // On Linux the copied text lives in this process: keep serving it until
        // something else is copied.
        #[cfg(target_os = "linux")]
        {
            use arboard::SetExtLinux;
            let _ = clipboard.set().wait().text(t);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = clipboard.set_text(t);
    });
}

#[allow(dead_code)]
fn get_local_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let addr = socket.local_addr().ok()?;
    Some(addr.ip().to_string())
}

#[derive(Clone, Debug, Default)]
pub struct ShareState {
    pub is_sharing: bool,
    pub sharing_path: Option<PathBuf>,
    pub filename: String,
    pub file_size_str: String,
    pub public_url: Option<String>,
    pub local_url: Option<String>,
    pub last_shared_url: Option<String>,
    pub status_message: Option<String>,
    pub port: Option<u16>,
    /// Picture for link previews (`/thumb.jpg`), and the shared video's size.
    pub thumb: Option<PathBuf>,
    pub video_size: (u32, u32),
    /// Smaller copy served to link previews such as Discord.
    pub preview_video: Option<PathBuf>,
}

pub static GLOBAL_SHARE_STATE: std::sync::LazyLock<Arc<Mutex<ShareState>>> =
    std::sync::LazyLock::new(|| Arc::new(Mutex::new(ShareState::default())));

static TUNNEL_PROCESS: Mutex<Option<Child>> = Mutex::new(None);
static FASTSTART_TEMP_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static SERVER_RUNNING: AtomicBool = AtomicBool::new(false);
static SHARE_SESSION_ID: AtomicU64 = AtomicU64::new(0);

pub fn upload_and_share_clip(path: PathBuf) {
    std::thread::spawn(move || {
        start_live_share_internal(path);
    });
}

pub fn start_live_share(path: PathBuf) {
    std::thread::spawn(move || {
        start_live_share_internal(path);
    });
}

fn prepare_faststart_video(original_path: &Path, session_id: u64) -> Option<PathBuf> {
    let mut head_buf = vec![0u8; 65536];
    let has_fast_moov = std::fs::File::open(original_path)
        .and_then(|mut f| {
            let n = f.read(&mut head_buf)?;
            Ok(head_buf[..n].windows(4).any(|w| w == b"moov"))
        })
        .unwrap_or(false);

    if has_fast_moov {
        return None;
    }

    let tmp_path = std::env::temp_dir().join(format!("lapse_faststart_{}.mp4", session_id));
    let status = crate::utils::ffmpeg_cmd()
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-y",
            "-i",
        ])
        .arg(original_path)
        .args([
            "-c",
            "copy",
            "-movflags",
            "+faststart",
        ])
        .arg(&tmp_path)
        .status();

    if status.map(|s| s.success()).unwrap_or(false) && tmp_path.exists() {
        Some(tmp_path)
    } else {
        let _ = std::fs::remove_file(&tmp_path);
        None
    }
}

/// The clip's video codec, e.g. "h264" or "av1".
fn video_codec(path: &Path) -> Option<String> {
    let out = crate::utils::ffprobe_cmd()
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=codec_name", "-of", "default=nw=1:nk=1"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|c| !c.is_empty())
}

/// Discord (and some browsers) only play H.264 from a link, and browsers only play the
/// first audio track, which in a clip with a track per app can be silent. Such a clip is
/// first turned into a web copy: H.264, at most 1080p, every track mixed into one.
/// Returns None for an H.264 clip with one audio track, or when the copy fails (the clip
/// is shared as it is).
fn web_copy(path: &Path, filename: &str) -> Option<PathBuf> {
    let tracks = crate::export::audio_stream_count(path);
    if video_codec(path).map_or(true, |c| c == "h264") && tracks <= 1 {
        return None;
    }
    share_copy(path, tracks, crate::export::ExportPreset::Web, &format!("Preparing a copy browsers can play: {}", filename))
}

/// The copy Discord's link preview gets: under 10 MB. Discord downloads the whole video
/// before it shows a player, and gives up when that takes long over a home upload.
fn preview_copy(path: &Path, filename: &str) -> Option<PathBuf> {
    if std::fs::metadata(path).ok()?.len() <= crate::export::DISCORD_LIMIT_BYTES {
        return None;
    }
    let tracks = crate::export::audio_stream_count(path);
    share_copy(path, tracks, crate::export::ExportPreset::Discord, &format!("Preparing the Discord preview: {}", filename))
}

/// Exports the whole clip with `preset` into the share folder, showing progress.
fn share_copy(path: &Path, tracks: usize, preset: crate::export::ExportPreset, status: &str) -> Option<PathBuf> {
    let mut audio = crate::export::AudioMix::default();
    audio.init_tracks(&crate::tracks::load_for(path, tracks));
    let req = crate::export::ExportRequest { effects: Default::default(),
        input: path.to_path_buf(),
        start: 0.0,
        end: crate::clip_index::probe_duration(path),
        preset,
        audio,
        output: crate::export::share_output(path, preset),
        crop: None,
        overlays: Vec::new(),
    };
    let job = crate::export::start(req);
    loop {
        match job.state() {
            crate::export::ExportState::Running { fraction, .. } => {
                if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
                    st.status_message = Some(format!("{} ({:.0}%)", status, fraction * 100.0));
                }
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            crate::export::ExportState::Done { path, bytes } => {
                log_share(&format!("{:?} copy ready: {:.1} MB", preset, bytes as f64 / 1e6));
                return Some(path);
            }
            crate::export::ExportState::Failed(e) => {
                log_share(&format!("{:?} copy failed: {}", preset, e));
                return None;
            }
            _ => return None,
        }
    }
}

/// A frame of the clip for link previews: Discord shows a video from a page only when
/// the page also has a picture.
fn preview_image(video: &Path) -> Option<PathBuf> {
    let out = crate::export::share_dir().join("preview.jpg");
    let _ = std::fs::create_dir_all(crate::export::share_dir());
    for seek in ["1", "0"] {
        let ok = crate::utils::ffmpeg_cmd()
            .args(["-nostdin", "-loglevel", "error", "-ss", seek, "-i"])
            .arg(video)
            .args(["-vf", "scale=1280:-2", "-frames:v", "1", "-q:v", "3", "-update", "1", "-y"])
            .arg(&out)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok && out.exists() {
            return Some(out);
        }
    }
    None
}

fn start_live_share_internal(path: PathBuf) {
    stop_live_share();

    let filename = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.is_sharing = true;
        st.sharing_path = Some(path.clone());
        st.public_url = None;
        st.last_shared_url = None;
    }
    log_share(&format!(
        "sharing {} ({:.1} MB, {}, {} audio tracks)",
        filename,
        std::fs::metadata(&path).map_or(0, |m| m.len()) as f64 / 1e6,
        video_codec(&path).unwrap_or_else(|| "unknown codec".into()),
        crate::export::audio_stream_count(&path)
    ));
    let path = web_copy(&path, &filename).unwrap_or(path);
    let preview_video = preview_copy(&path, &filename);
    let thumb = preview_image(&path);
    let video_size = crate::export::probe_video_dimensions(&path);

    let session_id = SHARE_SESSION_ID.fetch_add(1, Ordering::SeqCst) + 1;
    let file_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let size_str = format_file_size(file_bytes);

    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.is_sharing = true;
        st.sharing_path = Some(path.clone());
        st.filename = filename.clone();
        st.file_size_str = size_str.clone();
        st.public_url = None;
        st.local_url = None;
        st.last_shared_url = None;
        st.status_message = Some(format!("Starting high-speed stream server & tunnel for {} ({})...", filename, size_str));
        st.port = None;
        st.thumb = thumb;
        st.video_size = video_size;
        st.preview_video = preview_video;
    }

    let listener = match TcpListener::bind("0.0.0.0:0") {
        Ok(l) => l,
        Err(_) => {
            if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
                st.status_message = Some("Failed to bind local stream port".into());
                st.is_sharing = false;
            }
            return;
        }
    };

    let port = match listener.local_addr() {
        Ok(addr) => addr.port(),
        Err(_) => return,
    };

    let _ = listener.set_nonblocking(true);

    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.port = Some(port);
        st.status_message = Some(format!("Connecting high-speed Cloudflare edge tunnel for {} ({})...", filename, size_str));
    }

    crate::utils::send_notification(
        "Lapse - Live Clip Sharing",
        &format!("Connecting high-speed stream proxy for {} ({})...", filename, size_str),
        "emblem-shared",
    );

    SERVER_RUNNING.store(true, Ordering::SeqCst);

    let active_video_path = Arc::new(Mutex::new(path.clone()));
    let fallback_video_path = path.clone();

    let active_for_faststart = Arc::clone(&active_video_path);
    let orig_for_faststart = path.clone();
    std::thread::spawn(move || {
        if let Some(fast_path) = prepare_faststart_video(&orig_for_faststart, session_id) {
            if SHARE_SESSION_ID.load(Ordering::SeqCst) == session_id && SERVER_RUNNING.load(Ordering::SeqCst) {
                if let Ok(mut active) = active_for_faststart.lock() {
                    *active = fast_path.clone();
                }
                if let Ok(mut slot) = FASTSTART_TEMP_FILE.lock() {
                    if let Some(old) = slot.replace(fast_path) {
                        let _ = std::fs::remove_file(old);
                    }
                }
            } else {
                let _ = std::fs::remove_file(fast_path);
            }
        }
    });

    let orig_name = filename.clone();
    let srv_size_str = size_str.clone();
    std::thread::spawn(move || {
        run_stream_server(listener, active_video_path, fallback_video_path, orig_name, srv_size_str);
    });

    std::thread::spawn(move || {
        run_tunnel_client(port, filename);
    });
}

pub fn stop_live_share() {
    SERVER_RUNNING.store(false, Ordering::SeqCst);

    let old_temp = FASTSTART_TEMP_FILE.lock().ok().and_then(|mut g| g.take());
    let mut child = TUNNEL_PROCESS.lock().ok().and_then(|mut g| g.take());

    std::thread::spawn(move || {
        if let Some(ref mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
        if let Some(tmp) = old_temp {
            let _ = std::fs::remove_file(tmp);
        }
    });

    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.is_sharing = false;
        st.sharing_path = None;
        st.filename.clear();
        st.file_size_str.clear();
        st.public_url = None;
        st.local_url = None;
        st.status_message = None;
        st.port = None;
        st.thumb = None;
        st.preview_video = None;
    }
}

/// Stops sharing but leaves the status message visible so the user sees why.
fn stop_live_share_keep_message() {
    let msg = GLOBAL_SHARE_STATE.lock().ok().and_then(|st| st.status_message.clone());
    stop_live_share();
    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.status_message = msg;
    }
}

fn run_stream_server(
    listener: TcpListener,
    active_video_path: Arc<Mutex<PathBuf>>,
    fallback_video_path: PathBuf,
    display_filename: String,
    file_size_str: String,
) {
    while SERVER_RUNNING.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _)) => {
                // On Windows the connection inherits the listener's non-blocking mode, and
                // sending a video stopped after ~2 MB when the send buffer was full.
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let v_path = active_video_path
                    .lock()
                    .map(|p| p.clone())
                    .unwrap_or_else(|_| fallback_video_path.clone());
                let fb_path = fallback_video_path.clone();
                let d_name = display_filename.clone();
                let f_size = file_size_str.clone();
                std::thread::spawn(move || {
                    let _ = handle_http_client(&mut stream, &v_path, &fb_path, &d_name, &f_size);
                });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(_) => break,
        }
    }
}

fn handle_http_client(
    stream: &mut TcpStream,
    video_path: &Path,
    fallback_path: &Path,
    display_filename: &str,
    file_size_str: &str,
) {
    let cloned = match stream.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut reader = BufReader::new(cloned);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }

    let mut range_header: Option<String> = None;
    let mut host_header: String = "localhost".into();
    let mut accept_header: String = String::new();
    let mut user_agent: String = String::new();
    let mut sec_fetch_dest: String = String::new();

    loop {
        let mut header_line = String::new();
        if reader.read_line(&mut header_line).is_err() || header_line.trim().is_empty() {
            break;
        }
        let lower = header_line.to_lowercase();
        if lower.starts_with("range:") {
            range_header = Some(header_line.trim().to_string());
        } else if lower.starts_with("host:") {
            if let Some((_, h)) = header_line.split_once(':') {
                host_header = h.trim().to_string();
            }
        } else if lower.starts_with("accept:") {
            if let Some((_, a)) = header_line.split_once(':') {
                accept_header = a.trim().to_lowercase();
            }
        } else if lower.starts_with("user-agent:") {
            if let Some((_, u)) = header_line.split_once(':') {
                user_agent = u.trim().to_lowercase();
            }
        } else if lower.starts_with("sec-fetch-dest:") {
            if let Some((_, d)) = header_line.split_once(':') {
                sec_fetch_dest = d.trim().to_lowercase();
            }
        }
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        return;
    }
    let method = parts[0];
    let is_head = method.eq_ignore_ascii_case("HEAD");
    let raw_target = parts[1];
    let (clean_path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));

    let is_download = query.contains("download=1");
    let force_raw = query.contains("raw=1")
        || is_download
        || clean_path.starts_with("/video")
        || clean_path.starts_with("/stream")
        || sec_fetch_dest == "video"
        || sec_fetch_dest == "audio"
        || sec_fetch_dest == "empty";

    if clean_path == "/thumb.jpg" {
        log_share(&format!("{} {} ({})", method, clean_path, user_agent));
        serve_preview_image(stream, is_head);
        return;
    }

    // Link previews (Discord, Telegram, ...) read the page's tags: the picture and the
    // video address. Fed the video itself, Discord downloads all of it first and gives up
    // when that takes long, as it does over a home upload.
    let is_link_preview = ["discord", "telegram", "twitter", "slack", "whatsapp", "bot"]
        .iter()
        .any(|bot| user_agent.contains(bot));
    let is_page = matches!(clean_path, "/" | "/clip" | "/player" | "/index.html");
    if is_page && !force_raw && (is_link_preview || clean_path == "/player" || clean_path == "/index.html") {
        log_share(&format!("{} {} page ({})", method, clean_path, user_agent));
        serve_html_player(stream, display_filename, file_size_str, &host_header, is_head);
        return;
    }

    if force_raw || clean_path.ends_with(".mp4") || is_page {
        let is_bot_or_media = is_link_preview
            || user_agent.contains("lavf")
            || user_agent.contains("ffmpeg")
            || user_agent.contains("vlc")
            || user_agent.contains("mpv")
            || user_agent.contains("curl");

        let is_browser_document = !force_raw
            && range_header.is_none()
            && !is_head
            && accept_header.contains("text/html")
            && !is_bot_or_media;

        if is_browser_document {
            serve_html_player(stream, display_filename, file_size_str, &host_header, is_head);
        } else {
            let asked = format!("{} {} {}", method, clean_path, range_header.as_deref().unwrap_or("no range"));
            let began = std::time::Instant::now();
            let preview = is_link_preview
                .then(|| GLOBAL_SHARE_STATE.lock().ok().and_then(|st| st.preview_video.clone()))
                .flatten();
            let sent = serve_video_stream(
                stream,
                preview.as_deref().unwrap_or(video_path),
                fallback_path,
                display_filename,
                range_header,
                is_head,
                is_download,
            );
            log_share(&format!(
                "{} -> {:.1} MB in {:.1} s ({})",
                asked,
                sent as f64 / 1e6,
                began.elapsed().as_secs_f64(),
                user_agent
            ));
        }
        return;
    }

    let not_found = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(not_found.as_bytes());
}

fn serve_preview_image(stream: &mut TcpStream, is_head: bool) {
    let image = GLOBAL_SHARE_STATE
        .lock()
        .ok()
        .and_then(|st| st.thumb.clone())
        .and_then(|p| std::fs::read(p).ok());
    let Some(image) = image else {
        let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nCache-Control: public, max-age=86400\r\nConnection: close\r\n\r\n",
        image.len()
    );
    if stream.write_all(head.as_bytes()).is_ok() && !is_head {
        let _ = stream.write_all(&image);
    }
}

fn serve_html_player(
    stream: &mut TcpStream,
    display_filename: &str,
    file_size_str: &str,
    host: &str,
    is_head: bool,
) {
    let (thumb, size) = GLOBAL_SHARE_STATE
        .lock()
        .map(|st| (st.thumb.is_some(), st.video_size))
        .unwrap_or((false, (0, 0)));
    let html = render_web_player_html(display_filename, file_size_str, host, size, thumb);
    let response = format!(
        "HTTP/1.1 200 OK\r\n\
        Content-Type: text/html; charset=utf-8\r\n\
        Content-Length: {}\r\n\
        Cache-Control: no-cache\r\n\
        Connection: close\r\n\r\n",
        html.len()
    );

    if is_head {
        let _ = stream.write_all(response.as_bytes());
    } else {
        let mut full = response.into_bytes();
        full.extend_from_slice(html.as_bytes());
        let _ = stream.write_all(&full);
    }
}

fn serve_video_stream(
    stream: &mut TcpStream,
    video_path: &Path,
    fallback_path: &Path,
    display_filename: &str,
    range_header: Option<String>,
    is_head: bool,
    is_download: bool,
) -> u64 {
    let mut sent = 0;
    let mut file = match std::fs::File::open(video_path).or_else(|_| std::fs::File::open(fallback_path)) {
        Ok(f) => f,
        Err(_) => {
            let res = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(res.as_bytes());
            return 0;
        }
    };

    let file_size = match file.metadata() {
        Ok(m) => m.len(),
        Err(_) => return 0,
    };

    let disposition = if is_download { "attachment" } else { "inline" };

    if let Some(range_str) = range_header {
        if let Some(eq_idx) = range_str.find('=') {
            let spec = &range_str[eq_idx + 1..].trim();
            let dash_parts: Vec<&str> = spec.split('-').collect();
            let start: u64 = dash_parts.first().and_then(|s| s.parse().ok()).unwrap_or(0);
            let end: u64 = dash_parts
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(file_size.saturating_sub(1));

            let end = end.min(file_size.saturating_sub(1));
            let chunk_size = if end >= start { end - start + 1 } else { 0 };

            if file.seek(SeekFrom::Start(start)).is_ok() {
                let response_headers = format!(
                    "HTTP/1.1 206 Partial Content\r\n\
                    Content-Type: video/mp4\r\n\
                    Content-Disposition: {}; filename=\"{}\"\r\n\
                    Content-Range: bytes {}-{}/{}\r\n\
                    Content-Length: {}\r\n\
                    Accept-Ranges: bytes\r\n\
                    Cache-Control: public, max-age=86400\r\n\
                    X-Content-Type-Options: nosniff\r\n\
                    Access-Control-Allow-Origin: *\r\n\
                    Connection: close\r\n\r\n",
                    disposition, display_filename, start, end, file_size, chunk_size
                );

                if stream.write_all(response_headers.as_bytes()).is_ok() && !is_head {
                    let mut buffer = vec![0u8; 1024 * 1024];
                    let mut remaining = chunk_size;
                    while remaining > 0 {
                        let to_read = remaining.min(buffer.len() as u64) as usize;
                        match file.read(&mut buffer[..to_read]) {
                            Ok(0) => break,
                            Ok(n) => {
                                if stream.write_all(&buffer[..n]).is_err() {
                                    break;
                                }
                                remaining -= n as u64;
                                sent += n as u64;
                            }
                            Err(_) => break,
                        }
                    }
                    let _ = stream.flush();
                }
                return sent;
            }
        }
    }

    let response_headers = format!(
        "HTTP/1.1 200 OK\r\n\
        Content-Type: video/mp4\r\n\
        Content-Disposition: {}; filename=\"{}\"\r\n\
        Content-Length: {}\r\n\
        Accept-Ranges: bytes\r\n\
        Cache-Control: public, max-age=86400\r\n\
        X-Content-Type-Options: nosniff\r\n\
        Access-Control-Allow-Origin: *\r\n\
        Connection: close\r\n\r\n",
        disposition, display_filename, file_size
    );

    if stream.write_all(response_headers.as_bytes()).is_ok() && !is_head {
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if stream.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                    sent += n as u64;
                }
                Err(_) => break,
            }
        }
        let _ = stream.flush();
    }
    sent
}

/// Notes share-link events in gui.log: what Discord and browsers fetched, tunnel errors.
fn log_share(line: &str) {
    use std::io::Write;
    let log = crate::daemon::log_path().with_file_name("gui.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(f, "{} share: {}", chrono::Local::now().format("%F %T"), line);
    }
}

/// Escapes text for HTML element content and attribute values.
fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// "Fortnite_2026-12-03_02-20-45_3K" -> ("Fortnite · 3K", Some("2026-12-03 02:20")); other
/// names are shown as they are.
fn clip_title(stem: &str) -> (String, Option<String>) {
    let parts: Vec<&str> = stem.split('_').collect();
    let date_at = parts.iter().position(|p| {
        p.len() == 10 && p.as_bytes()[4] == b'-' && p.as_bytes()[7] == b'-' && p.chars().filter(|c| c.is_ascii_digit()).count() == 8
    });
    let Some(i) = date_at else { return (stem.replace('_', " "), None) };
    let time = parts.get(i + 1).filter(|t| t.len() == 8 && t.as_bytes()[2] == b'-').map(|t| t[..5].replace('-', ":"));
    let when = match &time {
        Some(t) => format!("{} {}", parts[i], t),
        None => parts[i].to_string(),
    };
    let rest = if time.is_some() { i + 2 } else { i + 1 };
    let mut title: Vec<&str> = parts[..i].to_vec();
    if title.is_empty() || title == ["Replay"] || title == ["record"] {
        title = vec!["Clip"];
    }
    let mut title = title.join(" ");
    // "_trim_042017" is when the clip was cut, not part of its name.
    let label = parts[rest.min(parts.len())..].iter().take_while(|p| **p != "trim").copied().collect::<Vec<_>>().join(" ");
    if !label.is_empty() {
        title = format!("{} · {}", title, label);
    }
    (title, Some(when))
}

fn render_web_player_html(filename: &str, file_size_str: &str, host: &str, size: (u32, u32), thumb: bool) -> String {
    let stem = filename.strip_suffix(".mp4").unwrap_or(filename);
    let (title, when) = clip_title(stem);
    let title = html_escape(&title);
    let meta = match when {
        Some(w) => format!("{} &middot; {}", html_escape(&w), html_escape(file_size_str)),
        None => html_escape(file_size_str),
    };
    let proto = if host.starts_with("http://") || host.starts_with("https://") { "" } else { "https://" };
    let video_url = html_escape(&format!("{}{}/video.mp4", proto, host));
    let page_url = html_escape(&format!("{}{}/clip", proto, host));
    let (width, height) = if size.0 > 0 && size.1 > 0 { size } else { (1920, 1080) };
    let image_tags = if thumb {
        let image_url = html_escape(&format!("{}{}/thumb.jpg", proto, host));
        format!(
            "<meta property=\"og:image\" content=\"{image_url}\">\n  <meta property=\"og:image:width\" content=\"{width}\">\n  <meta property=\"og:image:height\" content=\"{height}\">\n  <meta name=\"twitter:image\" content=\"{image_url}\">"
        )
    } else {
        String::new()
    };

    format!(
        r###"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <meta name="color-scheme" content="dark">
  <title>{title} &middot; Lapse</title>

  <meta property="og:type" content="video.other">
  <meta property="og:site_name" content="Lapse">
  <meta property="og:title" content="{title}">
  <meta property="og:description" content="Gameplay clip shared with Lapse">
  <meta property="og:url" content="{page_url}">
  {image_tags}
  <meta property="og:video" content="{video_url}">
  <meta property="og:video:url" content="{video_url}">
  <meta property="og:video:secure_url" content="{video_url}">
  <meta property="og:video:type" content="video/mp4">
  <meta property="og:video:width" content="{width}">
  <meta property="og:video:height" content="{height}">
  <meta name="theme-color" content="#0b0b0d">

  <meta name="twitter:card" content="player">
  <meta name="twitter:title" content="{title}">
  <meta name="twitter:description" content="Gameplay clip shared with Lapse">
  <meta name="twitter:player" content="{video_url}">
  <meta name="twitter:player:width" content="{width}">
  <meta name="twitter:player:height" content="{height}">
  <meta name="twitter:player:stream" content="{video_url}">
  <meta name="twitter:player:stream:content_type" content="video/mp4">

  <style>
    :root {{
      --bg: #0b0b0d;
      --surface: #151518;
      --line: #26262b;
      --text: #f2f2f3;
      --muted: #9a9aa2;
      --live: #3ddc84;
    }}
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    body {{
      background: var(--bg);
      color: var(--text);
      font-family: system-ui, -apple-system, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
      min-height: 100vh;
      display: flex;
      flex-direction: column;
      -webkit-font-smoothing: antialiased;
    }}
    header, main, footer {{ width: 100%; max-width: 1180px; margin: 0 auto; padding: 0 16px; }}
    header {{ display: flex; align-items: center; justify-content: space-between; height: 64px; }}
    .brand {{ display: flex; align-items: center; gap: 10px; color: var(--text); text-decoration: none; font-weight: 650; letter-spacing: 0.2px; }}
    .brand svg {{ width: 26px; height: 26px; }}
    .live {{ display: inline-flex; align-items: center; gap: 8px; font-size: 13px; color: var(--muted); }}
    .live i {{ width: 8px; height: 8px; border-radius: 50%; background: var(--live); box-shadow: 0 0 0 0 rgba(61,220,132,.6); animation: pulse 2s infinite; }}
    @keyframes pulse {{ 70% {{ box-shadow: 0 0 0 8px rgba(61,220,132,0); }} 100% {{ box-shadow: 0 0 0 0 rgba(61,220,132,0); }} }}
    main {{ flex: 1; padding-top: 8px; padding-bottom: 32px; }}
    .player {{ background: #000; border-radius: 14px; overflow: hidden; border: 1px solid var(--line); box-shadow: 0 24px 64px rgba(0,0,0,.55); }}
    video {{ display: block; width: 100%; max-height: 76vh; background: #000; outline: none; }}
    .details {{ display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 16px; margin-top: 20px; }}
    h1 {{ font-size: 22px; font-weight: 650; line-height: 1.25; overflow-wrap: anywhere; }}
    .meta {{ margin-top: 6px; font-size: 14px; color: var(--muted); }}
    .actions {{ display: flex; gap: 10px; flex-wrap: wrap; }}
    .btn {{
      display: inline-flex; align-items: center; gap: 8px;
      height: 40px; padding: 0 18px; border-radius: 10px;
      font: inherit; font-size: 14px; font-weight: 600;
      text-decoration: none; cursor: pointer; transition: background .15s, border-color .15s;
    }}
    .btn svg {{ width: 16px; height: 16px; }}
    .primary {{ background: var(--text); color: #0b0b0d; border: 1px solid var(--text); }}
    .primary:hover {{ background: #d6d6da; }}
    .ghost {{ background: transparent; color: var(--text); border: 1px solid var(--line); }}
    .ghost:hover {{ border-color: #3a3a41; background: var(--surface); }}
    .note {{ margin-top: 24px; padding: 14px 16px; border-radius: 10px; background: var(--surface); border: 1px solid var(--line); font-size: 13px; color: var(--muted); line-height: 1.5; }}
    footer {{ padding-top: 8px; padding-bottom: 28px; font-size: 13px; color: var(--muted); }}
    footer a {{ color: var(--text); text-decoration: none; }}
    footer a:hover {{ text-decoration: underline; }}
    @media (max-width: 600px) {{
      header {{ height: 56px; }}
      h1 {{ font-size: 19px; }}
      .player {{ border-radius: 10px; }}
      .actions, .btn {{ width: 100%; }}
      .btn {{ justify-content: center; flex: 1; }}
    }}
  </style>
</head>
<body>
  <header>
    <a class="brand" href="https://github.com/canersin/Lapse" target="_blank" rel="noopener">
      <svg viewBox="0 0 120 120" aria-hidden="true" fill="currentColor">
        <rect x="6" y="8" width="11" height="104" rx="5.5"/><rect x="103" y="8" width="11" height="104" rx="5.5"/>
        <path d="M25 14 L25 106 L60 60 Z"/><path fill-rule="evenodd" d="M95 14 L95 106 L60 60 Z M87 37.7 L70.1 60 L87 82.3 Z"/>
      </svg>
      Lapse
    </a>
    <span class="live"><i></i>Streaming live</span>
  </header>
  <main>
    <div class="player">
      <video controls autoplay playsinline preload="auto" src="/video.mp4"></video>
    </div>
    <div class="details">
      <div>
        <h1>{title}</h1>
        <div class="meta">{meta}</div>
      </div>
      <div class="actions">
        <a class="btn primary" href="/video.mp4?download=1" download="{fname}">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v12m0 0l-5-5m5 5l5-5M5 20h14"/></svg>
          Download
        </a>
        <button class="btn ghost" id="copy" type="button">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1"/></svg>
          <span>Copy link</span>
        </button>
      </div>
    </div>
    <p class="note">This clip streams straight from the sharer's computer, so the link works only while their Lapse is running.</p>
  </main>
  <footer>Shared with <a href="https://github.com/canersin/Lapse" target="_blank" rel="noopener">Lapse</a>, a free replay recorder for Linux and Windows.</footer>
  <script>
    document.getElementById("copy").addEventListener("click", function () {{
      var label = this.querySelector("span");
      navigator.clipboard.writeText(location.href).then(function () {{
        label.textContent = "Copied";
        setTimeout(function () {{ label.textContent = "Copy link"; }}, 1800);
      }});
    }});
  </script>
</body>
</html>"###,
        title = title,
        meta = meta,
        video_url = video_url,
        fname = html_escape(filename),
    )
}

fn contains_ipv4_pattern(url: &str) -> bool {
    for sep in [b'-', b'.'] {
        let parts: Vec<&str> = url
            .split(|c: char| c == (sep as char) || c == '/' || c == ':')
            .collect();
        let mut consec_octets = 0;
        for part in parts {
            if !part.is_empty() && part.len() <= 3 && part.bytes().all(|b| b.is_ascii_digit()) {
                if part.parse::<u8>().is_ok() {
                    consec_octets += 1;
                    if consec_octets >= 4 {
                        return true;
                    }
                } else {
                    consec_octets = 0;
                }
            } else {
                consec_octets = 0;
            }
        }
    }
    false
}

/// Lapse's own copy of cloudflared, downloaded the first time a link is shared.
fn own_cloudflared() -> Option<PathBuf> {
    let name = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    Some(directories::ProjectDirs::from("com", "lapse", "lapse")?.data_dir().join("bin").join(name))
}

/// cloudflared from the system (package manager, PATH) or Lapse's own copy.
fn find_cloudflared() -> Option<PathBuf> {
    let name = if cfg!(windows) { "cloudflared.exe" } else { "cloudflared" };
    let path_dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    #[cfg(unix)]
    let extra_dirs: Vec<PathBuf> = {
        let home_bin = std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin"));
        home_bin.into_iter().chain(["/usr/bin".into(), "/usr/local/bin".into()]).collect()
    };
    #[cfg(not(unix))]
    let extra_dirs: Vec<PathBuf> = Vec::new();

    path_dirs
        .into_iter()
        .chain(extra_dirs)
        .map(|d| d.join(name))
        .chain(own_cloudflared())
        .find(|p| p.is_file())
}

/// Whether `host` has an address, asked straight from Cloudflare's DNS (1.1.1.1).
/// Asking the system resolver instead would let a router cache "no such host" for minutes
/// when the answer comes a moment too early.
fn published(host: &str) -> bool {
    let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else { return false };
    let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
    let id = (SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(7) & 0xffff) as u16;
    let mut query = vec![(id >> 8) as u8, id as u8, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in host.split('.') {
        query.push(label.len() as u8);
        query.extend_from_slice(label.as_bytes());
    }
    query.extend_from_slice(&[0, 0, 1, 0, 1]);
    if socket.send_to(&query, "1.1.1.1:53").is_err() {
        return false;
    }
    let mut answer = [0u8; 512];
    match socket.recv(&mut answer) {
        // Same id, no error code, at least one answer record.
        Ok(n) if n >= 12 => answer[..2] == query[..2] && answer[3] & 0x0f == 0 && u16::from_be_bytes([answer[6], answer[7]]) > 0,
        _ => false,
    }
}

/// A quick tunnel's name goes live a few seconds after cloudflared prints it. Waits for
/// that (up to 30 s), so whoever opens the link first doesn't get "server not found".
fn wait_until_published(url: &str) {
    let Some(host) = url.strip_prefix("https://").and_then(|r| r.split('/').next()) else { return };
    if !host.ends_with(".trycloudflare.com") {
        return;
    }
    set_status("Waiting for the link to go live...");
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(30) && SERVER_RUNNING.load(Ordering::SeqCst) {
        if published(host) {
            // Other DNS servers follow Cloudflare's within a moment.
            std::thread::sleep(Duration::from_secs(2));
            return;
        }
        std::thread::sleep(Duration::from_millis(700));
    }
}

/// Where the running cloudflared's pid is kept, so one left behind by a Lapse that was
/// closed or killed can be stopped the next time.
fn tunnel_pid_file() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("lapse-cloudflared.pid")
}

/// Stops a cloudflared that an earlier Lapse started and never stopped.
fn stop_stale_tunnel() {
    let file = tunnel_pid_file();
    let pid = std::fs::read_to_string(&file).ok().and_then(|s| s.trim().parse::<u32>().ok());
    let _ = std::fs::remove_file(&file);
    #[cfg(unix)]
    if let Some(pid) = pid {
        // Only if that pid is still a cloudflared, not a process that reused the number.
        let comm = std::fs::read_to_string(format!("/proc/{}/comm", pid)).unwrap_or_default();
        if comm.trim() == "cloudflared" {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
    }
    #[cfg(windows)]
    if let Some(pid) = pid {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/PID", &pid.to_string(), "/FI", "IMAGENAME eq cloudflared.exe"]);
        crate::utils::no_window(&mut cmd);
        let _ = cmd.status();
    }
}

fn set_status(message: &str) {
    if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
        st.status_message = Some(message.into());
    }
}

/// Downloads the official cloudflared release from GitHub into Lapse's data folder and
/// checks it against the SHA-256 GitHub publishes for the file.
fn download_cloudflared() -> Result<PathBuf, String> {
    let (os_name, arch, ext) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => ("windows", "amd64", ".exe"),
        ("windows", "x86") => ("windows", "386", ".exe"),
        ("windows", other) => return Err(format!("no cloudflared build for windows-{}", other)),
        ("linux", "x86_64") => ("linux", "amd64", ""),
        ("linux", "aarch64") => ("linux", "arm64", ""),
        ("linux", "arm") => ("linux", "arm", ""),
        ("linux", "x86") => ("linux", "386", ""),
        (os, arch) => return Err(format!("no cloudflared build for {}-{}", os, arch)),
    };
    let target = own_cloudflared().ok_or("no data folder")?;
    let asset_name = format!("cloudflared-{}-{}{}", os_name, arch, ext);
    set_status("Getting cloudflared for share links (first time only, about 40 MB)...");

    let json = crate::http::get_json("https://api.github.com/repos/cloudflare/cloudflared/releases/latest", &[], 20)
        .map_err(|_| "GitHub didn't answer".to_string())?;
    let asset = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == asset_name.as_str()))
        .ok_or("the release has no compatible build")?;
    let url = asset["browser_download_url"].as_str().ok_or("no download link")?;
    let digest = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).ok_or("no checksum published")?.to_lowercase();

    std::fs::create_dir_all(target.parent().ok_or("bad path")?).map_err(|e| e.to_string())?;
    let part = target.with_extension("part");
    let got = match crate::http::download(url, &part, 600) {
        Ok(sum) => sum,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(format!("download failed: {}", e));
        }
    };
    if got != digest {
        let _ = std::fs::remove_file(&part);
        return Err("the download didn't match its checksum".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    std::fs::rename(&part, &target).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Finds cloudflared, downloading it the first time.
fn find_or_install_cloudflared() -> Result<PathBuf, String> {
    match find_cloudflared() {
        Some(p) => Ok(p),
        None => download_cloudflared(),
    }
}

/// Why Cloudflare gave no link, in words for the user.
const TUNNEL_TIMED_OUT: &str = "Cloudflare tunnel timed out. Please retry.";
const TUNNEL_RATE_LIMITED: &str =
    "Cloudflare is limiting new share links for a while (too many were opened). Try again in a few minutes.";

fn try_cloudflared_tunnel(cf_bin: &Path, port: u16) -> Result<String, &'static str> {
    set_status("Opening the Cloudflare tunnel...");
    let local_url = format!("http://127.0.0.1:{}", port);

    let mut cmd = Command::new(cf_bin);
    cmd.args([
            "tunnel",
            "--no-autoupdate",
            "--protocol",
            "http2",
            "--url",
            &local_url,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::utils::no_window(&mut cmd);
    stop_stale_tunnel();
    let mut child = cmd.spawn().map_err(|_| TUNNEL_TIMED_OUT)?;
    let _ = std::fs::write(tunnel_pid_file(), child.id().to_string());

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    if let Ok(mut lock) = TUNNEL_PROCESS.lock() {
        if let Some(mut old) = lock.take() {
            let _ = old.kill();
            let _ = old.wait();
        }
        *lock = Some(child);
    }

    let (tx, rx) = std::sync::mpsc::channel::<String>();

    if let Some(out) = stdout {
        let tx_out = tx.clone();
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let _ = tx_out.send(line);
            }
        });
    }

    if let Some(err) = stderr {
        let tx_err = tx;
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                let _ = tx_err.send(line);
            }
        });
    }

    let start_time = std::time::Instant::now();
    let mut pending_url: Option<String> = None;
    let mut url_found_at: Option<std::time::Instant> = None;

    // Asking for a quick tunnel usually takes a few seconds, but Cloudflare is sometimes
    // much slower, mostly after many tunnels were opened in a short time.
    while start_time.elapsed() < Duration::from_secs(45) && SERVER_RUNNING.load(Ordering::SeqCst) {
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(100)) {
            if line.contains(" ERR ") || line.contains("failed") {
                log_share(&format!("cloudflared: {}", line.trim()));
            }
            // cloudflared gives up after this, so there is nothing to wait for.
            if line.contains("status 429") {
                return Err(TUNNEL_RATE_LIMITED);
            }
            if let Some(idx) = line.find("https://") {
                let candidate = &line[idx..];
                let end_idx = candidate
                    .find(|c: char| c.is_whitespace() || c == '|' || c == ',' || c == ')' || c == '"')
                    .unwrap_or(candidate.len());
                let clean_url = candidate[..end_idx].trim().trim_end_matches('/').to_string();
                if clean_url.ends_with(".trycloudflare.com") && !clean_url.contains("developers.cloudflare.com") {
                    pending_url = Some(format!("{}/clip", clean_url));
                    url_found_at = Some(std::time::Instant::now());
                }
            }
            if pending_url.is_some() && line.contains("Registered tunnel connection") {
                std::thread::sleep(Duration::from_millis(350));
                return pending_url.ok_or(TUNNEL_TIMED_OUT);
            }
        }
        if let (Some(ref url), Some(t)) = (&pending_url, url_found_at) {
            if t.elapsed() >= Duration::from_millis(1600) {
                return Ok(url.clone());
            }
        }
    }

    if pending_url.is_none() {
        log_share(&format!("cloudflared gave no link in {:.0} s", start_time.elapsed().as_secs_f64()));
    }
    pending_url.ok_or(TUNNEL_TIMED_OUT)
}

fn run_tunnel_client(port: u16, _filename: String) {
    let cfg = crate::config::Config::load().unwrap_or_default();
    let cloudflared = if SERVER_RUNNING.load(Ordering::SeqCst) { Some(find_or_install_cloudflared()) } else { None };
    let tunnel = match &cloudflared {
        Some(Ok(bin)) => Some(try_cloudflared_tunnel(bin, port)),
        _ => None,
    };
    let mut discovered_url = tunnel.as_ref().and_then(|t| t.clone().ok());

    if discovered_url.is_none() && !cfg.share_allow_ssh_fallback {
        if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
            st.status_message = Some(match &cloudflared {
                Some(Err(e)) => format!("Couldn't get cloudflared ({}). Check your internet connection and try again.", e),
                _ => tunnel.and_then(|t| t.err()).unwrap_or(TUNNEL_TIMED_OUT).into(),
            });
        }
        stop_live_share_keep_message();
        return;
    }

    if discovered_url.is_none() && SERVER_RUNNING.load(Ordering::SeqCst) {
        let port_str = format!("80:127.0.0.1:{}", port);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| (d.as_millis() & 0xFFFFFF) as u32)
            .unwrap_or(42137);
        let custom_serveo_str = format!("lapse-{:06x}:80:127.0.0.1:{}", stamp, port);

        let known_hosts_arg = if cfg!(windows) {
            "UserKnownHostsFile=NUL"
        } else {
            "UserKnownHostsFile=/dev/null"
        };

        let candidates: Vec<(&str, Vec<&str>)> = vec![
            ("nokey@localhost.run", vec![
                "-n",
                "-o", "ConnectTimeout=5",
                "-o", "StrictHostKeyChecking=no",
                "-o", known_hosts_arg,
                "-o", "ExitOnForwardFailure=yes",
                "-o", "Compression=no",
                "-o", "IPQoS=throughput",
                "-o", "ServerAliveInterval=15",
                "-R", &port_str,
                "nokey@localhost.run",
            ]),
            ("serveo.net-custom", vec![
                "-n",
                "-o", "ConnectTimeout=5",
                "-o", "StrictHostKeyChecking=no",
                "-o", known_hosts_arg,
                "-o", "ExitOnForwardFailure=yes",
                "-o", "Compression=no",
                "-o", "IPQoS=throughput",
                "-o", "ServerAliveInterval=15",
                "-R", &custom_serveo_str,
                "serveo.net",
            ]),
        ];

        for (target_name, args) in candidates {
            if !SERVER_RUNNING.load(Ordering::SeqCst) || discovered_url.is_some() {
                break;
            }

            let mut cmd = Command::new("ssh");
            cmd.args(&args)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            crate::utils::no_window(&mut cmd);
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(_) => continue,
            };

            let stdout = child.stdout.take();
            let stderr = child.stderr.take();

            if let Ok(mut lock) = TUNNEL_PROCESS.lock() {
                if let Some(mut old) = lock.take() {
                    let _ = old.kill();
                    let _ = old.wait();
                }
                *lock = Some(child);
            }

            let (tx, rx) = std::sync::mpsc::channel::<String>();

            if let Some(out) = stdout {
                let tx_out = tx.clone();
                std::thread::spawn(move || {
                    let reader = BufReader::new(out);
                    for line in reader.lines().map_while(Result::ok) {
                        let _ = tx_out.send(line);
                    }
                });
            }

            if let Some(err) = stderr {
                let tx_err = tx;
                std::thread::spawn(move || {
                    let reader = BufReader::new(err);
                    for line in reader.lines().map_while(Result::ok) {
                        let _ = tx_err.send(line);
                    }
                });
            }

            let start_time = std::time::Instant::now();
            while start_time.elapsed() < Duration::from_secs(7) && SERVER_RUNNING.load(Ordering::SeqCst) {
                if let Ok(line) = rx.recv_timeout(Duration::from_millis(150)) {
                    if let Some(idx) = line.find("https://") {
                        let candidate = &line[idx..];
                        let end_idx = candidate
                            .find(|c: char| c.is_whitespace() || c == ',' || c == ')' || c == '"')
                            .unwrap_or(candidate.len());
                        let clean_url = candidate[..end_idx].trim().trim_end_matches('/').to_string();
                        if (clean_url.contains(".lhr.life")
                            || clean_url.contains(".serveousercontent.com")
                            || clean_url.contains(".serveo.net")
                            || clean_url.contains(".pinggy.link"))
                            && !clean_url.contains("admin")
                            && !clean_url.contains("docs")
                            && !clean_url.contains("localhost.run")
                            && !contains_ipv4_pattern(&clean_url)
                        {
                            discovered_url = Some(format!("{}/clip", clean_url));
                            break;
                        }
                    }
                }
            }

            if discovered_url.is_some() {
                break;
            } else {
                let _ = target_name;
            }
        }
    }

    if let Some(url) = discovered_url {
        wait_until_published(&url);
        copy_to_clipboard(&url);

        // Only copied: the user decides where it goes ("Send to Discord" is its own choice).
        let status = format!("Live link ready & copied: {}", url);
        if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
            st.public_url = Some(url.clone());
            st.last_shared_url = Some(url.clone());
            st.status_message = Some(status);
        }

        crate::utils::send_notification(
            "Lapse - Live Clip Shared",
            &format!("Live stream ready (copied to clipboard):\n{}\nPlaying while Lapse is open.", url),
            "emblem-shared",
        );
    } else {
        if let Ok(mut st) = GLOBAL_SHARE_STATE.lock() {
            st.status_message = Some("Public tunnel timed out (Please retry)".into());
        }
    }
}

#[cfg(test)]
mod cloudflared_tests {
    /// Downloads for real: `XDG_DATA_HOME=/tmp/x cargo test cloudflared_download -- --ignored`.
    #[test]
    #[ignore]
    fn cloudflared_download() {
        let path = super::download_cloudflared().unwrap();
        let mut cmd = std::process::Command::new(&path);
        cmd.arg("--version");
        crate::utils::no_window(&mut cmd);
        let out = cmd.output().unwrap();
        println!("{}", String::from_utf8_lossy(&out.stdout));
        assert!(out.status.success());
    }
}

#[cfg(test)]
mod clipboard_tests {
    /// Needs a display (X11 or Wayland): `cargo test copies_link -- --ignored`.
    #[test]
    #[ignore]
    fn copies_link() {
        super::copy_to_clipboard("https://example.trycloudflare.com/clip");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let text = arboard::Clipboard::new().unwrap().get_text().unwrap();
        assert_eq!(text, "https://example.trycloudflare.com/clip");
    }
    #[test]
    fn share_page_title_reads_game_date_and_label() {
        assert_eq!(
            super::clip_title("Fortnite_2026-12-03_02-20-45_3K"),
            ("Fortnite · 3K".to_string(), Some("2026-12-03 02:20".to_string()))
        );
        assert_eq!(
            super::clip_title("Counter-Strike_2_2026-12-03_02-20-45_trim_042017"),
            ("Counter-Strike 2".to_string(), Some("2026-12-03 02:20".to_string()))
        );
        assert_eq!(super::clip_title("Replay_2026-12-03_04-20-36").0, "Clip");
        assert_eq!(super::clip_title("my clip"), ("my clip".to_string(), None));
    }

    #[test]
    fn share_page_escapes_the_clip_name() {
        let html = super::render_web_player_html("<b>\"x\".mp4", "1 MB", "a.trycloudflare.com", (1280, 720), true);
        assert!(!html.contains("<b>"));
        assert!(html.contains("&lt;b&gt;"));
    }

    #[test]
    #[ignore]
    fn write_share_page_preview() {
        let html = super::render_web_player_html("Fortnite_2026-12-03_02-20-45_3K.mp4", "308.1 MB", "example.trycloudflare.com", (1920, 1080), true);
        std::fs::write(std::env::var("LAPSE_PREVIEW").unwrap(), html).unwrap();
    }
}
