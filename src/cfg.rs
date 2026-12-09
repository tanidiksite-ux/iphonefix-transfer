//! Ayarların program klasöründeki ayarlar.ini dosyasında saklanması.

use std::path::PathBuf;

pub const DEFAULT_PORT: u16 = 8765;

#[derive(Clone)]
pub struct Cfg {
    pub port: u16,
    /// Telefonun adresindeki erişim anahtarı.
    pub token: String,
    /// Kullanıcının seçtiği kayıt klasörü; yoksa Masaüstü\iPhone.
    pub folder: Option<PathBuf>,
    /// "oto" ya da bir dil kodu.
    pub lang: String,
    /// "sistem", "acik" ya da "koyu".
    pub theme: String,
    pub auto_update: bool,
}

/// Programın kendi dosyalarını (ayarlar, güncelleme) tuttuğu klasör: exe'nin yanı.
pub fn dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("ayarlar.ini"))
}

pub fn default_folder() -> PathBuf {
    crate::win::desktop_dir()
        .or_else(dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("iPhone")
}

impl Cfg {
    pub fn target(&self) -> PathBuf {
        self.folder.clone().unwrap_or_else(default_folder)
    }
}

fn new_token() -> String {
    let mut b = [0u8; 4];
    if !crate::win::random(&mut b) {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        b = n.to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn load() -> Cfg {
    let mut c = Cfg {
        port: DEFAULT_PORT,
        token: String::new(),
        folder: None,
        lang: "oto".into(),
        theme: "sistem".into(),
        auto_update: true,
    };
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        match k.trim() {
            "port" => c.port = v.parse().ok().filter(|p| *p >= 1024).unwrap_or(DEFAULT_PORT),
            "anahtar" if v.len() >= 6 && v.chars().all(|ch| ch.is_ascii_alphanumeric()) => c.token = v.to_string(),
            "klasor" if !v.is_empty() => c.folder = Some(PathBuf::from(v)),
            "dil" if crate::lang::known(v) => c.lang = v.to_string(),
            "tema" if matches!(v, "acik" | "koyu") => c.theme = v.to_string(),
            "oto_guncelle" => c.auto_update = v != "0",
            _ => {}
        }
    }
    if c.token.is_empty() {
        c.token = new_token();
        save(&c);
    }
    c
}

pub fn save(c: &Cfg) {
    let Some(p) = path() else {
        return;
    };
    let text = format!(
        "port={}\r\nanahtar={}\r\nklasor={}\r\ndil={}\r\ntema={}\r\noto_guncelle={}\r\n",
        c.port,
        c.token,
        c.folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default(),
        c.lang,
        c.theme,
        c.auto_update as u8
    );
    let _ = std::fs::write(p, text);
}
