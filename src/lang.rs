//! Diller. Çeviriler `diller/<kod>.json` dosyalarındadır ve programa gömülür; arayüz (panel ve
//! telefon sayfası) bunları /i18n.json adresinden alır. Windows görüntüleme dili otomatik seçilir.

macro_rules! langs {
    ($($code:literal),* $(,)?) => {
        pub const LANGS: &[(&str, &str)] = &[
            $(($code, include_str!(concat!("../diller/", $code, ".json")))),*
        ];
    };
}

langs!(
    "tr", "en", "zh", "zh-tw", "es", "ar", "hi", "bn", "pt", "ru", "de", "fr", "ja", "ko", "it", "nl", "pl", "uk",
    "id", "vi", "fa", "cs", "th", "he", "el", "sv", "ro", "hu", "ms", "ur",
);

#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Windows görüntüleme dili Türkçe mi?
pub fn system_turkish() -> bool {
    unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x1f }
}

/// Windows görüntüleme diline en uygun dil kodu.
pub fn system_code() -> &'static str {
    let id = unsafe { GetUserDefaultUILanguage() };
    match id & 0x3ff {
        0x1f => "tr",
        // Basitleştirilmiş Çince: Çin, Singapur. Geleneksel Çince: Tayvan, Hong Kong, Makao.
        0x04 if id == 0x0804 || id == 0x1004 => "zh",
        0x04 => "zh-tw",
        0x0a => "es",
        0x01 => "ar",
        0x39 => "hi",
        0x45 => "bn",
        0x16 => "pt",
        0x19 => "ru",
        0x07 => "de",
        0x0c => "fr",
        0x11 => "ja",
        0x12 => "ko",
        0x10 => "it",
        0x13 => "nl",
        0x15 => "pl",
        0x22 => "uk",
        0x21 => "id",
        0x2a => "vi",
        0x29 => "fa",
        0x05 => "cs",
        0x1e => "th",
        0x0d => "he",
        0x08 => "el",
        0x1d => "sv",
        0x18 => "ro",
        0x0e => "hu",
        0x3e => "ms",
        0x20 => "ur",
        _ => "en",
    }
}

pub fn known(code: &str) -> bool {
    LANGS.iter().any(|(c, _)| *c == code)
}

/// Bütün diller tek JSON nesnesinde: {"tr":{...},"en":{...},...}
pub fn all_json() -> &'static str {
    static ALL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let parts: Vec<String> = LANGS
            .iter()
            .map(|(code, text)| format!("\"{code}\":{}", text.trim_start_matches('\u{feff}').trim()))
            .collect();
        format!("{{{}}}", parts.join(","))
    })
}

/// Sistem dilinde tek bir metin (kurulum penceresi için); yoksa İngilizcesi.
pub fn text(key: &str) -> String {
    let find = |code: &str| -> Option<String> {
        let (_, raw) = LANGS.iter().find(|(c, _)| *c == code)?;
        let v: serde_json::Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).ok()?;
        Some(v.get(key)?.as_str()?.to_string())
    };
    find(system_code()).or_else(|| find("en")).unwrap_or_default()
}
