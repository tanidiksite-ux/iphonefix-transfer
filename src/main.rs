// IphoneFix Transfer — iPhone'dan bilgisayara aynı Wi-Fi üzerinden QR kodla aktarım.
// Copyright (C) 2026 Saffet Çelik / HukukFix Yazılım ve Teknoloji A.Ş.
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

// Konsol penceresi açılmaz; arayüz bir uygulama penceresinde (panel) çalışır.
#![windows_subsystem = "windows"]

mod cfg;
mod icon;
mod install;
mod lang;
mod reg;
mod setup;
mod stamp;
mod update;
mod win;

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use qrcode::{Color, EcLevel, QrCode};
use serde_json::json;
use tiny_http::{Header, Method, Request, Response, Server};

pub const APP_NAME: &str = "IphoneFix Transfer";
const APP_ID: &str = "iphonefix-transfer";
const PHONE_PAGE: &str = include_str!("web/phone.html");
const PANEL_PAGE: &str = include_str!("web/panel.html");
const WORKERS: usize = 8;
/// Panel penceresi kapandıktan sonra programın kapanması için bekleme.
const CLOSE_GRACE: Duration = Duration::from_secs(4);
/// Telefon bu süre içinde yoklama göndermediyse "bağlı değil" sayılır.
const PHONE_ALIVE: Duration = Duration::from_secs(12);
/// Panel hiç yoklamazsa (pencere kapanışı yakalanamadıysa) program bu kadar adım sonra kapanır.
/// Adım 500 ms'dir; gizli pencerelerde tarayıcı yoklamayı dakikada bire düşürür.
const IDLE_TICKS: u64 = 360;
/// Bir notun üst sınırı. Link ve kısa yazı için yeter; diski doldurmaz.
const NOTE_MAX_CHARS: usize = 16_000;
const NOTE_MAX_BYTES: usize = NOTE_MAX_CHARS * 4;
const NOTE_KEEP: usize = 50;

type Resp = Response<io::Cursor<Vec<u8>>>;

struct Entry {
    name: String,
    path: PathBuf,
    size: u64,
    time: String,
    skipped: bool,
}

/// Süren bir aktarım (panelde ilerleme çubuğu olarak görünür).
struct Running {
    id: u64,
    name: String,
    received: u64,
    total: Option<u64>,
}

/// İki yönlü not (link veya yazı). Yalnızca bu oturumda durur.
struct Note {
    id: u64,
    text: String,
    from_phone: bool,
    time: String,
}

/// Bilgisayardan telefona gönderilmek üzere kopyalanan dosya.
struct OutFile {
    id: u64,
    name: String,
    path: PathBuf,
    size: u64,
}

struct State {
    cfg: cfg::Cfg,
    running: Vec<Running>,
    files: Vec<Entry>,
    notes: Vec<Note>,
    outbox: Vec<OutFile>,
    /// Bu oturumda bağlanan telefonun adresi ve son görülme anı.
    phone: Option<(String, Instant)>,
    bye: Option<Instant>,
    last_poll: Instant,
    last_upload: Instant,
}

struct App {
    port: u16,
    token: String,
    url: String,
    qr_svg: String,
    /// Ayarlanan port doluysa (ayarlanan, kullanılan).
    port_note: Option<(u16, u16)>,
    state: Mutex<State>,
    active_uploads: AtomicUsize,
    /// Panelin her yoklamasında sıfırlanan adım sayacı.
    idle: AtomicU64,
    note_seq: AtomicU64,
}

// ---------------------------------------------------------------- ağ, QR, panel penceresi

/// Varsayılan ağ geçidine giden arayüzün IP'si (Wi-Fi/Ethernet). Paket göndermez.
fn lan_ip() -> IpAddr {
    UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("8.8.8.8:80")?;
            s.local_addr()
        })
        .map(|a| a.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn qr_svg(text: &str) -> String {
    let Ok(code) = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M) else {
        return String::new();
    };
    let w = code.width();
    let q = 4; // sessiz bölge
    let mut path = String::new();
    for (i, c) in code.to_colors().into_iter().enumerate() {
        if c == Color::Dark {
            path.push_str(&format!("M{},{}h1v1h-1z", i % w + q, i / w + q));
        }
    }
    let n = w + 2 * q;
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {n} {n}" shape-rendering="crispEdges"><rect width="{n}" height="{n}" fill="#fff"/><path d="{path}" fill="#000"/></svg>"##
    )
}

/// Bu bilgisayardaki bir porta küçük bir HTTP isteği gönderir; yanıtın tamamını döner.
fn local_request(port: u16, request_line: &str) -> Option<String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(400)).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_millis(1000)));
    let req = format!("{request_line} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n");
    s.write_all(req.as_bytes()).ok()?;
    let mut buf = String::new();
    let _ = s.read_to_string(&mut buf);
    Some(buf)
}

