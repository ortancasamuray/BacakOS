//! Yapay zekâ sağlayıcıları: yerel (Ollama, okulun yzsunucu'su) ve genel
//! (OpenAI uyumlu uç noktalar, Claude). Hepsi aynı `sohbet` çağrısıyla,
//! yanıtı parça parça (akış) verir.
//!
//! * Ollama: kendi `/api/chat` uç noktası (NDJSON akış); Qwen3 gibi düşünen
//!   modellerde `think:false` istenir (desteklemeyen sürümde onsuz yinelenir).
//! * yzsunucu: OpenAI uyumlu `/v1/chat/completions` (akışsız JSON yanıt).
//! * OpenAI uyumlu: `{adres}/chat/completions`, SSE (`data: {...}`); OpenAI,
//!   Gemini, Groq, DeepSeek, OpenRouter, Mistral ya da LM Studio/llama-server.
//! * Claude: `/v1/messages`, SSE (`content_block_delta`).
//!
//! Anahtarlar ayar dosyasında değil, `yz-anahtar-<tür>` dosyasında (0600) durur.

use bacak_sdk::dil::{tr, trf};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tur {
    Ollama,
    Yzsunucu,
    OpenAi,
    Claude,
}

impl Tur {
    pub const HEPSI: [Tur; 4] = [Tur::Ollama, Tur::Yzsunucu, Tur::OpenAi, Tur::Claude];

    pub fn sira(self) -> i32 {
        Tur::HEPSI.iter().position(|t| *t == self).unwrap_or(0) as i32
    }
    pub fn siradan(i: i32) -> Tur {
        Tur::HEPSI.get(i.max(0) as usize).copied().unwrap_or(Tur::Ollama)
    }
    fn kod(self) -> &'static str {
        match self {
            Tur::Ollama => "ollama",
            Tur::Yzsunucu => "yzsunucu",
            Tur::OpenAi => "openai",
            Tur::Claude => "claude",
        }
    }
    fn koddan(k: &str) -> Option<Tur> {
        Tur::HEPSI.into_iter().find(|t| t.kod() == k)
    }
    pub fn ad(self) -> &'static str {
        match self {
            Tur::Ollama => "Ollama",
            Tur::Yzsunucu => tr("Okul sunucusu"),
            Tur::OpenAi => tr("OpenAI uyumlu"),
            Tur::Claude => "Claude",
        }
    }
    pub fn anahtar_gerekli(self) -> bool {
        matches!(self, Tur::OpenAi | Tur::Claude)
    }
    pub fn varsayilan_adres(self) -> String {
        match self {
            Tur::Ollama => "http://localhost:11434".into(),
            Tur::Yzsunucu => yzsunucu_adresi(),
            Tur::OpenAi => "https://api.openai.com/v1".into(),
            Tur::Claude => "https://api.anthropic.com".into(),
        }
    }
    pub fn varsayilan_model(self) -> &'static str {
        match self {
            Tur::Ollama => "",
            Tur::Yzsunucu => "",
            Tur::OpenAi => "",
            Tur::Claude => "claude-opus-5-5",
        }
    }
}

/// Tahtanın da kullandığı okul sunucusu adresi (`/etc/tahta/yzsunucu`).
fn yzsunucu_adresi() -> String {
    std::env::var("TAHTA_YZSUNUCU")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/tahta/yzsunucu").ok())
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "http://yzsunucu.local:8790".into())
}

