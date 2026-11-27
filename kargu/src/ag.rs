//! Ağ algılayıcısı (periyodik, varsayılan 2 sn):
//!
//! * yeni dinleyen port (süreç + port taban dışı),
//! * bilinmeyen sürecin yeni dış bağlantısı / olağan dışı porta bağlantı,
//! * ters kabuk: kabuk/yorumlayıcının 0/1/2 fd'si TCP soketine bağlı,
//! * DNS atlatma: resolv.conf dışı sunucuya 53/853 sorgusu,
//! * giden trafik sıçraması (`/proc/net/dev`, üstel ortalama).
//!
//! Taban: ilk taramada görülenler sessizce kabul edilir (açılışta zaten
//! çalışan servisler alarm üretmez). Sonrasında her yeni (süreç, port) bir
//! kez bildirilir; kalıcı izin `izinler.conf` ile verilir.
//!
//! Varsayım: ASN/ülke bilgisi için çevrimdışı veri tabanı yok; "olağan dışı
//! hedef" genel internet + olağan dışı port + daha önce dışarı çıkmamış
//! süreç işaretleriyle anlatılır. DNS tüneli için paket yakalama yapılmaz.

use crate::izin::Izinler;
use crate::olay::{Olay, Tur};
use crate::portlar::{self, PortKaydi};
use crate::proc::{self, Surec};
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::mpsc::Sender;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

const OLAGAN_PORTLAR: &[u16] = &[
    53, 80, 443, 853, 123, 22, 993, 995, 465, 587, 143, 110, 5222, 5228, 8080, 8443, 3478, 19302, 1194,
    51820, 9418, 11371, 21, 990, 445, 139, 2049, 3389, 5900, 3100, 8790,
];
const COZUMLEYICILER: &[&str] =
    &["systemd-resolved", "dnsmasq", "NetworkManager", "unbound", "named", "avahi-daemon", "nscd", "kargud"];

pub struct AgIzleyici {
    gonder: Sender<Olay>,
    izinler: Arc<RwLock<Izinler>>,
    aralik: Duration,
    trafik_esik: f64,
    trafik_kat: f64,
    ilk: bool,
    dinleyen_taban: HashSet<(String, u16, String)>,
    disa_cikan: HashSet<String>,
    goruldu_baglanti: HashSet<(String, u16)>,
    ters_kabuk_bildirilen: HashSet<(i32, u64)>,
    trafik: Option<(Instant, u64)>,
    ortalama: f64,
}

impl AgIzleyici {
    pub fn yeni(a: &crate::ayar::Ayar, gonder: Sender<Olay>, izinler: Arc<RwLock<Izinler>>) -> Self {
        AgIzleyici {
            gonder,
            izinler,
            aralik: Duration::from_millis(a.ag_aralik_ms),
            trafik_esik: a.trafik_esik_bps as f64,
            trafik_kat: a.trafik_kat,
            ilk: true,
            dinleyen_taban: HashSet::new(),
            disa_cikan: HashSet::new(),
            goruldu_baglanti: HashSet::new(),
            ters_kabuk_bildirilen: HashSet::new(),
            trafik: None,
            ortalama: 0.0,
        }
    }

    pub fn calis(mut self) {
        loop {
            self.tur();
            std::thread::sleep(self.aralik);
        }
    }

    fn yolla(&self, o: Olay) {
        let _ = self.gonder.send(o);
    }