/// Aynı portta zaten bu program mı çalışıyor?
fn is_our_instance(port: u16) -> bool {
    local_request(port, "GET /ping").is_some_and(|r| r.contains(&format!("\"app\":\"{APP_ID}\"")))
}

fn port_range(base: u16) -> std::ops::Range<u16> {
    base..base.saturating_add(10)
}

/// Bu program şu an çalışıyor mu (kurulum penceresi bunu bekler)?
pub fn any_instance_running() -> bool {
    let base = cfg::load().port;
    port_range(base).any(is_our_instance)
}

/// Çalışan kopyayı (varsa) kapatır ve portu bırakmasını bekler. Kurulum, çalışan kopyanın
/// üzerine yazmadan önce çağırır.
pub fn quit_existing() {
    let base = cfg::load().port;
    for port in port_range(base).chain(port_range(cfg::DEFAULT_PORT)) {
        if is_our_instance(port) {
            let _ = local_request(port, "POST /api/quit");
            for _ in 0..40 {
                if !is_our_instance(port) {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
            }
        }
    }
}

/// Paneli kenarlıksız uygulama penceresi olarak açar (Edge/Chrome --app);
/// bulunamazsa varsayılan tarayıcıda açar.
fn open_panel(port: u16) {
    let url = format!("http://127.0.0.1:{port}/panel");
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut candidates = Vec::new();
    for base in [env("ProgramFiles(x86)"), env("ProgramFiles"), env("LOCALAPPDATA")].into_iter().flatten() {
        candidates.push(base.join(r"Microsoft\Edge\Application\msedge.exe"));
        candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
    }
    // Pencere ekranın ortasında açılır.
    let (w, h) = (1040, 700);
    let (sw, sh) = win::screen_size();
    let (x, y) = (((sw - w) / 2).max(0), ((sh - h) / 2 - 20).max(0));
    for exe in candidates.iter().filter(|p| p.exists()) {
        let ok = Command::new(exe)
            .arg(format!("--app={url}"))
            .arg(format!("--window-size={w},{h}"))
            .arg(format!("--window-position={x},{y}"))
            .spawn()
            .is_ok();
        if ok {
            return;
        }
    }
    win::shell_open(&url, "");
}

// ---------------------------------------------------------------- yardımcılar

fn query_param<'a>(url: &'a str, key: &str) -> Option<&'a str> {
    url.split_once('?')?
        .1
        .split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("");
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

fn safe_name(raw: &str) -> String {
    let decoded = percent_decode(raw);
    let base = decoded.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| if "<>:\"|?*".contains(c) || c.is_control() { '_' } else { c })
        .collect();
    cleaned
        .trim_matches(|c: char| c == ' ' || c == '.')
        .chars()
        .take(180)
        .collect()
}

fn sniff_ext(head: &[u8]) -> &'static str {
    if head.starts_with(b"\xff\xd8\xff") {
        return ".jpg";
    }
    if head.starts_with(b"\x89PNG") {
        return ".png";
    }
    if head.starts_with(b"GIF8") {
        return ".gif";
    }
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return match &head[8..12] {
            b"heic" | b"heix" | b"mif1" | b"msf1" | b"hevc" => ".heic",
            b"qt  " => ".mov",
            b"avif" => ".avif",
            b"M4V " => ".m4v",
            b"3gp4" | b"3gp5" => ".3gp",
            _ => ".mp4",
        };
    }
    ".bin"
}

/// Aynı ad ve aynı boyutta dosya zaten varsa `Err(o dosya)` (tekrar gönderim atlanır).
fn unique_path(dir: &Path, name: &str, size: u64) -> Result<PathBuf, PathBuf> {
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let mut cand = dir.join(name);
    let mut i = 1;
    while let Ok(meta) = fs::metadata(&cand) {
        if meta.len() == size {
            return Err(cand);
        }
        cand = dir.join(format!("{stem}_{i}{ext}"));
        i += 1;
    }
    Ok(cand)
}

fn random_u64() -> u64 {
    let mut b = [0u8; 8];
    win::random(&mut b);
    u64::from_le_bytes(b)
}

fn with_type(r: Resp, ctype: &str) -> Resp {
    r.with_header(Header::from_bytes("Content-Type", ctype).unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
        .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap())
}

fn json_resp(code: u16, v: serde_json::Value) -> Resp {
    with_type(
        Response::from_string(v.to_string()).with_status_code(code),
        "application/json; charset=utf-8",
    )
}

fn ok() -> Resp {
    json_resp(200, json!({ "ok": true }))
}

fn html(body: &str) -> Resp {
    with_type(Response::from_string(body), "text/html; charset=utf-8")
}

