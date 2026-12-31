//! Optional built-in Discord Rich Presence over local Discord IPC.
//! Zero extra crates, off by default, and spawns no threads or pipe probes when disabled.
use mystify_player::PlayerState;
use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const MAX_FRAME_BYTES: u32 = 64 * 1024;
const RECONNECT_INTERVAL: Duration = Duration::from_secs(15);
const SEEK_DRIFT_MS: u64 = 3_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivityUpdate {
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub playing: bool,
    pub is_local: bool,
}

impl ActivityUpdate {
    pub fn from_state(state: &PlayerState) -> Option<Self> {
        let track = state.now_playing.as_ref()?;
        let is_local = mystify_core::local_files::is_local_uri(&track.uri)
            || track.uri.starts_with("file:");
        let art_url = if is_local {
            String::new()
        } else {
            track.art.pick_ref(640).unwrap_or_default().to_owned()
        };
        let album = track
            .album
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        Some(Self {
            uri: track.uri.clone(),
            title: track.title.clone(),
            artist: track.artist_names.clone(),
            album,
            art_url,
            duration_ms: track.duration_ms,
            position_ms: state.position_ms,
            playing: state.is_playing(),
            is_local,
        })
    }
}

/// Encodes a Discord IPC frame: 4-byte LE opcode + 4-byte LE length + JSON bytes.
pub fn encode_frame(opcode: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// Decodes a Discord IPC 8-byte header into `(opcode, length)`.
pub fn decode_frame_header(buf: &[u8; 8]) -> (u32, u32) {
    let op = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
    (op, len)
}

fn clamp_discord_text(raw: &str, fallback: &str) -> String {
    let trimmed = raw.trim();
    let src = if trimmed.is_empty() { fallback } else { trimmed };
    let mut out: String = src.chars().take(128).collect();
    // Discord rejects single-character details/state fields.
    if out.chars().count() < 2 {
        out.push(' ');
    }
    out
}

/// Builds the JSON `SET_ACTIVITY` command payload.
pub fn build_set_activity_payload(
    pid: u32,
    nonce: u64,
    act: Option<&ActivityUpdate>,
    now_epoch_secs: u64,
) -> serde_json::Value {
    let activity = match act.filter(|a| a.playing) {
        None => serde_json::Value::Null,
        Some(a) => {
            let details = clamp_discord_text(&a.title, "Unknown track");
            let state = clamp_discord_text(&a.artist, "yub4-tify");
            let large_image = if !a.is_local
                && (a.art_url.starts_with("https://") || a.art_url.starts_with("http://"))
            {
                a.art_url.as_str()
            } else {
                "yub4-tify"
            };
            let large_text = if a.album.trim().is_empty() {
                "yub4-tify".to_owned()
            } else {
                clamp_discord_text(&a.album, "yub4-tify")
            };
            let mut obj = serde_json::json!({
                "type": 2,
                "details": details,
                "state": state,
                "assets": {
                    "large_image": large_image,
                    "large_text": large_text,
                }
            });
            if a.duration_ms > 0 {
                let pos_secs = a.position_ms / 1000;
                let dur_secs = a.duration_ms / 1000;
                let start = now_epoch_secs.saturating_sub(pos_secs);
                let end = start.saturating_add(dur_secs);
                obj["timestamps"] = serde_json::json!({
                    "start": start,
                    "end": end,
                });
            }
            obj
        }
    };
    serde_json::json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": activity,
        },
        "nonce": nonce.to_string(),
    })
}

#[cfg(windows)]
type IpcStream = std::fs::File;
#[cfg(unix)]
type IpcStream = std::os::unix::net::UnixStream;

#[cfg(windows)]
fn open_ipc() -> Option<IpcStream> {
    for i in 0..=9 {
        let path = format!(r"\\.\pipe\discord-ipc-{i}");
        if let Ok(file) = std::fs::OpenOptions::new().read(true).write(true).open(&path) {
            return Some(file);
        }
    }
    None
}

#[cfg(unix)]
fn open_ipc() -> Option<IpcStream> {
    let bases = [
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("TMPDIR"),
        Some("/tmp".into()),
    ];
    for base in bases.into_iter().flatten() {
        let root = std::path::PathBuf::from(base);
        for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
            let dir = if sub.is_empty() { root.clone() } else { root.join(sub) };
            for i in 0..=9 {
                let path = dir.join(format!("discord-ipc-{i}"));
                if let Ok(stream) = std::os::unix::net::UnixStream::connect(&path) {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                    return Some(stream);
                }
            }
        }
    }
    None
}

