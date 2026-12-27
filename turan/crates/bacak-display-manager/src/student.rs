//! Öğrenci Modu girişi ve öğretmenin parolasız girişi (PIN / QR).
//!
//! * **Öğrenci Modu** (greeter'daki yeşil düğme): seçili öğretmen hesabının
//!   oturumu parola sorulmadan açılır ama bacak-compositor'a
//!   [`START_ENV`] verilir; bütün oturum öğrenci modundadır (yalnız izinli
//!   uygulamalar, `bwrap` korumalı alanında, öğretmen dosyaları görünmez).
//!   Çıkış oturumu kapatır, PIN istenmez.
//! * **PIN ile giriş:** hesabın kişisel PIN'i (Masaüstü Ayarları → Giriş
//!   PIN'i; özet `~/.config/bacak/giris-pin`) ve Uzak Yönetim'de filo için
//!   tanımlanıp her makineye dağıtılan öğretmen PIN'leri ([`TEACHER_STORE`],
//!   bir hesaba birden çok öğretmen). [`PinAuthenticator`] girilen PIN'i hepsine karşı dener;
//!   yanlış denemelerde bekleme artar ([`Lockout`], kullanıcı başına, daemon
//!   belleğinde). Her deneme [`PIN_LOG`]'a yazılır: kim (hangi öğretmenin
//!   PIN'i), ne zaman, sonuç — Uzak Yönetim paneli son kullanımı buradan okur.
//! * **QR ile giriş:** Bacak Onay'a kayıtlı kullanıcılar için `bacak-qr` PAM
//!   servisi (yalnız `pam_bacakonay`): greeter QR gösterir, telefon kodu
//!   gönderir, modül doğrular.

use bacak_dil::{tr, trf};
use bacak_common::config::Config;
use bacak_common::ipc::Secret;
use bacak_common::users::{PasswdProvider, User, UserProvider};
use bacak_pam::{AuthError, AuthResult, AuthedUser, Authenticator, Conversation, Prompt};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Oturuma geçirilen ortam değişkeni: compositor öğrenci modunda başlar.
pub const START_ENV: &str = "BACAK_OGRENCI_BASLAT";
/// Parola sormayan, oturumu logind'e kaydeden PAM servisi (öğrenci, PIN, QR
/// girişlerinde oturumu açar).
pub const SESSION_PAM_SERVICE: &str = "bacak-autologin";
/// Yalnız Bacak Onay kodunu (QR ile) soran PAM servisi.
#[cfg_attr(not(feature = "system-pam"), allow(dead_code))]
pub const QR_PAM_SERVICE: &str = "bacak-qr";
/// Bacak Onay kayıtları (`pam_bacakonay`).
const BACAKONAY_DIR: &str = "/var/lib/bacakonay";
/// Öğretmen PIN'leri (uzakyonetim-ajan yazar; root, 0600).
pub const TEACHER_STORE: &str = "/var/lib/bacak-giris/pinler.json";
/// PIN giriş günlüğü (JSON satırları; 1 MiB'de `.1`'e döner).
pub const PIN_LOG: &str = "/var/log/bacak-giris.log";
const PIN_LOG_MAX: u64 = 1024 * 1024;

// ───────────────────────── kullanıcılar ─────────────────────────

fn login_users() -> Vec<User> {
    PasswdProvider::default().login_capable_users().unwrap_or_default()
}

/// Öğrenci oturumunun açılacağı hesap: ayardaki `user`, yoksa greeter'da
/// seçili (giriş yapabilen) kullanıcı.
pub fn student_user(config: &Config, requested: &str) -> Option<String> {
    if !config.student_mode.enabled {
        return None;
    }
    let users = login_users();
    let want = config.student_mode.user.as_deref().unwrap_or(requested);
    users.iter().find(|u| u.name == want).map(|u| u.name.clone())
}

/// PIN'i olan kullanıcılar: kişisel PIN ya da öğretmen PIN'i (greeter bunlarda
/// parolayla giriş bağlantısını gizler).
pub fn pin_users() -> Vec<String> {
    let teachers = read_teacher_store(Path::new(TEACHER_STORE), 0);
    login_users()
        .into_iter()
        .filter(|u| load_pin(u).is_some() || teachers.iter().any(|t| t.kullanici == u.name))
        .map(|u| u.name)
        .collect()
}

/// Bacak Onay'a kayıtlı kullanıcılar (greeter "QR ile Giriş"i bunlara gösterir).
pub fn qr_users() -> Vec<String> {
    login_users()
        .into_iter()
        .filter(|u| std::fs::symlink_metadata(Path::new(BACAKONAY_DIR).join(&u.name)).is_ok_and(|m| m.is_file()))
        .map(|u| u.name)
        .collect()
}