fn normalize_note(raw: &str) -> Result<String, &'static str> {
    let text: String = raw.trim().chars().filter(|c| *c != '\0').collect();
    if text.is_empty() {
        return Err("bos");
    }
    if text.chars().count() > NOTE_MAX_CHARS {
        return Err("uzun");
    }
    Ok(text)
}

fn read_body(req: &mut Request, max: usize) -> io::Result<Vec<u8>> {
    if req.body_length().is_some_and(|n| n > max) {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "uzun"));
    }
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    let reader = req.as_reader();
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if out.len() + n > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "uzun"));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

fn notes_list(st: &State) -> Vec<serde_json::Value> {
    st.notes
        .iter()
        .rev()
        .map(|n| {
            json!({
                "id": n.id.to_string(),
                "metin": n.text,
                "kim": if n.from_phone { "telefon" } else { "bilgisayar" },
                "saat": n.time,
            })
        })
        .collect()
}

fn post_note(req: &mut Request, app: &App, from_phone: bool) -> Resp {
    let raw = match read_body(req, NOTE_MAX_BYTES) {
        Ok(b) => b,
        Err(_) => return json_resp(413, json!({ "hata": "uzun" })),
    };
    let text = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => return json_resp(400, json!({ "hata": "utf8" })),
    };
    let text = match normalize_note(&text) {
        Ok(s) => s,
        Err("bos") => return json_resp(400, json!({ "hata": "bos" })),
        Err(_) => return json_resp(413, json!({ "hata": "uzun" })),
    };
    let id = app.note_seq.fetch_add(1, Ordering::Relaxed);
    let mut st = app.state.lock().unwrap();
    st.notes.push(Note {
        id,
        text,
        from_phone,
        time: win::clock(),
    });
    if st.notes.len() > NOTE_KEEP {
        let extra = st.notes.len() - NOTE_KEEP;
        st.notes.drain(0..extra);
    }
    json_resp(200, json!({ "ok": true, "id": id.to_string() }))
}

fn clear_notes(app: &App) -> Resp {
    app.state.lock().unwrap().notes.clear();
    ok()
}

fn outbox_dir() -> Option<PathBuf> {
    Some(crate::cfg::dir()?.join("telefona"))
}

/// Önceki oturumdan kalan kopyaları siler. Dosyanın aslına dokunulmaz.
fn reset_outbox_dir() {
    if let Some(d) = outbox_dir() {
        let _ = fs::remove_dir_all(&d);
        let _ = fs::create_dir_all(&d);
    }
}

fn outbox_list(st: &State) -> Vec<serde_json::Value> {
    st.outbox
        .iter()
        .rev()
        .map(|f| json!({ "id": f.id.to_string(), "ad": f.name, "boyut": f.size }))
        .collect()
}

fn take_outbox(app: &App, id: Option<u64>) -> Vec<OutFile> {
    let mut st = app.state.lock().unwrap();
    if id.is_none() {
        return std::mem::take(&mut st.outbox);
    }
    let id = id.unwrap();
    let mut kept = Vec::new();
    let mut gone = Vec::new();
    for f in st.outbox.drain(..) {
        if f.id == id {
            gone.push(f);
        } else {
            kept.push(f);
        }
    }
    st.outbox = kept;
    gone
}

fn delete_outbox(files: Vec<OutFile>) {
    for f in files {
        let _ = fs::remove_file(f.path);
    }
}

fn content_disposition(name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii() && c != '"' && c != '\\' && !c.is_control() {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut enc = String::new();
    for b in name.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'-' | b'_') {
            enc.push(*b as char);
        } else {
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    let ascii = if ascii.is_empty() { "dosya".into() } else { ascii };
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{enc}")
}

fn mime_of(name: &str) -> &'static str {
    match Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "pdf" => "application/pdf",
        "txt" => "text/plain; charset=utf-8",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Panelden gelen dosyayı telefona kopyalar. Asıl dosyaya dokunulmaz.
fn store_for_phone(req: &mut Request, app: &App) -> Resp {
    let raw_name = header(req, "X-Filename").map(str::to_string).unwrap_or_default();
    let mut name = safe_name(&raw_name);
    if name.is_empty() {
        name = format!("dosya_{}", win::clock().replace(':', ""));
    }
    let Some(dir) = outbox_dir() else {
        return json_resp(500, json!({ "hata": "klasor" }));
    };
    if let Err(e) = fs::create_dir_all(&dir) {
        return json_resp(500, json!({ "hata": e.to_string() }));
    }
    let id = app.note_seq.fetch_add(1, Ordering::Relaxed);
    let dest = dir.join(format!("{id:016x}_{name}"));
    let result = (|| -> io::Result<u64> {
        let mut out = io::BufWriter::with_capacity(1 << 20, File::create(&dest)?);
        let reader = req.as_reader();
        let mut buf = vec![0u8; 1 << 20];
        let mut total = 0u64;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n])?;
            total += n as u64;
        }
        out.flush()?;
        Ok(total)
    })();
    let size = match result {
        Ok(n) => n,
        Err(e) => {
            let _ = fs::remove_file(&dest);
            return json_resp(500, json!({ "hata": e.to_string() }));
        }
    };
    {
        let mut st = app.state.lock().unwrap();
        st.outbox.push(OutFile {
            id,
            name: name.clone(),
            path: dest,
            size,
        });
        while st.outbox.len() > 100 {
            if let Some(old) = st.outbox.first() {
                let _ = fs::remove_file(&old.path);
            }
            st.outbox.remove(0);
        }
    }
    json_resp(200, json!({ "ok": true, "id": id.to_string(), "ad": name, "boyut": size }))
}