/// OpenAI uyumlu hazır adresler (ayar penceresindeki çipler).
pub const HAZIR_ADRESLER: [(&str, &str); 7] = [
    ("OpenAI", "https://api.openai.com/v1"),
    ("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai"),
    ("Groq", "https://api.groq.com/openai/v1"),
    ("DeepSeek", "https://api.deepseek.com/v1"),
    ("OpenRouter", "https://openrouter.ai/api/v1"),
    ("Mistral", "https://api.mistral.ai/v1"),
    ("LM Studio", "http://localhost:1234/v1"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Ayar {
    pub tur: Tur,
    pub adres: String,
    pub model: String,
    pub anahtar: String,
}

impl Ayar {
    /// Kayıtlı ayar (yoksa Ollama).
    pub fn oku() -> Ayar {
        let tur = crate::ayarlar::oku("yz-tur").and_then(|k| Tur::koddan(&k)).unwrap_or(Tur::Ollama);
        Ayar::tur_icin(tur)
    }

    /// Bir sağlayıcının kayıtlı adresi, modeli ve anahtarı.
    pub fn tur_icin(tur: Tur) -> Ayar {
        let k = tur.kod();
        Ayar {
            tur,
            adres: crate::ayarlar::oku(&format!("yz-adres-{k}")).filter(|a| !a.is_empty()).unwrap_or_else(|| tur.varsayilan_adres()),
            model: crate::ayarlar::oku(&format!("yz-model-{k}")).unwrap_or_else(|| tur.varsayilan_model().into()),
            anahtar: anahtar_oku(tur),
        }
    }

    pub fn kaydet(&self) -> std::io::Result<()> {
        let k = self.tur.kod();
        crate::ayarlar::yaz("yz-tur", k)?;
        crate::ayarlar::yaz(&format!("yz-adres-{k}"), self.adres.trim())?;
        crate::ayarlar::yaz(&format!("yz-model-{k}"), self.model.trim())?;
        anahtar_yaz(self.tur, self.anahtar.trim())
    }

    /// Veriler okul ağının / bu bilgisayarın dışına çıkıyor mu.
    pub fn bulut_mu(&self) -> bool {
        match self.tur {
            Tur::Ollama | Tur::Yzsunucu => false,
            Tur::Claude => true,
            Tur::OpenAi => !yerel_adres_mi(&self.adres),
        }
    }

    /// Şeritte gösterilen kısa ad: "Ollama · qwen3:8b".
    pub fn kisa_ad(&self) -> String {
        if self.model.is_empty() {
            self.tur.ad().into()
        } else {
            format!("{} · {}", self.tur.ad(), self.model)
        }
    }

    fn kok(&self) -> String {
        self.adres.trim().trim_end_matches('/').to_string()
    }
}

/// Adres bu bilgisayarda ya da yerel ağda mı (localhost, 10/8, 172.16/12, 192.168/16, .local).
pub fn yerel_adres_mi(adres: &str) -> bool {
    let govde = adres.split("://").nth(1).unwrap_or(adres);
    let host = govde.split(['/', '?']).next().unwrap_or("");
    let host = if let Some(h) = host.strip_prefix('[') { h.split(']').next().unwrap_or("") } else { host.rsplit_once(':').map_or(host, |(h, p)| if p.chars().all(|c| c.is_ascii_digit()) { h } else { host }) };
    if host == "localhost" || host.ends_with(".local") || host == "::1" {
        return true;
    }
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        Err(_) => false,
    }
}

fn anahtar_dosyasi(tur: Tur) -> Option<PathBuf> {
    let kok = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(kok.join("yazit").join(format!("yz-anahtar-{}", tur.kod())))
}

fn anahtar_oku(tur: Tur) -> String {
    anahtar_dosyasi(tur).and_then(|d| std::fs::read_to_string(d).ok()).map(|s| s.trim().to_string()).unwrap_or_default()
}

fn anahtar_yaz(tur: Tur, anahtar: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let Some(d) = anahtar_dosyasi(tur) else { return Ok(()) };
    if anahtar.is_empty() {
        let _ = std::fs::remove_file(&d);
        return Ok(());
    }
    if let Some(u) = d.parent() {
        std::fs::create_dir_all(u)?;
    }
    // Önce yalnız sahibin okuyabileceği geçici dosya, sonra taşıma.
    let gecici = d.with_extension("yeni");
    let _ = std::fs::remove_file(&gecici);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&gecici)?;
    f.write_all(anahtar.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(gecici, d)
}

// ------------------------------------------------------------------ istek

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rol {
    Kullanici,
    Asistan,
}

#[derive(Clone, Debug)]
pub struct Istek {
    pub sistem: String,
    pub mesajlar: Vec<(Rol, String)>,
    /// Yanıt JSON olsun (Ollama `format:"json"`, OpenAI `response_format`).
    pub json: bool,
    pub en_cok: u32,
}

fn ajan(sure: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(sure))
        .tls_config(ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build())
        .user_agent(concat!("Yazit/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn baglanti_hatasi(a: &Ayar, e: ureq::Error) -> String {
    let neden = match &e {
        ureq::Error::Timeout(_) => tr("zaman aşımı").to_string(),
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::ConnectionRefused => tr("bağlantı reddedildi (hizmet çalışıyor mu?)").to_string(),
        ureq::Error::HostNotFound => tr("adres bulunamadı").to_string(),
        x => x.to_string(),
    };
    match a.tur {
        Tur::Ollama if neden.contains("reddedildi") => trf("Ollama'ya bağlanılamadı ({}). Ollama kurulu ve açık mı?", &[&a.kok()]),
        _ => trf("{} sağlayıcısına bağlanılamadı: {}", &[&a.tur.ad(), &neden]),
    }
}

/// Hata yanıtının gövdesinden okunur ileti.
fn hata_iletisi(kod: u16, govde: &str) -> String {
    let ileti = serde_json::from_str::<Value>(govde)
        .ok()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("error"))
                .or_else(|| v.get("message"))
                .and_then(|m| m.as_str().map(str::to_string))
        })
        .unwrap_or_else(|| govde.chars().take(300).collect());
    match kod {
        401 | 403 => trf("Anahtar geçersiz ya da yetkisiz (HTTP {}): {}", &[&kod, &ileti]),
        404 => trf("Bulunamadı (HTTP 404): {}", &[&ileti]),
        429 => trf("Sağlayıcı çok fazla istek dedi (HTTP 429): {}", &[&ileti]),
        _ => format!("HTTP {kod}: {ileti}"),
    }
}

