//! Öğrenci Modu: tahtayı teneffüste / grup çalışmasında öğrencilere bırakırken
//! öğretmen verisini koruyan kısıtlı oturum. Turan giriş ekranındaki
//! "Öğrenci Modu" düğmesiyle parolasız açılır, çıkış oturumu kapatır.
//!
//! İki katman:
//!
//! 1. **Süreç yalıtımı (OS).** Öğrenci modunda açılan her uygulama
//!    [`bwrap_argv`] ile `bwrap` (bubblewrap) içinde başlar: kök dosya sistemi
//!    salt okunur, `/home`, `/root`, `/media`, `/mnt`, `/tmp` ve `/run` boş
//!    tmpfs'tir. Böylece öğretmenin ev dizini, takılı diskler ve sistem D-Bus'ı
//!    (ağ ayarı, paket kurma, kapatma, polkit) görünmez. Uygulamaya yalnız
//!    Wayland ve ses (PipeWire/Pulse) soketleri verilir; oturum D-Bus'ı ve
//!    compositor IPC soketi verilmez. HOME tmpfs'teki `/home/ogrenci`'dir,
//!    oturum kapanınca içindekilerle birlikte yok olur. Tek yazılabilir kalıcı
//!    yer paylaşılan ders klasörüdür (`~/Ders`, içeride `~/Ders`).
//! 2. **Compositor denetimi (Wayland).** Yeni bir pencere açılınca istemci
//!    PID'si [`in_sandbox`] ile korumalı bir başlatmanın soyunda mı,
//!    `/proc/<pid>/exe` izinli mi bakılır (bkz. `BacakState::student_verdict`).
//!    Korumalı alan dışındaki süreçlerin pencereleri mühürlenir (çizilmez,
//!    odak almaz), korumalı alanda izinsiz bir programın penceresi ise
//!    süreciyle birlikte kapatılır.
//!
//! Öğretmenin Turan giriş PIN'i de burada saklanır ([`PinRecord`],
//! [`pin_path`]); öğretmen oturumunda belirlenir, Turan doğrular.
//!
//! Bu modül saf mantıktır (dosya ayrıştırma, PIN özeti, bwrap komut satırı,
//! /proc okuma); durum ve arayüz `state.rs` + `plugins/student.rs`'tedir.

use std::collections::HashSet;
use std::path::{Path, PathBuf};


use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Merkezî politika dosyası (paketle gelir, yönetici düzenler).
/// bacak-display-manager'ın parolasız öğrenci girişinde oturuma koyduğu
/// değişken: compositor öğrenci modunda başlar.
pub const START_ENV: &str = "BACAK_OGRENCI_BASLAT";

pub const POLICY_PATH: &str = "/etc/bacakos/student-policy.toml";

/// Korumalı alandaki ev dizini (tmpfs).
pub const SANDBOX_HOME: &str = "/home/ogrenci";

/// PIN uzunluğu sınırları.
pub const PIN_MIN: usize = 6;
pub const PIN_MAX: usize = 8;

/// PIN özetinin yineleme sayısı.
const PIN_ROUNDS: u32 = 100_000;

// ───────────────────────── politika ─────────────────────────