fn serve_outbox(req: Request, app: &App, id: &str) {
    let parsed = id.parse::<u64>().ok();
    let found = parsed.and_then(|id| {
        app.state
            .lock()
            .unwrap()
            .outbox
            .iter()
            .find(|f| f.id == id)
            .map(|f| (f.path.clone(), f.name.clone()))
    });
    let Some((path, name)) = found.filter(|(p, _)| p.is_file()) else {
        let _ = req.respond(json_resp(404, json!({ "hata": "yok" })));
        return;
    };
    let Ok(file) = File::open(&path) else {
        let _ = req.respond(json_resp(404, json!({ "hata": "yok" })));
        return;
    };
    let resp = Response::from_file(file)
        .with_header(Header::from_bytes("Content-Type", mime_of(&name)).unwrap())
        .with_header(Header::from_bytes("Content-Disposition", content_disposition(&name)).unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
        .with_header(Header::from_bytes("X-Content-Type-Options", "nosniff").unwrap());
    let _ = req.respond(resp);
}

/// Metindeki ilk http(s) adresini ayıklar. `javascript:`, `file:` ve kullanıcı bilgili
/// (`http://kullanici@...`) adresler açılmaz.
fn first_http_url(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = ["https://", "http://"].iter().filter_map(|p| lower.find(p)).min()?;
    let rest = &text[start..];
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let mut url = rest[..end].trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | '…' | '»' | '>' | '"' | '\''));
    if url.ends_with(')') && !url.contains('(') {
        url = &url[..url.len() - 1];
    }
    if url.ends_with(']') && !url.contains('[') {
        url = &url[..url.len() - 1];
    }
    let scheme = if url.len() >= 8 && url.as_bytes()[..8].eq_ignore_ascii_case(b"https://") {
        "https://"
    } else if url.len() >= 7 && url.as_bytes()[..7].eq_ignore_ascii_case(b"http://") {
        "http://"
    } else {
        return None;
    };
    let after = &url[scheme.len()..];
    if after.is_empty()
        || after.contains('@')
        || after.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '\\'))
    {
        return None;
    }
    let host = after.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}{after}"))
}

fn open_posted_url(req: &mut Request) -> Resp {
    let raw = match read_body(req, 2048) {
        Ok(b) => b,
        Err(_) => return json_resp(413, json!({ "hata": "uzun" })),
    };
    let text = match String::from_utf8(raw) {
        Ok(s) => s,
        Err(_) => return json_resp(400, json!({ "hata": "utf8" })),
    };
    let trimmed = text.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("https://") && !lower.starts_with("http://") {
        return json_resp(400, json!({ "hata": "adres" }));
    }
    let Some(url) = first_http_url(trimmed) else {
        return json_resp(400, json!({ "hata": "adres" }));
    };
    win::shell_open(&url, "");
    ok()
}

// ---------------------------------------------------------------- HTTP