/// `<think>…</think>` bloklarını akış içinde ayıklar (parça sınırına dayanıklı).
#[derive(Default)]
pub struct DusunceSuzgeci {
    icinde: bool,
    bekleyen: String,
}

impl DusunceSuzgeci {
    pub fn suz(&mut self, parca: &str) -> String {
        self.bekleyen.push_str(parca);
        let mut cikti = String::new();
        loop {
            let etiket = if self.icinde { "</think>" } else { "<think>" };
            if let Some(i) = self.bekleyen.find(etiket) {
                if !self.icinde {
                    cikti.push_str(&self.bekleyen[..i]);
                }
                self.bekleyen.drain(..i + etiket.len());
                self.icinde = !self.icinde;
                continue;
            }
            // Etiketin başı parçanın sonunda olabilir: o kadarını beklet.
            let mut kalan = 0;
            for n in (1..etiket.len()).rev() {
                if self.bekleyen.ends_with(&etiket[..n]) {
                    kalan = n;
                    break;
                }
            }
            let kes = self.bekleyen.len() - kalan;
            if !self.icinde {
                cikti.push_str(&self.bekleyen[..kes]);
            }
            self.bekleyen.drain(..kes);
            return cikti;
        }
    }
}

/// İsteği gönderir; her yeni metin parçası `parca` ile verilir, sonunda tüm
/// yanıt döner. `iptal` kurulursa okuma kesilir.
pub fn sohbet(a: &Ayar, istek: &Istek, iptal: &AtomicBool, parca: &mut dyn FnMut(&str)) -> Result<String, String> {
    if a.tur.anahtar_gerekli() && a.anahtar.trim().is_empty() {
        return Err(trf("{} için API anahtarı gerekli: Yapay Zekâ → Ayarlar.", &[&a.tur.ad()]));
    }
    // Okul sunucusu tek model çalıştırır: ad gerekmez.
    if a.model.trim().is_empty() && a.tur != Tur::Yzsunucu {
        return Err(tr("Model seçilmedi: Yapay Zekâ → Ayarlar → “Modelleri getir”.").into());
    }
    let mut suzgec = DusunceSuzgeci::default();
    let mut tumu = String::new();
    let mut ver = |m: &str| {
        let s = suzgec.suz(m);
        if !s.is_empty() {
            tumu.push_str(&s);
            parca(&s);
        }
    };
    match a.tur {
        Tur::Ollama => ollama(a, istek, iptal, &mut ver, true)?,
        Tur::Yzsunucu | Tur::OpenAi => openai(a, istek, iptal, &mut ver)?,
        Tur::Claude => claude(a, istek, iptal, &mut ver)?,
    }
    if iptal.load(Ordering::Relaxed) {
        return Err(tr("Durduruldu.").into());
    }
    Ok(tumu.trim().to_string())
}