fn default_apps() -> Vec<String> {
    [
        // eğitim oyunları
        "cto",
        "lyd",
        "pdo",
        "alansavunmasi",
        "pizza",
        "uzaygemisi",
        "terazibuyucu",
        "topla",
        // çizim tahtası, belge görüntüleyici, tarayıcı
        "tahta",
        "bacak-belge",
        "tr.org.anadolupanteri.Ruzgar",
        // hesap makineleri (hangisi kuruluysa)
        "org.gnome.Calculator",
        "gnome-calculator",
        "galculator",
        "org.kde.kcalc",
        "qalculate-gtk",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

fn default_shared() -> String {
    "~/Ders".to_string()
}

fn yes() -> bool {
    true
}

fn default_wifi() -> Vec<String> {
    vec!["FATIH".to_string()]
}

/// Ağ adlarını karşılaştırmak için: boşluk kırpılır, büyük/küçük harf ve
/// Türkçe İ/ı/I/i farkı yok sayılır ("FATİH" = "Fatih" = "fatıh").
fn fold_ssid(s: &str) -> String {
    s.trim()
        .chars()
        .flat_map(|c| match c {
            'İ' | 'I' | 'ı' => vec!['i'],
            c => c.to_lowercase().collect(),
        })
        .collect()
}

/// `/etc/bacakos/student-policy.toml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    /// İzin verilen uygulamaların `.desktop` kimlikleri. Rıhtım ve uygulama
    /// menüsü öğrenci modunda yalnız bunları (kurulu olanları) gösterir.
    #[serde(default = "default_apps")]
    pub apps: Vec<String>,
    /// İzinli uygulamaların pencere açabilen yardımcı programları (tam yol).
    /// İzinli uygulamaların kendi programları ayrıca yazılmaz.
    #[serde(default)]
    pub extra_executables: Vec<PathBuf>,
    /// Öğrencinin yazabildiği paylaşılan klasör (`~` öğretmenin ev dizini).
    /// Boş dize: paylaşılan klasör yok.
    #[serde(default = "default_shared")]
    pub shared_folder: String,
    /// Öğrenci uygulamalarının internet erişimi.
    #[serde(default = "yes")]
    pub network: bool,
    /// Öğrenci modunda bağlanılabilen kablosuz ağların adları (SSID, tam ad;
    /// büyük/küçük harf ve İ/ı farkı gözetilmez). Başka bir ağa bağlıysa
    /// koparılır, kayıtlı bir izinli ağ görünüyorsa ona bağlanılır. Boş liste:
    /// kısıt yok. Kablolu bağlantıya dokunulmaz.
    #[serde(default = "default_wifi")]
    pub wifi_networks: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            apps: default_apps(),
            extra_executables: Vec::new(),
            shared_folder: default_shared(),
            network: true,
            wifi_networks: default_wifi(),
        }
    }
}

impl Policy {
    pub fn parse(text: &str) -> Result<Self, String> {
        toml::from_str(text).map_err(|e| e.to_string())
    }

    /// Dosyayı okur; yoksa ya da bozuksa varsayılan (bozuksa uyarıyla).
    /// `$BACAK_OGRENCI_POLITIKA` deneme için başka bir dosya gösterebilir.
    pub fn load() -> Self {
        let path = std::env::var_os("BACAK_OGRENCI_POLITIKA").map(PathBuf::from).unwrap_or_else(|| POLICY_PATH.into());
        match std::fs::read_to_string(&path) {
            Ok(t) => Self::parse(&t).unwrap_or_else(|e| {
                tracing::warn!(path = %path.display(), error = %e, "öğrenci politikası okunamadı; varsayılan kullanılıyor");
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn allows_app(&self, app_id: &str) -> bool {
        self.apps.iter().any(|a| a == app_id)
    }

    /// `ssid` adlı kablosuz ağa öğrenci modunda bağlanılabilir mi?
    pub fn allows_wifi(&self, ssid: &str) -> bool {
        let ssid = fold_ssid(ssid);
        self.wifi_networks.is_empty() || self.wifi_networks.iter().any(|w| fold_ssid(w) == ssid)
    }

    /// Paylaşılan klasörün gerçek yolu (`~` → `home`).
    pub fn shared_path(&self, home: &Path) -> Option<PathBuf> {
        let s = self.shared_folder.trim();
        if s.is_empty() {
            return None;
        }
        Some(match s.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None if s == "~" => home.to_path_buf(),
            None => PathBuf::from(s),
        })
    }
}

/// Öğrenci oturumunun kablosuz bağlantıyı kopardığını gösteren işaret
/// (öğretmenin ev dizininde). Varsa Çıkış'ta ya da (oturum çöktüyse) bir
/// sonraki öğretmen oturumunda bağlantı NetworkManager'a geri bırakılır.
pub fn wifi_marker_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/state/bacak/ogrenci-wifi"))
}

// ───────────────────────── PIN ─────────────────────────

pub fn valid_pin(pin: &str) -> bool {
    (PIN_MIN..=PIN_MAX).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

fn digest(pin: &str, salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut h: [u8; 32] = Sha256::new().chain_update(salt).chain_update(pin.as_bytes()).finalize().into();
    for _ in 1..rounds {
        h = Sha256::new().chain_update(h).chain_update(salt).finalize().into();
    }
    h
}

/// Saklanan PIN: `v1:<tur>:<tuz>:<özet>` (onaltılık). Dosyada düz PIN durmaz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinRecord {
    rounds: u32,
    salt: Vec<u8>,
    hash: Vec<u8>,
}

impl PinRecord {
    pub fn new(pin: &str, salt: [u8; 16]) -> Self {
        Self { rounds: PIN_ROUNDS, salt: salt.to_vec(), hash: digest(pin, &salt, PIN_ROUNDS).to_vec() }
    }

    pub fn encode(&self) -> String {
        format!("v1:{}:{}:{}\n", self.rounds, hex(&self.salt), hex(&self.hash))
    }

    pub fn decode(s: &str) -> Option<Self> {
        let mut it = s.trim().split(':');
        if it.next()? != "v1" {
            return None;
        }
        let rounds: u32 = it.next()?.parse().ok().filter(|r| *r >= 1)?;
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

/// 16 bayt rastgele tuz.
pub fn random_salt() -> [u8; 16] {
    use std::io::Read;
    let mut s = [0u8; 16];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut s)).is_err() {
        // /dev/urandom yoksa zamandan türet (tuzun gizli olması gerekmez)
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        s = Sha256::digest(format!("{t:?}{}", std::process::id())).as_slice()[..16].try_into().unwrap();
    }
    s
}

// ───────────────────────── dosya yolları ─────────────────────────

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

/// Öğretmenin Turan giriş PIN'i: `~/.config/bacak/giris-pin` (0600). Turan
/// (bacak-display-manager) aynı dosyayı aynı biçimle doğrular.
pub fn pin_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("bacak").join("giris-pin")
}

fn language_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("bacak").join("dil")
}