fn handle(mut req: Request, app: &App) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("/").to_string();
    let peer = req.remote_addr().map(|a| a.ip());
    let loopback = peer.is_some_and(|ip| ip.is_loopback());
    // Panel uçları yalnızca bu bilgisayardan ve panelin kendi sayfasından çağrılabilir: başka bir
    // web sayfası (Origin farklı) ya da ad çözümleme oyunu (Host farklı) bunlara ulaşamaz.
    let own_origins = [format!("127.0.0.1:{}", app.port), format!("localhost:{}", app.port)];
    let host_ok = header(&req, "Host").is_some_and(|h| own_origins.iter().any(|o| o == h));
    let origin_ok = header(&req, "Origin").is_none_or(|o| own_origins.iter().any(|h| o == format!("http://{h}")));
    let local = loopback && host_ok && origin_ok;
    let token_ok = query_param(&url, "t")
        .map(percent_decode)
        .or_else(|| header(&req, "X-Token").map(str::to_string))
        .is_some_and(|t| t == app.token);
    let q = |k: &str| query_param(&url, k).map(percent_decode);
    // Büyük dosya belleğe alınmaz; yanıt türü diğer uçlardan farklı olduğu için burada dönülür.
    if req.method() == &Method::Get && path == "/dl" && token_ok {
        let id = q("id").unwrap_or_default();
        serve_outbox(req, app, &id);
        return;
    }

    let resp = match (req.method(), path.as_str()) {
        (Method::Get, "/ping") => json_resp(200, json!({ "ok": true, "app": APP_ID, "surum": update::VERSION })),
        (Method::Get, "/i18n.json") => with_type(
            Response::from_string(lang::all_json()),
            "application/json; charset=utf-8",
        ),
        (Method::Get, "/icon.svg") => with_type(Response::from_string(ICON_SVG), "image/svg+xml"),

        // --- telefon
        (Method::Get, "/") if token_ok => {
            touch_phone(app, peer, loopback);
            html(PHONE_PAGE)
        }
        (Method::Get, "/") if loopback => Response::from_string("")
            .with_status_code(302)
            .with_header(Header::from_bytes("Location", "/panel").unwrap()),
        (Method::Get, "/") => with_type(
            Response::from_string(
                "Invalid address. Scan the QR code shown on the computer.\nGeçersiz adres. Bilgisayardaki QR kodu okutun.",
            )
            .with_status_code(403),
            "text/plain; charset=utf-8",
        ),
        (Method::Get, "/hb") if token_ok => {
            touch_phone(app, peer, loopback);
            let st = app.state.lock().unwrap();
            let notlar = notes_list(&st);
            let gelen = outbox_list(&st);
            drop(st);
            json_resp(200, json!({ "ok": true, "notlar": notlar, "gelen": gelen }))
        }
        (Method::Post, "/note") if token_ok => {
            touch_phone(app, peer, loopback);
            post_note(&mut req, app, true)
        }
        (Method::Post, "/notes-clear") if token_ok => clear_notes(app),
        (Method::Post, "/upload") if token_ok => upload(&mut req, app),
        (Method::Post, "/upload") => json_resp(403, json!({ "hata": "anahtar" })),

        // --- panel (yalnızca bu bilgisayardan)
        (Method::Get, "/panel") if local => {
            poll(app);
            html(PANEL_PAGE)
        }
        (Method::Get, "/qr.svg") if local => with_type(Response::from_string(app.qr_svg.clone()), "image/svg+xml"),
        (Method::Get, "/api/state") if local => json_resp(200, state_json(app)),
        (Method::Post, "/api/open-folder") if local => {
            let target = app.state.lock().unwrap().cfg.target();
            let _ = fs::create_dir_all(&target);
            win::shell_open(&target.to_string_lossy(), "");
            ok()
        }
        (Method::Post, "/api/open-file") if local => {
            let st = app.state.lock().unwrap();
            let entry = q("i").and_then(|i| i.parse::<usize>().ok()).and_then(|i| st.files.get(i));
            if let Some(e) = entry.filter(|e| e.path.is_file()) {
                if q("goster").is_some() {
                    win::show_in_folder(&e.path);
                } else {
                    win::shell_open(&e.path.to_string_lossy(), "");
                }
            }
            ok()
        }
        (Method::Post, "/api/settings") if local => {
            let mut st = app.state.lock().unwrap();
            if let Some(l) = q("dil").filter(|l| l == "oto" || lang::known(l)) {
                st.cfg.lang = l;
            }
            if let Some(t) = q("tema").filter(|t| matches!(t.as_str(), "sistem" | "acik" | "koyu")) {
                st.cfg.theme = t;
            }
            if let Some(a) = q("oto") {
                st.cfg.auto_update = a == "1";
                update::set_auto(st.cfg.auto_update);
            }
            cfg::save(&st.cfg);
            ok()
        }
        (Method::Post, "/api/pick-folder") if local => {
            let title = q("baslik").unwrap_or_default();
            // Pencere açıkken durum kilidi tutulmaz.
            if let Some(dir) = win::pick_folder(&title) {
                let mut st = app.state.lock().unwrap();
                st.cfg.folder = Some(dir);
                cfg::save(&st.cfg);
            }
            ok()
        }
        (Method::Post, "/api/reset-folder") if local => {
            let mut st = app.state.lock().unwrap();
            st.cfg.folder = None;
            cfg::save(&st.cfg);
            ok()
        }
        (Method::Post, "/api/update-check") if local => {
            update::check_now();
            ok()
        }
        (Method::Post, "/api/update-install") if local => {
            let _ = req.respond(ok());
            thread::sleep(Duration::from_millis(200));
            update::apply_and_restart();
            return;
        }
        (Method::Post, "/api/to-phone") if local => store_for_phone(&mut req, app),
        (Method::Post, "/api/out-remove") if local => {
            if let Some(id) = q("id").and_then(|s| s.parse().ok()) {
                delete_outbox(take_outbox(app, Some(id)));
            }
            ok()
        }
        (Method::Post, "/api/out-clear") if local => {
            delete_outbox(take_outbox(app, None));
            ok()
        }
        (Method::Post, "/api/note") if local => post_note(&mut req, app, false),
        (Method::Post, "/api/notes-clear") if local => clear_notes(app),
        (Method::Post, "/api/open-url") if local => open_posted_url(&mut req),
        (Method::Post, "/api/bye") if local => {
            app.state.lock().unwrap().bye = Some(Instant::now());
            ok()
        }
        (Method::Post, "/api/quit") if local => {
            let _ = req.respond(ok());
            thread::sleep(Duration::from_millis(100));
            std::process::exit(0);
        }
        _ => json_resp(404, json!({ "hata": "bulunamadi" })),
    };
    let _ = req.respond(resp);
}