    pub fn tur(&mut self) {
        let tablo = portlar::tablo();
        let izin = self.izinler.read().map(|i| i.clone()).unwrap_or_default();
        let cozumleyiciler = resolv_sunuculari();
        let mut canli_pidler = HashSet::new();
        // Yerel ucu dinleyen bir portta olan bağlantı GELEN bağlantıdır
        // (ör. takip-server:8080'e bağlanan istemci), dış bağlantı sayılmaz.
        let dinlenen: HashSet<(&'static str, u16)> =
            tablo.iter().filter(|k| k.soket.dinliyor_mu()).map(|k| (k.soket.proto.aile(), k.soket.yerel.port())).collect();
        for k in &tablo {
            if let Some(s) = &k.surec {
                canli_pidler.insert(s.pid);
            }
            if k.soket.dinliyor_mu() {
                self.dinleyen(k, &izin);
            } else if k.soket.bagli_mi() {
                let gelen = dinlenen.contains(&(k.soket.proto.aile(), k.soket.yerel.port()));
                self.bagli(k, &izin, &cozumleyiciler, gelen);
            }
        }
        self.ters_kabuk_bildirilen.retain(|(p, _)| canli_pidler.contains(p));
        self.trafik_kontrol();
        self.ilk = false;
    }

    fn dinleyen(&mut self, k: &PortKaydi, izin: &Izinler) {
        let s = &k.soket;
        let yol = k.surec.as_ref().map(|p| p.yol.clone()).unwrap_or_default();
        let anahtar = (s.proto.aile().to_string(), s.yerel.port(), yol.clone());
        if !self.dinleyen_taban.insert(anahtar) || self.ilk {
            return;
        }
        // Yalnız loopback'te dinleyen kısa ömürlü portlar (IDE, tarayıcı
        // hata ayıklayıcısı) gürültüdür: yüksek port + loopback = atla.
        if s.yerel.ip().is_loopback() && s.yerel.port() >= 32768 {
            return;
        }
        // Bağlanmamış UDP soketi geçici (ephemeral) aralıktaysa istemcidir
        // (QUIC, WebRTC, DNS istemcisi), dinleyen servis değil.
        if !s.proto.tcp_mi() && s.yerel.port() >= gecici_port_baslangici() {
            return;
        }
        let mut o = Olay::yeni(
            Tur::YeniDinleyenPort,
            format!("{} {}:{}", yol, s.proto.aile(), s.yerel.port()),
            format!("{} {} portunu dinlemeye açtı", ad(&k.surec), s.yerel),
            json!({
                "yerel": s.yerel.to_string(), "port": s.yerel.port(), "aile": s.proto.aile(),
                "surec": k.surec.as_ref().map(Surec::json),
                "agac": k.surec.as_ref().map(|p| proc::agac_json(&proc::atalar(p.pid, 6))),
            }),
        );
        if portlar::tum_arayuzler_mi(&s.yerel.ip()) {
            o = o.isaret("tum_arayuzler");
        }
        o = surec_isaretleri(o, k.surec.as_ref());
        // Yolu doğrulanamayan süreç (ad alanında başka dosya bağlanmış) izin listesinden yararlanmaz.
        let taklit = k.surec.as_ref().is_some_and(|p| p.kimlik_uyusmaz);
        if !taklit && izin.port_izinli(s.proto.aile(), s.yerel.port(), &yol) {
            o = o.isaret("izinli");
        }
        self.yolla(o);
    }

    fn bagli(&mut self, k: &PortKaydi, izin: &Izinler, cozumleyiciler: &[IpAddr], gelen: bool) {
        let s = &k.soket;
        let uzak = s.uzak.ip();
        if uzak.is_loopback() || uzak.is_unspecified() {
            return;
        }
        let Some(p) = &k.surec else { return };
        let yol = p.yol.clone();

        // Ters kabuk: kabuk/yorumlayıcı + std fd'lerden biri bu soket.
        if s.proto.tcp_mi() && (proc::kabuk_mu(&p.ad) || proc::yorumlayici_mi(&p.ad) || p.ad == "nc" || p.ad == "ncat" || p.ad == "socat") {
            let std_soket = (0..3).any(|fd| {
                proc::fd_hedefi(p.pid, fd).and_then(|h| proc::soket_inode(&h)) == Some(s.inode)
            });
            if std_soket && self.ters_kabuk_bildirilen.insert((p.pid, s.inode)) {
                let mut o = Olay::yeni(
                    Tur::TersKabuk,
                    format!("{yol} {}", s.uzak),
                    format!("{} girdi/çıktısı {} adresine bağlı", p.ad, s.uzak),
                    json!({
                        "uzak": s.uzak.to_string(), "yerel": s.yerel.to_string(),
                        "surec": p.json(), "agac": proc::agac_json(&proc::atalar(p.pid, 6)),
                    }),
                )
                .isaret("kabuk_soket");
                if portlar::genel_mi(&uzak) {
                    o = o.isaret("genel_internet");
                }
                o = surec_isaretleri(o, Some(p));
                self.yolla(o);
            }
        }

        if gelen {
            return;
        }

        // DNS atlatma.
        let uport = s.uzak.port();
        if (uport == 53 || uport == 853)
            && !COZUMLEYICILER.contains(&p.ad.as_str())
            && !cozumleyiciler.contains(&uzak)
            && !proc::tarayici_mi(&p.ad)
            && self.goruldu_baglanti.insert((format!("dns {yol} {uzak}"), uport))
            && !self.ilk
        {
            let mut o = Olay::yeni(
                Tur::DnsAtlatma,
                format!("{yol} {uzak}"),
                format!("{} doğrudan {} DNS sunucusuna soruyor", p.ad, s.uzak),
                json!({"uzak": s.uzak.to_string(), "surec": p.json(), "sistem_cozumleyicileri": cozumleyiciler.iter().map(|i| i.to_string()).collect::<Vec<_>>()}),
            )
            .isaret("dns_atlatma");
            o = surec_isaretleri(o, Some(p));
            if izin.surec_izinli(p.izin_yolu()) {
                o = o.isaret("izinli");
            }
            self.yolla(o);
        }

        // Yeni dış bağlantı.
        let ilk_kez_surec = self.disa_cikan.insert(yol.clone());
        let yeni_port = self.goruldu_baglanti.insert((yol.clone(), uport));
        if self.ilk || !yeni_port {
            return;
        }
        let olagan = OLAGAN_PORTLAR.contains(&uport);
        // Taban dışı süreç ya da olağan dışı port; tarayıcıların olağan
        // portları ve bilinen süreçlerin bilinen portları sessiz kalır.
        if !ilk_kez_surec && olagan {
            return;
        }
        if proc::tarayici_mi(&p.ad) && olagan {
            return;
        }
        let mut o = Olay::yeni(
            Tur::YeniDisBaglanti,
            format!("{yol} {}:{uport}", s.proto.aile()),
            format!("{} → {}", p.ad, s.uzak),
            json!({
                "uzak": s.uzak.to_string(), "port": uport, "aile": s.proto.aile(),
                "surec": p.json(), "agac": proc::agac_json(&proc::atalar(p.pid, 6)),
            }),
        );
        if ilk_kez_surec {
            o = o.isaret("yeni_surec");
        }
        if !olagan {
            o = o.isaret("olagan_disi_port");
        }
        if portlar::genel_mi(&uzak) {
            o = o.isaret("genel_internet");
        }
        o = surec_isaretleri(o, Some(p));
        if izin.surec_izinli(p.izin_yolu()) {
            o = o.isaret("izinli");
        }
        self.yolla(o);
    }

    fn trafik_kontrol(&mut self) {
        let Some(gonderilen) = gonderilen_bayt() else { return };
        let simdi = Instant::now();
        if let Some((t, b)) = self.trafik {
            let sn = simdi.duration_since(t).as_secs_f64().max(0.001);
            let hiz = gonderilen.saturating_sub(b) as f64 / sn;
            let ort = self.ortalama;
            if hiz > self.trafik_esik && ort > 0.0 && hiz > ort * self.trafik_kat {
                let mut o = Olay::yeni(
                    Tur::TrafikSicramasi,
                    "giden",
                    format!("Giden trafik {} (ortalama {})", hiz_metni(hiz), hiz_metni(ort)),
                    json!({"hiz": hiz_metni(hiz), "ortalama": hiz_metni(ort), "bps": hiz as u64,
                           "en_cok_baglanti": en_cok_baglantili(5)}),
                )
                .isaret("yukleme_sicramasi");
                if hiz > self.trafik_esik * 4.0 {
                    o = o.isaret("genel_internet");
                }
                self.yolla(o);
            }
            // Sıçrama ortalamayı hemen şişirmesin: yavaş öğren.
            self.ortalama = if ort == 0.0 { hiz.max(1.0) } else { ort * 0.95 + hiz.min(ort * 3.0 + 1024.0) * 0.05 };
        }
        self.trafik = Some((simdi, gonderilen));
    }
}

/// `net.ipv4.ip_local_port_range` alt sınırı (varsayılan 32768).
fn gecici_port_baslangici() -> u16 {
    static ALT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *ALT.get_or_init(|| {
        std::fs::read_to_string("/proc/sys/net/ipv4/ip_local_port_range")
            .ok()
            .and_then(|m| m.split_whitespace().next()?.parse().ok())
            .unwrap_or(32768)
    })
}

fn ad(s: &Option<Surec>) -> String {
    s.as_ref().map(|p| p.ad.clone()).unwrap_or_else(|| "bilinmeyen süreç".into())
}

/// Süreç yolu/kullanıcısından gelen ortak işaretler.
pub fn surec_isaretleri(mut o: Olay, s: Option<&Surec>) -> Olay {
    let Some(s) = s else { return o };
    if proc::gecici_mi(&s.yol) {
        o = o.isaret("gecici_dizin");
    }
    if s.taklit_mi() {
        o = o.isaret("yol_kimlik_uyusmaz");
    }
    if s.silinmis_mi() {
        o = o.isaret("silinmis_ikili");
    }
    if proc::indirme_dizininde_mi(&s.yol) {
        o = o.isaret("indirme_dizini");
    }
    if s.uid == 0 {
        o = o.isaret("root");
    }
    if proc::kabuk_mu(&s.ad) || proc::yorumlayici_mi(&s.ad) {
        o = o.isaret("kabuk");
    }
    o
}

fn resolv_sunuculari() -> Vec<IpAddr> {
    std::fs::read_to_string("/etc/resolv.conf")
        .unwrap_or_default()
        .lines()
        .filter_map(|s| s.trim().strip_prefix("nameserver"))
        .filter_map(|s| s.trim().split('%').next()?.parse().ok())
        .collect()
}

/// lo dışı arayüzlerin toplam gönderilen baytı.
fn gonderilen_bayt() -> Option<u64> {
    let m = std::fs::read_to_string("/proc/net/dev").ok()?;
    Some(
        m.lines()
            .skip(2)
            .filter_map(|s| {
                let (ad, r) = s.split_once(':')?;
                (ad.trim() != "lo").then(|| r.split_whitespace().nth(8)?.parse::<u64>().ok())?
            })
            .sum(),
    )
}

fn hiz_metni(bps: f64) -> String {
    if bps >= 1024.0 * 1024.0 {
        format!("{:.1} MB/sn", bps / 1024.0 / 1024.0)
    } else {
        format!("{:.0} KB/sn", bps / 1024.0)
    }
}

fn en_cok_baglantili(n: usize) -> serde_json::Value {
    let mut sayac: HashMap<String, usize> = HashMap::new();
    for k in portlar::tablo() {
        if k.soket.bagli_mi() && !k.soket.uzak.ip().is_loopback() {
            *sayac.entry(k.surec.map(|s| s.yol).unwrap_or_else(|| "?".into())).or_default() += 1;
        }
    }
    let mut v: Vec<_> = sayac.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    json!(v.into_iter().take(n).map(|(y, s)| json!({"yol": y, "baglanti": s})).collect::<Vec<_>>())
}