fn mesajlar_json(istek: &Istek, sistem_ile: bool) -> Vec<Value> {
    let mut v = Vec::new();
    if sistem_ile && !istek.sistem.is_empty() {
        v.push(json!({"role": "system", "content": istek.sistem}));
    }
    for (r, m) in &istek.mesajlar {
        v.push(json!({"role": if *r == Rol::Kullanici { "user" } else { "assistant" }, "content": m}));
    }
    v
}

fn ollama(a: &Ayar, istek: &Istek, iptal: &AtomicBool, ver: &mut dyn FnMut(&str), dusunmesiz: bool) -> Result<(), String> {
    let mut govde = json!({
        "model": a.model.trim(),
        "messages": mesajlar_json(istek, true),
        "stream": true,
        "options": {"temperature": 0.3, "num_ctx": 16384, "num_predict": istek.en_cok},
    });
    if istek.json {
        govde["format"] = json!("json");
    }
    if dusunmesiz {
        govde["think"] = json!(false);
    }
    let yanit = ajan(Duration::from_secs(900))
        .post(&format!("{}/api/chat", a.kok()))
        .header("Content-Type", "application/json")
        .send(govde.to_string())
        .map_err(|e| baglanti_hatasi(a, e))?;
    let kod = yanit.status().as_u16();
    let mut govde = yanit.into_body();
    if kod != 200 {
        let m = govde.read_to_string().unwrap_or_default();
        // Eski Ollama ya da düşünmeyen model `think` alanını tanımayabilir.
        if dusunmesiz && kod == 400 && m.contains("think") {
            return ollama(a, istek, iptal, ver, false);
        }
        if kod == 404 && m.contains("not found") {
            return Err(trf("Ollama'da “{}” modeli yok. Terminalde: ollama pull {}", &[&a.model.trim(), &a.model.trim()]));
        }
        return Err(hata_iletisi(kod, &m));
    }
    for satir in BufReader::new(govde.as_reader()).lines() {
        if iptal.load(Ordering::Relaxed) {
            break;
        }
        let satir = satir.map_err(|e| trf("Yanıt okunamadı: {}", &[&e]))?;
        let Ok(v) = serde_json::from_str::<Value>(&satir) else { continue };
        if let Some(h) = v.get("error").and_then(Value::as_str) {
            return Err(format!("Ollama: {h}"));
        }
        if let Some(m) = v.pointer("/message/content").and_then(Value::as_str) {
            ver(m);
        }
        if v.get("done").and_then(Value::as_bool) == Some(true) {
            break;
        }
    }
    Ok(())
}

/// SSE satırlarını okur; her `data:` yükü `isle`ye gider (false dönerse biter).
fn sse_oku(okuyucu: impl Read, iptal: &AtomicBool, mut isle: impl FnMut(&str) -> Result<bool, String>) -> Result<(), String> {
    for satir in BufReader::new(okuyucu).lines() {
        if iptal.load(Ordering::Relaxed) {
            break;
        }
        let satir = satir.map_err(|e| trf("Yanıt okunamadı: {}", &[&e]))?;
        let Some(veri) = satir.strip_prefix("data:") else { continue };
        let veri = veri.trim();
        if veri == "[DONE]" {
            break;
        }
        if !isle(veri)? {
            break;
        }
    }
    Ok(())
}