fn touch_phone(app: &App, peer: Option<IpAddr>, loopback: bool) {
    if let Some(ip) = peer.filter(|_| !loopback) {
        app.state.lock().unwrap().phone = Some((ip.to_string(), Instant::now()));
    }
}

fn poll(app: &App) {
    app.idle.store(0, Ordering::Relaxed);
    let mut st = app.state.lock().unwrap();
    st.last_poll = Instant::now();
    st.bye = None;
}

fn state_json(app: &App) -> serde_json::Value {
    poll(app);
    let st = app.state.lock().unwrap();
    // Sayaçlar bu oturumda tamamlanan her aktarımı sayar; bilgisayarda zaten bulunduğu için
    // yeniden yazılmayan dosyalar da dahildir (listede "zaten vardı" olarak görünürler).
    let (count, total) = st.files.iter().fold((0u64, 0u64), |(n, t), e| (n + 1, t + e.size));
    let files: Vec<_> = st
        .files
        .iter()
        .enumerate()
        .rev()
        .take(300)
        .map(|(i, e)| {
            let dir = e.path.parent().map(|p| p.display().to_string()).unwrap_or_default();
            json!({ "i": i, "ad": e.name, "klasor": dir, "boyut": e.size, "saat": e.time, "atlandi": e.skipped })
        })
        .collect();
    let running: Vec<_> = st
        .running
        .iter()
        .map(|r| json!({ "id": format!("{:x}", r.id), "ad": r.name, "alinan": r.received, "toplam": r.total }))
        .collect();
    let up = update::info();
    json!({
        "surum": update::VERSION,
        "url": app.url,
        "klasor": st.cfg.target().display().to_string(),
        "klasorOzel": st.cfg.folder.is_some(),
        "portNotu": app.port_note.map(|(a, b)| json!([a, b])),
        // Bu oturumda bir telefon bağlandı mı, şu an bağlı mı?
        "telefon": st.phone.is_some(),
        "bagli": st.phone.as_ref().is_some_and(|(_, t)| t.elapsed() < PHONE_ALIVE),
        "aktif": app.active_uploads.load(Ordering::Relaxed),
        "adet": count,
        "toplam": total,
        "suren": running,
        "dosyalar": files,
        "notlar": notes_list(&st),
        "giden": outbox_list(&st),
        "dil": st.cfg.lang,
        "sistemDil": lang::system_code(),
        "tema": st.cfg.theme,
        "otoGuncelle": st.cfg.auto_update,
        "kurulu": install::is_installed_copy(),
        "guncelleme": {
            "faz": format!("{:?}", up.phase).to_lowercase(),
            "surum": up.version,
            "hata": up.error,
            "denetim": up.checked,
            "notlar": up.notes,
        },
        "depo": update::project_page(),
    })
}

struct ActiveGuard<'a>(&'a App, u64);
impl Drop for ActiveGuard<'_> {
    fn drop(&mut self) {
        self.0.active_uploads.fetch_sub(1, Ordering::Relaxed);
        let mut st = self.0.state.lock().unwrap();
        st.running.retain(|r| r.id != self.1);
        st.last_upload = Instant::now();
    }
}