// ───────────────────────── PIN ─────────────────────────

/// Compositor'ın yazdığı özet (`$XDG_CONFIG_HOME/bacak/giris-pin`, öntanımlı
/// `~/.config`). Biçim compositor'daki `PinRecord` ile aynı.
fn pin_path(home: &Path) -> PathBuf {
    home.join(".config/bacak/giris-pin")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRecord {
    rounds: u32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

fn digest(pin: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::new().chain_update(salt).chain_update(pin.as_bytes()).finalize().into();
    for _ in 1..rounds {
        h = Sha256::new().chain_update(h).chain_update(salt).finalize().into();
    }
    h
}

impl PinRecord {
    pub fn decode(s: &str) -> Option<Self> {
        let mut it = s.trim().split(':');
        if it.next()? != "v1" {
            return None;
        }
        // Üst sınır: kötü niyetli bir dosya daemon'u kilitlemesin.
        let rounds: u32 = it.next()?.parse().ok().filter(|r| (1..=10_000_000).contains(r))?;
        let salt = unhex(it.next()?)?;
        let hash = unhex(it.next()?)?;
        (it.next().is_none() && hash.len() == 32).then_some(Self { rounds, salt, hash })
    }

    /// Sabit sürede karşılaştırma.
    pub fn verify(&self, pin: &str) -> bool {
        let h = digest(pin, &self.salt, self.rounds);
        h.iter().zip(&self.hash).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
    }
}

/// PIN dosyası düzenli dosya, kullanıcıya ait, başkası yazamıyorsa okunur.
fn read_pin_file(path: &Path, uid: u32) -> Option<PinRecord> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.file_type().is_file() || meta.uid() != uid || meta.mode() & 0o022 != 0 || meta.len() > 512 {
        return None;
    }
    PinRecord::decode(&std::fs::read_to_string(path).ok()?)
}

fn load_pin(user: &User) -> Option<PinRecord> {
    read_pin_file(&pin_path(&user.home), user.uid)
}

/// Uzak Yönetim'den tanımlanan bir öğretmen PIN'i.
#[derive(Debug, Clone)]
pub struct TeacherPin {
    pub id: String,
    pub ad: String,
    pub kullanici: String,
    pub rec: PinRecord,
}

#[derive(serde::Deserialize)]
struct StoreFile {
    #[serde(default)]
    pinler: Vec<StoreEntry>,
}

#[derive(serde::Deserialize)]
struct StoreEntry {
    id: String,
    ad: String,
    kullanici: String,
    ozet: String,
}

/// Depo yalnız `owner`'a (root) ait, başkasının yazamadığı düzenli bir
/// dosyaysa okunur; bozuk girdiler atlanır.
fn read_teacher_store(path: &Path, owner: u32) -> Vec<TeacherPin> {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Vec::new() };
    if !meta.file_type().is_file() || meta.uid() != owner || meta.mode() & 0o022 != 0 || meta.len() > 1024 * 1024 {
        log::warn!("öğretmen PIN deposu yok sayıldı (sahip/izin/boyut): {}", path.display());
        return Vec::new();
    }
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(f) = serde_json::from_str::<StoreFile>(&text) else {
        log::warn!("öğretmen PIN deposu okunamadı: {}", path.display());
        return Vec::new();
    };
    f.pinler
        .into_iter()
        .filter_map(|e| {
            Some(TeacherPin { rec: PinRecord::decode(&e.ozet)?, id: e.id, ad: e.ad, kullanici: e.kullanici })
        })
        .collect()
}

/// Bir hesabın denenecek PIN'leri: önce filonun öğretmen PIN'leri, sonra
/// hesabın kişisel PIN'i (aynıysa giriş öğretmenin adıyla günlüğe yazılsın).
fn candidates(user: &User, store: &[TeacherPin]) -> Vec<TeacherPin> {
    let mut v: Vec<TeacherPin> = store.iter().filter(|t| t.kullanici == user.name).cloned().collect();
    v.extend(
        load_pin(user).map(|rec| TeacherPin { id: "kisisel".into(), ad: String::new(), kullanici: user.name.clone(), rec }),
    );
    v
}

/// PIN günlüğüne bir satır (root, 0640). Yazılamasa da giriş sürer.
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn append_log(path: &Path, user: &str, pin: Option<&TeacherPin>, result: &str) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let zaman = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let line = serde_json::json!({
        "zaman": zaman,
        "kullanici": user,
        "pin": pin.map(|p| p.id.as_str()).unwrap_or(""),
        "ad": pin.map(|p| p.ad.as_str()).unwrap_or(""),
        "sonuc": result,
    });
    let _g = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if std::fs::metadata(path).is_ok_and(|m| m.len() > PIN_LOG_MAX) {
        let _ = std::fs::rename(path, format!("{}.1", path.display()));
    }
    let r = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o640)
        .open(path)
        .and_then(|mut f| writeln!(f, "{line}"));
    if let Err(e) = r {
        log::warn!("PIN günlüğü yazılamadı ({}): {e}", path.display());
    }
}