#[cfg(any(windows, unix))]
fn write_and_read_frame(stream: &mut IpcStream, opcode: u32, payload: &[u8]) -> Result<(), ()> {
    let frame = encode_frame(opcode, payload);
    stream.write_all(&frame).map_err(|_| ())?;
    let mut header = [0u8; 8];
    stream.read_exact(&mut header).map_err(|_| ())?;
    let (_op, len) = decode_frame_header(&header);
    if len > MAX_FRAME_BYTES {
        return Err(());
    }
    let mut body = vec![0u8; len as usize];
    if len > 0 {
        stream.read_exact(&mut body).map_err(|_| ())?;
    }
    Ok(())
}

#[cfg(any(windows, unix))]
fn send_handshake(stream: &mut IpcStream, app_id: &str) -> Result<(), ()> {
    let payload = serde_json::json!({ "v": 1, "client_id": app_id });
    let bytes = serde_json::to_vec(&payload).map_err(|_| ())?;
    write_and_read_frame(stream, OP_HANDSHAKE, &bytes)
}

#[cfg(any(windows, unix))]
fn send_activity(
    stream: &mut IpcStream,
    nonce: &mut u64,
    act: Option<&ActivityUpdate>,
) -> Result<(), ()> {
    *nonce = nonce.wrapping_add(1);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let payload = build_set_activity_payload(std::process::id(), *nonce, act, now);
    let bytes = serde_json::to_vec(&payload).map_err(|_| ())?;
    write_and_read_frame(stream, OP_FRAME, &bytes)
}

enum Cmd {
    SetAppId(String),
    Activity(Option<ActivityUpdate>),
    ClearAndQuit,
}

#[derive(Clone, PartialEq, Eq)]
struct SentSnapshot {
    app_id: String,
    uri: String,
    playing: bool,
    title: String,
    artist: String,
}

#[derive(Default)]
pub struct DiscordRpc {
    tx: Option<Sender<Cmd>>,
    worker: Option<JoinHandle<()>>,
    last_sent: Option<SentSnapshot>,
    last_pos_ms: u64,
    last_pos_at: Option<Instant>,
}

impl DiscordRpc {
    fn ensure_worker(&mut self, app_id: &str) {
        if self.tx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let initial_id = app_id.to_owned();
        let handle = thread::Builder::new()
            .name("discord-rpc".into())
            .spawn(move || worker_loop(rx, initial_id))
            .ok();
        if handle.is_some() {
            self.tx = Some(tx);
            self.worker = handle;
        }
    }

    pub fn sync(&mut self, enabled: bool, app_id: &str, state: &PlayerState) {
        let app_id = app_id.trim();
        if !enabled || app_id.is_empty() {
            self.close();
            return;
        }
        self.ensure_worker(app_id);
        let Some(tx) = &self.tx else { return };
        let app_changed = self
            .last_sent
            .as_ref()
            .is_some_and(|s| s.app_id != app_id);
        if app_changed {
            let _ = tx.send(Cmd::SetAppId(app_id.to_owned()));
        }
        let act = ActivityUpdate::from_state(state);
        let now = Instant::now();
        let snap = SentSnapshot {
            app_id: app_id.to_owned(),
            uri: act.as_ref().map(|a| a.uri.clone()).unwrap_or_default(),
            playing: act.as_ref().is_some_and(|a| a.playing),
            title: act.as_ref().map(|a| a.title.clone()).unwrap_or_default(),
            artist: act.as_ref().map(|a| a.artist.clone()).unwrap_or_default(),
        };
        let pos_ms = act.as_ref().map_or(0, |a| a.position_ms);
        let seeked = if snap.playing && self.last_sent.as_ref() == Some(&snap) {
            if let Some(at) = self.last_pos_at {
                let expected = self.last_pos_ms.saturating_add(at.elapsed().as_millis() as u64);
                expected.abs_diff(pos_ms) > SEEK_DRIFT_MS
            } else {
                false
            }
        } else {
            false
        };
        if self.last_sent.as_ref() != Some(&snap) || seeked {
            if tx.send(Cmd::Activity(act)).is_ok() {
                self.last_sent = Some(snap);
                self.last_pos_ms = pos_ms;
                self.last_pos_at = Some(now);
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Cmd::ClearAndQuit);
        }
        // Detach instead of blocking shutdown on a stalled named pipe.
        self.worker.take();
        self.last_sent = None;
        self.last_pos_at = None;
    }
}

impl Drop for DiscordRpc {
    fn drop(&mut self) {
        self.close();
    }
}