fn upload(req: &mut Request, app: &App) -> Resp {
    app.active_uploads.fetch_add(1, Ordering::Relaxed);
    let run_id = random_u64();
    let _guard = ActiveGuard(app, run_id);
    let peer = req.remote_addr().map(|a| a.ip());
    touch_phone(app, peer, peer.is_some_and(|ip| ip.is_loopback()));

    let expected = req.body_length().map(|n| n as u64);
    let raw_name = header(req, "X-Filename")
        .map(str::to_string)
        .or_else(|| query_param(req.url(), "name").map(str::to_string))
        .unwrap_or_default();
    let modified = header(req, "X-Modified").and_then(|v| v.parse::<u64>().ok());

    let dir = {
        let shown = safe_name(&raw_name);
        let mut st = app.state.lock().unwrap();
        st.running.push(Running {
            id: run_id,
            name: if shown.is_empty() { "…".into() } else { shown },
            received: 0,
            total: expected,
        });
        st.cfg.target().join(win::today())
    };
    let fail = |e: &dyn std::fmt::Display| json_resp(500, json!({ "hata": e.to_string() }));
    if let Err(e) = fs::create_dir_all(&dir) {
        return fail(&e);
    }
    let tmp = dir.join(format!(".yukleniyor_{:016x}", random_u64()));

    let result = (|| -> io::Result<(u64, [u8; 16])> {
        let mut out = io::BufWriter::with_capacity(1 << 20, File::create(&tmp)?);
        let reader = req.as_reader();
        let mut buf = vec![0u8; 1 << 20];
        let mut head = [0u8; 16];
        let mut total: u64 = 0;
        loop {
            let n = reader.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if total < 16 {
                let take = (16 - total as usize).min(n);
                head[total as usize..total as usize + take].copy_from_slice(&buf[..take]);
            }
            out.write_all(&buf[..n])?;
            total += n as u64;
            if let Some(r) = app.state.lock().unwrap().running.iter_mut().find(|r| r.id == run_id) {
                r.received = total;
            }
        }
        out.flush()?;
        if let Some(exp) = expected {
            if exp != total {
                return Err(io::Error::other(format!("eksik veri ({total}/{exp})")));
            }
        }
        Ok((total, head))
    })();

    let (size, head) = match result {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            return fail(&e);
        }
    };

    let ext = sniff_ext(&head[..(size.min(16) as usize)]);
    let mut name = safe_name(&raw_name);
    if name.is_empty() {
        name = format!("iPhone_{}{}", win::clock().replace(':', ""), ext);
    } else if Path::new(&name).extension().is_none() {
        name.push_str(ext);
    }

    let record = |name: &str, path: PathBuf, skipped: bool| {
        app.state.lock().unwrap().files.push(Entry {
            name: name.to_string(),
            path,
            size,
            time: win::clock(),
            skipped,
        });
    };

    let dest = match unique_path(&dir, &name, size) {
        Ok(d) => d,
        Err(existing) => {
            let _ = fs::remove_file(&tmp);
            record(&name, existing, true);
            return json_resp(200, json!({ "durum": "atlandi", "ad": name }));
        }
    };
    if let Err(e) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return fail(&e);
    }

    // Telefonun bildirdiği tarih gerçekçiyse dosya tarihini ona ayarla.
    if let Some(ms) = modified.filter(|&m| m > 0) {
        let t = UNIX_EPOCH + Duration::from_millis(ms);
        let fresh = SystemTime::now()
            .duration_since(t)
            .map(|d| d < Duration::from_secs(120))
            .unwrap_or(true);
        if !fresh {
            if let Ok(f) = File::options().write(true).open(&dest) {
                let _ = f.set_modified(t);
            }
        }
    }

    let fname = dest.file_name().and_then(|s| s.to_str()).unwrap_or(&name).to_string();
    record(&fname, dest, false);
    json_resp(200, json!({ "durum": "kaydedildi", "ad": fname, "boyut": size }))
}

const ICON_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect x="4" y="4" width="92" height="92" rx="20" fill="#1a73c9"/><path d="M44 20h12v26h13L50 65 31 46h13z" fill="#fff"/><path d="M24 58h8v14h36V58h8v22H24z" fill="#fff"/></svg>"##;

// ---------------------------------------------------------------- main