/// Giriş PIN'inin en az hane sayısı (compositor'daki `PIN_MIN` ile aynı).
pub const PIN_MIN: usize = 6;

/// Yanlış PIN'de artan bekleme: 3 hatadan sonra 30 sn, her yeni hatada iki
/// katı, en çok 5 dk.
#[derive(Debug, Clone, Default)]
pub struct Lockout {
    pub fails: u32,
    pub until: Option<Instant>,
}

impl Lockout {
    pub const FREE_TRIES: u32 = 3;

    pub fn fail(&mut self, now: Instant) {
        self.fails += 1;
        if self.fails >= Self::FREE_TRIES {
            let k = (self.fails - Self::FREE_TRIES).min(4);
            let wait = Duration::from_secs(30 * (1 << k)).min(Duration::from_secs(300));
            self.until = Some(now + wait);
        }
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.until.and_then(|u| u.checked_duration_since(now)).filter(|d| !d.is_zero())
    }
}

/// Kullanıcı başına bekleme (daemon çalıştıkça; greeter yeniden açılsa da sürer).
static LOCKS: Mutex<Option<HashMap<String, Lockout>>> = Mutex::new(None);

fn with_lock<T>(user: &str, f: impl FnOnce(&mut Lockout) -> T) -> T {
    let mut g = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new).entry(user.to_string()).or_default())
}

/// Öğretmen PIN'iyle giriş: PAM yerine daemon doğrular; oturum
/// [`SESSION_PAM_SERVICE`] ile açılır.
pub struct PinAuthenticator;

impl Authenticator for PinAuthenticator {
    fn authenticate(&mut self, username: &str, conv: &mut dyn Conversation) -> AuthResult<AuthedUser> {
        let journal = Path::new(PIN_LOG);
        let now = Instant::now();
        if let Some(w) = with_lock(username, |l| l.remaining(now)) {
            append_log(journal, username, None, "kilitli");
            conv.handle(&Prompt::Error(trf("Çok fazla yanlış deneme. {} sn bekleyin.", &[&(w.as_secs() + 1)])))?;
            return Err(AuthError::AuthFailed);
        }
        let Some(user) = login_users().into_iter().find(|u| u.name == username) else {
            return Err(AuthError::AuthFailed);
        };
        let pins = candidates(&user, &read_teacher_store(Path::new(TEACHER_STORE), 0));
        if pins.is_empty() {
            conv.handle(&Prompt::Error(
                tr("Bu hesap için giriş PIN'i yok. Parolayla girip Masaüstü Ayarları → \"Giriş PIN'i Belirle\" ile belirleyin.")
                    .into(),
            ))?;
            return Err(AuthError::AuthFailed);
        };
        let answer: Secret = conv.handle(&Prompt::SecretInput("PIN".into()))?.ok_or(AuthError::NoAnswer)?;
        // En az 6 hane: eski kısa PIN'ler artık kabul edilmez (denenmez de).
        if answer.expose().chars().count() < PIN_MIN {
            append_log(journal, username, None, "yanlis");
            conv.handle(&Prompt::Error(trf(
                "PIN en az {} haneli olmalı. Parolayla girip Masaüstü Ayarları → \"Giriş PIN'ini Değiştir\" ile yenileyin.",
                &[&PIN_MIN],
            )))?;
            return Err(AuthError::AuthFailed);
        }
        if let Some(p) = pins.iter().find(|p| p.rec.verify(answer.expose())) {
            with_lock(username, |l| *l = Lockout::default());
            append_log(journal, username, Some(p), "basarili");
            if p.ad.is_empty() {
                log::info!("PIN ile giriş: '{username}' (kişisel PIN)");
            } else {
                log::info!("PIN ile giriş: '{username}', öğretmen \"{}\" ({})", p.ad, p.id);
            }
            Ok(AuthedUser { username: username.to_string() })
        } else {
            append_log(journal, username, None, "yanlis");
            let wait = with_lock(username, |l| {
                l.fail(Instant::now());
                l.remaining(Instant::now())
            });
            log::info!("PIN ile giriş başarısız: '{username}'");
            let msg = match wait {
                Some(w) => trf("Yanlış PIN. {} sn bekleyin.", &[&w.as_secs()]),
                None => tr("Yanlış PIN.").to_string(),
            };
            conv.handle(&Prompt::Error(msg))?;
            Err(AuthError::AuthFailed)
        }
    }