pub fn load_pin() -> Option<PinRecord> {
    PinRecord::decode(&std::fs::read_to_string(pin_path()).ok()?)
}

pub fn save_pin(rec: &PinRecord) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let p = pin_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("yeni");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.write_all(rec.encode().as_bytes())?;
    f.sync_all()?;
    std::fs::rename(tmp, p)
}

/// Korumalı alanın kurulduğu ortam.
#[derive(Debug, Clone)]
pub struct SandboxEnv {
    pub runtime_dir: PathBuf,
    pub wayland_display: String,
    /// Paylaşılan ders klasörü (öğretmen tarafındaki gerçek yol).
    pub shared: Option<PathBuf>,
    /// `/run` altındaki ad çözümleme dosyaları (ör. systemd-resolved'ın
    /// stub-resolv.conf'u): `/run` gizlenince DNS bozulmasın diye.
    pub run_keep: Vec<PathBuf>,
    /// Öğretmenin seçtiği uygulama dili (`~/.config/bacak/dil`).
    pub language: PathBuf,
    pub network: bool,
}

impl SandboxEnv {
    /// Compositor sürecinin ortamından.
    pub fn from_env(policy: &Policy) -> Option<Self> {
        let runtime_dir = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?);
        let wayland_display = std::env::var("WAYLAND_DISPLAY").ok()?;
        let shared = policy.shared_path(&home());
        if let Some(s) = &shared {
            let _ = std::fs::create_dir_all(s);
        }
        let mut run_keep = Vec::new();
        for f in ["/etc/resolv.conf"] {
            if let Ok(real) = std::fs::canonicalize(f) {
                if real.starts_with("/run") {
                    run_keep.push(real);
                }
            }
        }
        Some(Self { runtime_dir, wayland_display, shared: shared.filter(|s| s.is_dir()), run_keep, language: language_path(), network: policy.network })
    }
}