fn worker_loop(rx: Receiver<Cmd>, mut app_id: String) {
    #[cfg(any(windows, unix))]
    {
        let mut conn: Option<IpcStream> = None;
        let mut latest: Option<ActivityUpdate> = None;
        let mut last_attempt: Option<Instant> = None;
        let mut nonce: u64 = 0;
        let mut pending_send = false;
        loop {
            match rx.try_recv() {
                Ok(Cmd::SetAppId(next)) => {
                    if next != app_id {
                        app_id = next;
                        conn = None;
                        last_attempt = None;
                        pending_send = latest.is_some();
                    }
                    continue;
                }
                Ok(Cmd::Activity(act)) => {
                    latest = act;
                    pending_send = true;
                    continue;
                }
                Ok(Cmd::ClearAndQuit) | Err(TryRecvError::Disconnected) => {
                    if let Some(ref mut stream) = conn {
                        let _ = send_activity(stream, &mut nonce, None);
                    }
                    break;
                }
                Err(TryRecvError::Empty) => {}
            }
            if conn.is_none()
                && !app_id.is_empty()
                && latest.as_ref().is_some_and(|a| a.playing)
                && last_attempt.is_none_or(|t| t.elapsed() >= RECONNECT_INTERVAL)
            {
                last_attempt = Some(Instant::now());
                if let Some(mut stream) = open_ipc() {
                    if send_handshake(&mut stream, &app_id).is_ok() {
                        conn = Some(stream);
                        pending_send = true;
                    }
                }
            }
            if pending_send {
                if let Some(ref mut stream) = conn {
                    if send_activity(stream, &mut nonce, latest.as_ref()).is_err() {
                        conn = None;
                    } else {
                        pending_send = false;
                    }
                }
            }
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(Cmd::SetAppId(next)) => {
                    if next != app_id {
                        app_id = next;
                        conn = None;
                        last_attempt = None;
                        pending_send = latest.is_some();
                    }
                }
                Ok(Cmd::Activity(act)) => {
                    latest = act;
                    pending_send = true;
                }
                Ok(Cmd::ClearAndQuit) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    if let Some(ref mut stream) = conn {
                        let _ = send_activity(stream, &mut nonce, None);
                    }
                    break;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (rx, app_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_frame_roundtrip_uses_little_endian_header() {
        let payload = br#"{"v":1}"#;
        let frame = encode_frame(OP_HANDSHAKE, payload);
        assert_eq!(frame.len(), 8 + payload.len());
        let header: [u8; 8] = frame[..8].try_into().unwrap();
        assert_eq!(decode_frame_header(&header), (OP_HANDSHAKE, payload.len() as u32));
        assert_eq!(&frame[8..], payload);
    }

    #[test]
    fn activity_payload_formats_spotify_and_local_tracks_and_clears_on_pause() {
        let spotify = ActivityUpdate {
            uri: "spotify:track:abc".into(),
            title: "Midnight".into(),
            artist: "M83".into(),
            album: "Hurry Up".into(),
            art_url: "https://i.scdn.co/image/abc123".into(),
            duration_ms: 240_000,
            position_ms: 60_000,
            playing: true,
            is_local: false,
        };
        let p = build_set_activity_payload(42, 7, Some(&spotify), 1_000);
        assert_eq!(p["cmd"], "SET_ACTIVITY");
        assert_eq!(p["args"]["pid"], 42);
        assert_eq!(p["nonce"], "7");
        assert_eq!(p["args"]["activity"]["type"], 2);
        assert_eq!(p["args"]["activity"]["details"], "Midnight");
        assert_eq!(p["args"]["activity"]["state"], "M83");
        assert_eq!(p["args"]["activity"]["assets"]["large_image"], "https://i.scdn.co/image/abc123");
        assert_eq!(p["args"]["activity"]["timestamps"]["start"], 940);
        assert_eq!(p["args"]["activity"]["timestamps"]["end"], 1_180);

        let local = ActivityUpdate {
            uri: "spotify:local:Artist:Album:Song:120".into(),
            art_url: "file:///C:/secret/cover.jpg".into(),
            is_local: true,
            ..spotify.clone()
        };
        let lp = build_set_activity_payload(42, 8, Some(&local), 1_000);
        assert_eq!(lp["args"]["activity"]["assets"]["large_image"], "yub4-tify");
        assert!(!lp.to_string().contains("secret"));

        let paused = ActivityUpdate { playing: false, ..spotify };
        assert!(build_set_activity_payload(42, 9, Some(&paused), 1_000)["args"]["activity"].is_null());
        assert!(build_set_activity_payload(42, 10, None, 1_000)["args"]["activity"].is_null());
    }
}