fn fatal(msg: &str) -> ! {
    win::message(msg, 0x10);
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);

    // Yayımlama komutları (GitHub Actions ve yayimla.ps1 kullanır).
    match (args.get(1).map(String::as_str), args.len()) {
        (Some("--anahtar-uret"), 3) => std::process::exit(update::cmd_keygen(&args[2])),
        (Some("--imzala"), 5) => std::process::exit(update::cmd_sign(&args[2], &args[3], &args[4])),
        (Some("--imza-dogrula"), 4) => std::process::exit(update::cmd_verify(&args[2], &args[3])),
        (Some("--damgala"), 3) => std::process::exit(stamp::cmd_stamp(&args[2])),
        _ => {}
    }
    // Güncelleme sonrası: eski sürecin kapanıp portu bırakmasını bekle.
    if let Some(pid) = args.iter().find_map(|a| a.strip_prefix("--after=")?.parse::<u32>().ok()) {
        win::wait_pid(pid, 15_000);
    }
    if has("--kaldir") {
        install::uninstall(has("--evet"));
        return;
    }
    // --tasinabilir: kurmadan, bulunduğu klasörden çalışır (güncelleme de yapılmaz).
    let portable = has("--tasinabilir") || std::env::var_os("IPHONEFIX_TASINABILIR").is_some();
    let headless = std::env::var_os("IPHONEFIX_PANELSIZ").is_some();
    let restarted = has("--yeniden");

    if !portable && install::self_install(&args) {
        return; // kurulu kopya başlatıldı
    }
    if !portable && update::apply_at_start(&args) {
        return; // yeni sürüm başlatıldı
    }
    if !portable {
        install::upkeep();
    }

    reset_outbox_dir();
    let cfg = cfg::load();
    if let Err(e) = fs::create_dir_all(cfg.target()) {
        fatal(&format!("{}\n\n{e}", cfg.target().display()));
    }

    // Port: ayarlanan port doluysa ve orada bu program çalışıyorsa sadece paneli aç;
    // başka bir program tutuyorsa sıradaki boş portu kullan.
    let mut bound = None;
    for port in port_range(cfg.port) {
        match Server::http(("0.0.0.0", port)) {
            Ok(s) => {
                bound = Some((s, port));
                break;
            }
            Err(_) if is_our_instance(port) => {
                if !headless {
                    open_panel(port);
                }
                return;
            }
            Err(_) => continue,
        }
    }
    let Some((server, port)) = bound else {
        fatal(&format!("Ports {}-{} are all in use.", cfg.port, cfg.port + 9));
    };

    let url = format!("http://{}:{}/?t={}", lan_ip(), port, cfg.token);
    let now = Instant::now();
    let auto_update = cfg.auto_update;
    let app = Arc::new(App {
        port,
        token: cfg.token.clone(),
        qr_svg: qr_svg(&url),
        url,
        port_note: (port != cfg.port).then_some((cfg.port, port)),
        state: Mutex::new(State {
            cfg,
            running: Vec::new(),
            files: Vec::new(),
            notes: Vec::new(),
            outbox: Vec::new(),
            phone: None,
            bye: None,
            last_poll: now,
            last_upload: now,
        }),
        active_uploads: AtomicUsize::new(0),
        idle: AtomicU64::new(0),
        note_seq: AtomicU64::new(1),
    });
    let server = Arc::new(server);

    for _ in 0..WORKERS {
        let server = Arc::clone(&server);
        let app = Arc::clone(&app);
        thread::spawn(move || {
            while let Ok(req) = server.recv() {
                handle(req, &app);
            }
        });
    }

    if !portable {
        update::start(auto_update, || {});
    }
    if !headless && !restarted {
        open_panel(port);
    }

    loop {
        thread::sleep(Duration::from_millis(500));
        let idle = app.idle.fetch_add(1, Ordering::Relaxed);
        let busy = app.active_uploads.load(Ordering::Relaxed) > 0;
        let st = app.state.lock().unwrap();

        // Panel penceresi kapandıysa (ve süren aktarım yoksa) programı kapat. Kapanış bildirimi
        // gelmediyse uzun süre yoklanmamak da aynı anlama gelir.
        let closed = st.bye.is_some_and(|bye| bye.elapsed() > CLOSE_GRACE && st.last_poll <= bye);
        let abandoned = !headless && idle > if restarted && st.last_poll == now { 40 } else { IDLE_TICKS };
        if (closed || abandoned) && !busy {
            std::process::exit(0);
        }

        // İndirilip doğrulanmış güncelleme: aktarım yokken kendiliğinden kurulur. Açık panel
        // yeni sürüme yeniden bağlanır.
        let quiet = !busy && st.last_upload.elapsed() > Duration::from_secs(8);
        if st.cfg.auto_update && quiet && update::info().phase == update::Phase::Ready {
            drop(st);
            update::apply_and_restart();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_text() {
        assert_eq!(normalize_note("  merhaba ").unwrap(), "merhaba");
        assert_eq!(normalize_note("a\0b").unwrap(), "ab");
        assert!(normalize_note("   ").is_err());
        assert!(normalize_note(&"x".repeat(NOTE_MAX_CHARS + 1)).is_err());
    }

    #[test]
    fn urls() {
        assert_eq!(
            first_http_url("bak https://ornek.com/a.").as_deref(),
            Some("https://ornek.com/a")
        );
        assert_eq!(
            first_http_url("https://en.wikipedia.org/wiki/Rust_(programming_language)").as_deref(),
            Some("https://en.wikipedia.org/wiki/Rust_(programming_language)")
        );
        assert_eq!(first_http_url("(https://ornek.com/yol)").as_deref(), Some("https://ornek.com/yol"));
        assert!(first_http_url("javascript:alert(1)").is_none());
        assert!(first_http_url("file:///C:/Windows").is_none());
        assert!(first_http_url("http://kullanici@ornek.com").is_none());
        assert!(first_http_url("sadece yazi").is_none());
    }
}