fn openai(a: &Ayar, istek: &Istek, iptal: &AtomicBool, ver: &mut dyn FnMut(&str)) -> Result<(), String> {
    let akis = a.tur != Tur::Yzsunucu;
    let mut govde = json!({
        "model": a.model.trim(),
        "messages": mesajlar_json(istek, true),
        "stream": akis,
        "temperature": 0.3,
        "max_tokens": istek.en_cok,
    });
    if istek.json && matches!(a.tur, Tur::OpenAi | Tur::Yzsunucu) {
        govde["response_format"] = json!({"type": "json_object"});
    }
    let kok = if a.tur == Tur::Yzsunucu { format!("{}/v1", a.kok()) } else { a.kok() };
    let mut r = ajan(Duration::from_secs(900)).post(&format!("{kok}/chat/completions")).header("Content-Type", "application/json");
    if !a.anahtar.trim().is_empty() {
        r = r.header("Authorization", &format!("Bearer {}", a.anahtar.trim()));
    }
    let yanit = r.send(govde.to_string()).map_err(|e| baglanti_hatasi(a, e))?;
    let kod = yanit.status().as_u16();
    let tur_bilgisi = yanit.headers().get("content-type").and_then(|h| h.to_str().ok()).unwrap_or("").to_string();
    let mut govde = yanit.into_body();
    if kod != 200 {
        let m = govde.read_to_string().unwrap_or_default();
        // response_format'u tanımayan uç nokta: onsuz yinele.
        if istek.json && kod == 400 && m.contains("response_format") {
            let mut i = istek.clone();
            i.json = false;
            return openai(a, &i, iptal, ver);
        }
        if a.tur == Tur::Yzsunucu && kod == 503 {
            return Err(tr("Okul sunucusu meşgul ya da model yükleniyor; biraz sonra yeniden deneyin.").into());
        }
        return Err(hata_iletisi(kod, &m));
    }
    if !tur_bilgisi.contains("event-stream") {
        let m = govde.with_config().limit(8 << 20).read_to_string().map_err(|e| trf("Yanıt okunamadı: {}", &[&e]))?;
        let v: Value = serde_json::from_str(&m).map_err(|_| tr("Yanıt anlaşılamadı.").to_string())?;
        let metin = v.pointer("/choices/0/message/content").and_then(Value::as_str).ok_or(tr("Yanıtta metin yok."))?;
        ver(metin);
        return Ok(());
    }
    sse_oku(govde.as_reader(), iptal, |veri| {
        let Ok(v) = serde_json::from_str::<Value>(veri) else { return Ok(true) };
        if let Some(h) = v.pointer("/error/message").and_then(Value::as_str) {
            return Err(h.to_string());
        }
        if let Some(m) = v.pointer("/choices/0/delta/content").and_then(Value::as_str) {
            ver(m);
        }
        Ok(true)
    })
}

/// Sunucu tarafı yedek model (ret durumunda) desteklenen Claude modelleri.
fn yedekli_claude(model: &str) -> bool {
    matches!(model, "claude-fable-5-2" | "claude-fable-5-1" | "claude-opus-5-5" | "claude-opus-5" | "claude-sonnet-5-5")
}

fn claude(a: &Ayar, istek: &Istek, iptal: &AtomicBool, ver: &mut dyn FnMut(&str)) -> Result<(), String> {
    let model = a.model.trim();
    let mut govde = json!({
        "model": model,
        "max_tokens": istek.en_cok.max(1024),
        "messages": mesajlar_json(istek, false),
        "stream": true,
    });
    if !istek.sistem.is_empty() {
        govde["system"] = json!(istek.sistem);
    }
    let mut r = ajan(Duration::from_secs(900))
        .post(&format!("{}/v1/messages", a.kok()))
        .header("Content-Type", "application/json")
        .header("x-api-key", a.anahtar.trim())
        .header("anthropic-version", "2026-10-21");
    if yedekli_claude(model) {
        govde["fallbacks"] = json!("default");
        r = r.header("anthropic-beta", "server-side-fallback-2026-07-01");
    }
    let yanit = r.send(govde.to_string()).map_err(|e| baglanti_hatasi(a, e))?;
    let kod = yanit.status().as_u16();
    let mut govde = yanit.into_body();
    if kod != 200 {
        let m = govde.read_to_string().unwrap_or_default();
        return Err(hata_iletisi(kod, &m));
    }
    sse_oku(govde.as_reader(), iptal, |veri| {
        let Ok(v) = serde_json::from_str::<Value>(veri) else { return Ok(true) };
        match v.get("type").and_then(Value::as_str) {
            Some("content_block_delta") => {
                if v.pointer("/delta/type").and_then(Value::as_str) == Some("text_delta") {
                    if let Some(m) = v.pointer("/delta/text").and_then(Value::as_str) {
                        ver(m);
                    }
                }
                Ok(true)
            }
            Some("message_delta") => {
                if v.pointer("/delta/stop_reason").and_then(Value::as_str) == Some("refusal") {
                    return Err(tr("Claude bu isteği yanıtlamadı (güvenlik reddi).").into());
                }
                Ok(true)
            }
            Some("message_stop") => Ok(false),
            Some("error") => Err(v.pointer("/error/message").and_then(Value::as_str).unwrap_or(tr("Claude hatası")).to_string()),
            _ => Ok(true),
        }
    })
}