/// `app` komutunu korumalı alanda çalıştıran `bwrap` komut satırı.
pub fn bwrap_argv(app: &[String], env: &SandboxEnv) -> Vec<String> {
    let rt = env.runtime_dir.to_string_lossy().to_string();
    let mut a: Vec<String> = Vec::new();
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|s| s.to_string()));
    push(&["bwrap", "--die-with-parent", "--new-session"]);
    push(&["--unshare-pid", "--unshare-ipc", "--unshare-uts", "--unshare-cgroup-try"]);
    if !env.network {
        push(&["--unshare-net"]);
    }
    // salt okunur kök; aygıtlar (GPU, giriş) ve kendi /proc'u
    push(&["--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--proc", "/proc"]);
    // öğretmen verisi, takılı diskler, geçici dosyalar, sistem D-Bus'ı gizli
    for d in ["/home", "/root", "/media", "/mnt", "/tmp", "/var/tmp", "/run"] {
        push(&["--tmpfs", d]);
    }
    for k in &env.run_keep {
        let k = k.to_string_lossy().to_string();
        push(&["--ro-bind-try", &k, &k]);
    }
    // yalnız Wayland ve ses soketleri
    push(&["--perms", "0700", "--dir", &rt]);
    let wl = format!("{rt}/{}", env.wayland_display);
    push(&["--bind", &wl, &wl]);
    for s in ["pipewire-0", "pulse"] {
        let p = format!("{rt}/{s}");
        push(&["--bind-try", &p, &p]);
    }
    // geçici ev dizini + paylaşılan ders klasörü
    push(&["--dir", SANDBOX_HOME]);
    if let Some(s) = &env.shared {
        let inside = format!("{SANDBOX_HOME}/Ders");
        push(&["--bind", &s.to_string_lossy(), &inside]);
    }
    // dil ayarı: yalnız bu dosya, salt okunur (yoksa sistem dili)
    push(&["--ro-bind-try", &env.language.to_string_lossy(), &format!("{SANDBOX_HOME}/.config/bacak/dil")]);
    push(&["--chdir", SANDBOX_HOME]);
    push(&["--setenv", "HOME", SANDBOX_HOME, "--setenv", "XDG_RUNTIME_DIR", &rt]);
    push(&["--setenv", "WAYLAND_DISPLAY", &env.wayland_display]);
    for (k, v) in [
        ("XDG_CONFIG_HOME", ".config"),
        ("XDG_CACHE_HOME", ".cache"),
        ("XDG_DATA_HOME", ".local/share"),
        ("XDG_STATE_HOME", ".local/state"),
    ] {
        push(&["--setenv", k, &format!("{SANDBOX_HOME}/{v}")]);
    }
    push(&["--setenv", "BACAK_OGRENCI", "1"]);
    for k in ["DBUS_SESSION_BUS_ADDRESS", "BACAK_IPC", "DISPLAY", "XAUTHORITY", "SSH_AUTH_SOCK"] {
        push(&["--unsetenv", k]);
    }
    push(&["--"]);
    a.extend(app.iter().cloned());
    a
}

// ───────────────────────── /proc ─────────────────────────