    fn open_session(&mut self) -> AuthResult<Vec<(String, String)>> {
        Ok(Vec::new())
    }

    fn close_session(&mut self) -> AuthResult<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    // compositor'daki `PinRecord::new("1234", [7; 16])` + 1000 tur ile aynı algoritma
    fn kayit(pin: &str, rounds: u32) -> String {
        let salt = [7u8; 16];
        let h = digest(pin, &salt, rounds);
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        format!("v1:{rounds}:{}:{}\n", hex(&salt), hex(&h))
    }

    #[test]
    fn pin_dogrulama() {
        let r = PinRecord::decode(&kayit("1234", 1000)).unwrap();
        assert!(r.verify("1234"));
        assert!(!r.verify("1235"));
        assert!(PinRecord::decode("v1:0:aa:bb").is_none());
        assert!(PinRecord::decode("bozuk").is_none());
    }

    #[test]
    fn pin_dosyasi_denetimi() {
        let dir = std::env::temp_dir().join(format!("bdm-pin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let uid = std::fs::metadata(&dir).unwrap().uid();
        let f = dir.join("giris-pin");
        assert!(read_pin_file(&f, uid).is_none(), "dosya yok");
        std::fs::write(&f, kayit("1234", 10)).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_pin_file(&f, uid).is_some());
        assert!(read_pin_file(&f, uid + 1).is_none(), "başka kullanıcının dosyası");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(read_pin_file(&f, uid).is_none(), "herkes yazabiliyor");
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        let l = dir.join("bag");
        std::os::unix::fs::symlink(&f, &l).unwrap();
        assert!(read_pin_file(&l, uid).is_none(), "sembolik bağ");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ogretmen_pinleri_ve_gunluk() {
        let dir = std::env::temp_dir().join(format!("bdm-ogr-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let uid = std::fs::metadata(&dir).unwrap().uid();
        let store = dir.join("pinler.json");
        let json = format!(
            r#"{{"surum":1,"pinler":[
                {{"id":"a1","ad":"Ayşe","kullanici":"ogretmen","ozet":"{}","olusturma":1,"degisiklik":1}},
                {{"id":"b2","ad":"Ali","kullanici":"ogretmen","ozet":"{}","olusturma":1,"degisiklik":1}},
                {{"id":"c3","ad":"Bozuk","kullanici":"ogretmen","ozet":"v9:x","olusturma":1,"degisiklik":1}},
                {{"id":"d4","ad":"Can","kullanici":"baska","ozet":"{}","olusturma":1,"degisiklik":1}}]}}"#,
            kayit("135790", 10).trim(),
            kayit("246802", 10).trim(),
            kayit("135790", 10).trim()
        );
        std::fs::write(&store, json).unwrap();
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o600)).unwrap();
        let t = read_teacher_store(&store, uid);
        assert_eq!(t.len(), 3, "bozuk özet atlanır");
        assert!(read_teacher_store(&store, uid + 1).is_empty(), "sahibi root değil");
        std::fs::set_permissions(&store, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(read_teacher_store(&store, uid).is_empty(), "herkes yazabiliyor");

        let user = User { name: "ogretmen".into(), uid, gid: uid, full_name: None, home: dir.join("ev"), shell: "/bin/bash".into() };
        let c = candidates(&user, &t);
        assert_eq!(c.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["a1", "b2"]);
        assert_eq!(c.iter().find(|p| p.rec.verify("246802")).map(|p| p.ad.as_str()), Some("Ali"));

        let log = dir.join("giris.log");
        append_log(&log, "ogretmen", Some(&c[1]), "basarili");
        append_log(&log, "ogretmen", None, "yanlis");
        let lines: Vec<serde_json::Value> =
            std::fs::read_to_string(&log).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines[0]["ad"], "Ali");
        assert_eq!(lines[0]["pin"], "b2");
        assert_eq!(lines[1]["sonuc"], "yanlis");
        assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o640);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bekleme_artar() {
        let t = Instant::now();
        let mut l = Lockout::default();
        l.fail(t);
        l.fail(t);
        assert_eq!(l.remaining(t), None, "ilk iki hata serbest");
        l.fail(t);
        assert_eq!(l.remaining(t), Some(Duration::from_secs(30)));
        l.fail(t);
        assert_eq!(l.remaining(t), Some(Duration::from_secs(60)));
        for _ in 0..10 {
            l.fail(t);
        }
        assert_eq!(l.remaining(t), Some(Duration::from_secs(300)), "en çok 5 dk");
    }
}