/// Sağlayıcıdaki modeller (ayar penceresinde seçmek için).
pub fn modeller(a: &Ayar) -> Result<Vec<String>, String> {
    let kok = a.kok();
    let ag = ajan(Duration::from_secs(20));
    let (url, yol) = match a.tur {
        Tur::Ollama => (format!("{kok}/api/tags"), "/models"),
        Tur::Yzsunucu => (format!("{kok}/v1/models"), "/data"),
        Tur::OpenAi => (format!("{kok}/models"), "/data"),
        Tur::Claude => (format!("{kok}/v1/models?limit=100"), "/data"),
    };
    let mut r = ag.get(&url);
    match a.tur {
        Tur::OpenAi if !a.anahtar.trim().is_empty() => r = r.header("Authorization", &format!("Bearer {}", a.anahtar.trim())),
        Tur::Claude => r = r.header("x-api-key", a.anahtar.trim()).header("anthropic-version", "2026-10-21"),
        _ => {}
    }
    let yanit = r.call().map_err(|e| baglanti_hatasi(a, e))?;
    let kod = yanit.status().as_u16();
    let m = yanit.into_body().with_config().limit(8 << 20).read_to_string().map_err(|e| trf("Yanıt okunamadı: {}", &[&e]))?;
    if kod != 200 {
        return Err(hata_iletisi(kod, &m));
    }
    let v: Value = serde_json::from_str(&m).map_err(|_| tr("Model listesi anlaşılamadı.").to_string())?;
    let anahtar = if a.tur == Tur::Ollama { "name" } else { "id" };
    let mut liste: Vec<String> = v
        .pointer(yol)
        .and_then(Value::as_array)
        .map(|d| d.iter().filter_map(|m| m.get(anahtar).and_then(Value::as_str).map(str::to_string)).collect())
        .unwrap_or_default();
    // Yazı modelleri öne: ses, görüntü üretimi ve gömme modelleri listede gereksiz.
    liste.retain(|m| {
        let k = m.to_lowercase();
        !["embed", "whisper", "tts", "dall-e", "moderation", "audio", "image", "realtime", "transcribe"].iter().any(|s| k.contains(s))
    });
    liste.sort();
    liste.dedup();
    Ok(liste)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dusunce_suzulur() {
        let mut s = DusunceSuzgeci::default();
        let mut c = String::new();
        for p in ["Mer", "<thi", "nk>gizli ", "düşünce</th", "ink>haba", " dünya"] {
            c.push_str(&s.suz(p));
        }
        assert_eq!(c, "Merhaba dünya");
        let mut s = DusunceSuzgeci::default();
        assert_eq!(s.suz("a < b"), "a < b");
    }

    #[test]
    fn yerel_adresler() {
        assert!(yerel_adres_mi("http://localhost:11434"));
        assert!(yerel_adres_mi("http://192.168.1.10:8790/v1"));
        assert!(yerel_adres_mi("http://10.0.0.5"));
        assert!(yerel_adres_mi("http://yzsunucu.local:8790"));
        assert!(yerel_adres_mi("http://127.0.0.1:1234/v1"));
        assert!(!yerel_adres_mi("https://api.openai.com/v1"));
        assert!(!yerel_adres_mi("https://8.8.8.8/v1"));
    }

    #[test]
    fn hata_iletisi_okunur() {
        assert!(hata_iletisi(401, r#"{"error":{"message":"bad key"}}"#).contains("bad key"));
        assert!(hata_iletisi(500, r#"{"error":"model yok"}"#).contains("model yok"));
    }
}