/// `/proc/<pid>/stat` satırından üst süreç (komut adı parantez içinde boşluk
/// içerebilir: son `)`'den sonrası ayrıştırılır).
pub fn parse_ppid(stat: &str) -> Option<u32> {
    let rest = &stat[stat.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

fn ppid_of(pid: u32) -> Option<u32> {
    parse_ppid(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
}

/// `pid` korumalı bir başlatmanın (kökleri `roots`: başlatılan `bwrap`
/// süreçleri) kendisi ya da soyundan mı?
pub fn in_sandbox(pid: u32, roots: &HashSet<u32>) -> bool {
    // Kök gerçekten hâlâ bir bwrap mı? (ölmüş kökün PID'i başka bir sürece
    // geçmiş olabilir.)
    let live: HashSet<u32> = roots
        .iter()
        .copied()
        .filter(|r| std::fs::read_to_string(format!("/proc/{r}/comm")).is_ok_and(|c| c.trim() == "bwrap"))
        .collect();
    in_sandbox_with(pid, &live, ppid_of)
}

pub fn in_sandbox_with(pid: u32, roots: &HashSet<u32>, ppid: impl Fn(u32) -> Option<u32>) -> bool {
    let mut p = pid;
    for _ in 0..64 {
        if roots.contains(&p) {
            return true;
        }
        match ppid(p) {
            Some(q) if q > 1 && q != p => p = q,
            _ => return false,
        }
    }
    false
}

pub fn exe_of(pid: u32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// Komut adını `PATH`'te bulup gerçek yola çevirir.
pub fn resolve_program(prog: &str) -> Option<PathBuf> {
    let p = Path::new(prog);
    let found = if p.is_absolute() {
        Some(p.to_path_buf())
    } else {
        std::env::var_os("PATH")
            .map(|path| std::env::split_paths(&path).map(|d| d.join(prog)).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .find(|c| c.is_file())
    }?;
    std::fs::canonicalize(found).ok()
}

/// Kökler artık yaşamıyorsa listeden düşer.
pub fn prune_dead(roots: &mut HashSet<u32>) {
    roots.retain(|p| Path::new(&format!("/proc/{p}")).exists());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yalniz_izinli_kablosuz_ag() {
        let d = Policy::default();
        for ok in ["FATIH", "FATİH", "fatih", "Fatih", " fatıh "] {
            assert!(d.allows_wifi(ok), "{ok}");
        }
        for no in ["Samm", "Fatih'in iPhone'u", "FATIH-misafir", "MEB", ""] {
            assert!(!d.allows_wifi(no), "{no}");
        }
        let p = Policy::parse(r#"wifi_networks = ["MEB_FATIH", "eduroam"]"#).unwrap();
        assert!(p.allows_wifi("meb_fatih") && p.allows_wifi("EDUROAM") && !p.allows_wifi("FATIH"));
        let serbest = Policy::parse("wifi_networks = []").unwrap();
        assert!(serbest.allows_wifi("Samm"), "boş liste: kısıt yok");
    }

    #[test]
    fn politika_varsayilan_ve_dosya() {
        let d = Policy::default();
        assert!(d.allows_app("tahta") && d.allows_app("uzaygemisi") && d.allows_app("tr.org.anadolupanteri.Ruzgar"));
        assert!(!d.allows_app("altay") && !d.allows_app("kume"));
        assert_eq!(Policy::parse("").unwrap(), d, "boş dosya = varsayılan");
        let p = Policy::parse(
            r#"
            apps = ["tahta", "cto"]
            extra_executables = ["/usr/libexec/yardimci"]
            shared_folder = ""
            network = false
            "#,
        )
        .unwrap();
        assert_eq!(p.apps, ["tahta", "cto"]);
        assert!(!p.network);
        assert_eq!(p.shared_path(Path::new("/home/os2")), None);
        assert!(Policy::parse("bilinmeyen = 1").is_err(), "yazım hatası sessizce yutulmaz");
        assert_eq!(d.shared_path(Path::new("/home/os2")), Some(PathBuf::from("/home/os2/Ders")));
        let abs = Policy { shared_folder: "/srv/ders".into(), ..Policy::default() };
        assert_eq!(abs.shared_path(Path::new("/home/os2")), Some(PathBuf::from("/srv/ders")));
    }

    #[test]
    fn paketteki_politika_varsayilanla_ayni() {
        let t = include_str!("../../../packaging/student-policy.toml");
        assert_eq!(Policy::parse(t).unwrap(), Policy::default());
    }

    #[test]
    fn pin_ozeti() {
        assert!(valid_pin("123456") && valid_pin("12345678"));
        assert!(!valid_pin("1234") && !valid_pin("12345") && !valid_pin("123456789") && !valid_pin("12a456"));
        let r = PinRecord::new("2468", [7; 16]);
        assert!(r.verify("2468"));
        assert!(!r.verify("2469") && !r.verify(""));
        let enc = r.encode();
        assert!(!enc.contains("2468"), "düz PIN saklanmaz");
        assert_eq!(PinRecord::decode(&enc), Some(r.clone()));
        assert!(PinRecord::decode(&enc).unwrap().verify("2468"));
        assert_ne!(PinRecord::new("2468", [8; 16]).encode(), enc, "tuz farklı özet");
        for bad in ["", "v2:1:00:00", "v1:0:00:", "v1:10:zz:00", "v1:10:00:0011"] {
            assert_eq!(PinRecord::decode(bad), None, "{bad}");
        }
    }

    fn env() -> SandboxEnv {
        SandboxEnv {
            runtime_dir: "/run/user/1000".into(),
            wayland_display: "wayland-bacak-0".into(),
            shared: Some("/home/os2/Ders".into()),
            run_keep: vec!["/run/systemd/resolve/stub-resolv.conf".into()],
            language: "/home/os2/.config/bacak/dil".into(),
            network: true,
        }
    }

    fn pair(a: &[String], flag: &str, x: &str) -> bool {
        a.windows(2).any(|w| w[0] == flag && w[1] == x)
    }

    #[test]
    fn bwrap_komut_satiri() {
        let a = bwrap_argv(&["tahta".into(), "dosya.pdf".into()], &env());
        assert_eq!(a[0], "bwrap");
        let sep = a.iter().position(|s| s == "--").unwrap();
        assert_eq!(&a[sep + 1..], ["tahta", "dosya.pdf"]);
        for d in ["/home", "/media", "/run", "/tmp", "/root", "/mnt"] {
            assert!(pair(&a, "--tmpfs", d), "{d} gizli değil");
        }
        // ro kök, tmpfs'ten önce
        let ro = a.iter().position(|s| s == "--ro-bind").unwrap();
        let home = a.windows(2).position(|w| w[0] == "--tmpfs" && w[1] == "/home").unwrap();
        assert!(ro < home);
        // ders klasörü tmpfs /home'dan sonra bağlanır
        let ders = a.iter().position(|s| s == "/home/ogrenci/Ders").unwrap();
        assert!(ders > home && a[ders - 1] == "/home/os2/Ders");
        assert!(pair(&a, "--bind", "/run/user/1000/wayland-bacak-0"));
        assert!(pair(&a, "--unsetenv", "DBUS_SESSION_BUS_ADDRESS") && pair(&a, "--unsetenv", "BACAK_IPC"));
        assert!(pair(&a, "--setenv", "HOME") && a.contains(&SANDBOX_HOME.to_string()));
        assert!(pair(&a, "--ro-bind-try", "/run/systemd/resolve/stub-resolv.conf"));
        let dil = a.iter().position(|s| s == "/home/ogrenci/.config/bacak/dil").unwrap();
        assert!(dil > home && a[dil - 1] == "/home/os2/.config/bacak/dil" && a[dil - 2] == "--ro-bind-try");
        assert!(!a.contains(&"--unshare-net".to_string()));
        let off = bwrap_argv(&["cto".into()], &SandboxEnv { network: false, shared: None, ..env() });
        assert!(off.contains(&"--unshare-net".to_string()));
        assert!(!off.iter().any(|s| s.ends_with("/Ders")));
        // öğretmenin ev dizini hiçbir yerde açık bağlanmaz (ders klasörü dışında)
        assert!(!a.iter().any(|s| s == "/home/os2"));
    }

    #[test]
    fn surec_soyu() {
        assert_eq!(parse_ppid("123 (a b) c) S 45 1 1"), Some(45));
        assert_eq!(parse_ppid("9 (cto) R 8 9 9 0"), Some(8));
        assert_eq!(parse_ppid("bozuk"), None);
        // 1 ← 50 (compositor) ← 100 (bwrap) ← 101 ← 102 (uygulama); 200 öğretmen
        let parent = |p: u32| match p {
            102 => Some(101),
            101 => Some(100),
            100 => Some(50),
            200 => Some(50),
            50 => Some(1),
            _ => None,
        };
        let roots: HashSet<u32> = [100].into();
        assert!(in_sandbox_with(102, &roots, parent));
        assert!(in_sandbox_with(100, &roots, parent));
        assert!(!in_sandbox_with(200, &roots, parent));
        assert!(!in_sandbox_with(50, &roots, parent));
        assert!(!in_sandbox_with(102, &HashSet::new(), parent));
        // döngü güvenli
        assert!(!in_sandbox_with(7, &roots, |_| Some(7)));
    }
}
