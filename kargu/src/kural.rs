//! Deterministik kural motoru — YZ yokken de, varken de her olayı ANINDA
//! puanlar. Aynı girdi her zaman aynı skoru, açıklamayı ve adımları verir.
//!
//! skor = tür taban puanı + tetiklenen işaretlerin ağırlıkları (en çok 100).
//! İzin listesindeki özne `izinli` işaretini taşır ve 0'a çekilir.

use crate::olay::{Olay, Onem, Tur};
use serde_json::{json, Value};

/// Kullanıcıya önerilebilecek eylemler. YZ yalnız bu kodlardan seçebilir;
/// hedefi (pid, cihaz, yol) her zaman telemetriden kural motoru koyar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EylemTuru {
    SureciSonlandir,
    CihaziEngelle,
    CihazaIzinVer,
    Karantina,
    IzinListesineEkle,
    SertlikUygula,
    Incele,
}

impl EylemTuru {
    pub const HEPSI: [EylemTuru; 7] = [
        EylemTuru::SureciSonlandir,
        EylemTuru::CihaziEngelle,
        EylemTuru::CihazaIzinVer,
        EylemTuru::Karantina,
        EylemTuru::IzinListesineEkle,
        EylemTuru::SertlikUygula,
        EylemTuru::Incele,
    ];
    pub fn kod(self) -> &'static str {
        match self {
            EylemTuru::SureciSonlandir => "sureci_sonlandir",
            EylemTuru::CihaziEngelle => "cihazi_engelle",
            EylemTuru::CihazaIzinVer => "cihaza_izin_ver",
            EylemTuru::Karantina => "karantina",
            EylemTuru::IzinListesineEkle => "izin_listesine_ekle",
            EylemTuru::SertlikUygula => "sertlik_uygula",
            EylemTuru::Incele => "incele",
        }
    }
    pub fn koddan(s: &str) -> Option<Self> {
        Self::HEPSI.into_iter().find(|e| e.kod() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Adim {
    pub eylem: EylemTuru,
    /// pid, USB veri yolu kimliği (`1-2`), dosya yolu ya da izin satırı.
    pub hedef: String,
    pub aciklama: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kaynak {
    Kural,
    Yz { model: String, sure_ms: u64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Degerlendirme {
    pub skor: u8,
    pub onem: Onem,
    /// Ne oldu? (tek cümle)
    pub ozet: String,
    /// Neden tehlikeli olabilir?
    pub neden: String,
    pub adimlar: Vec<Adim>,
    pub kaynak: Kaynak,
}

impl Degerlendirme {
    pub fn json(&self) -> Value {
        let (kaynak, model, sure) = match &self.kaynak {
            Kaynak::Kural => ("kural", None, None),
            Kaynak::Yz { model, sure_ms } => ("yz", Some(model.clone()), Some(*sure_ms)),
        };
        json!({
            "skor": self.skor,
            "onem": self.onem.ad(),
            "ozet": self.ozet,
            "neden": self.neden,
            "adimlar": self.adimlar.iter().map(|a| json!({
                "eylem": a.eylem.kod(), "hedef": a.hedef, "aciklama": a.aciklama
            })).collect::<Vec<_>>(),
            "kaynak": kaynak,
            "model": model,
            "sure_ms": sure,
        })
    }
}

fn taban(t: Tur) -> u8 {
    match t {
        Tur::YeniDinleyenPort => 30,
        Tur::YeniDisBaglanti => 15,
        Tur::TersKabuk => 85,
        Tur::TrafikSicramasi => 30,
        Tur::DnsAtlatma => 40,
        Tur::CihazTakildi => 20,
        Tur::CihazCikarildi => 5,
        Tur::SupheliCalistirma => 35,
        Tur::CekirdekModulu => 45,
        Tur::PtraceEnjeksiyon => 55,
        Tur::LdPreload => 60,
        Tur::TehlikeliDosya => 20,
        Tur::TarayiciRiski => 35,
        Tur::CalistirmaEngellendi => 65,
        Tur::SertlikSapmasi => 35,
        Tur::KalkanDurumu => 15,
    }
}

/// (işaret, ağırlık, Türkçe gerekçe)
pub const ISARETLER: &[(&str, u8, &str)] = &[
    ("gecici_dizin", 30, "geçici bir dizinden (/tmp, /dev/shm, /var/tmp) çalışıyor; kötü amaçlı yazılımın tipik yeri"),
    ("silinmis_ikili", 35, "çalışan dosya diskten silinmiş; iz gizleme belirtisi"),
    ("indirme_dizini", 10, "İndirilenler dizininden geliyor"),
    ("root", 10, "root yetkisiyle çalışıyor"),
    ("tum_arayuzler", 15, "tüm ağ arayüzlerinde (0.0.0.0/::) dinliyor; ağdaki herkes ulaşabilir"),
    ("genel_internet", 10, "genel internetteki bir adrese gidiyor"),
    ("olagan_disi_port", 15, "olağan dışı bir uzak porta bağlanıyor"),
    ("yeni_surec", 10, "bu süreç daha önce dış bağlantı kurmamıştı"),
    ("kabuk_soket", 50, "bir kabuğun girdi/çıktısı doğrudan ağ soketine bağlı; ters kabuk belirtisi"),
    ("std_fd_soket", 30, "sürecin girdisi ve çıktısı doğrudan ağ soketine bağlı; uzaktan komut kanalı olabilir"),
    ("kabuk", 15, "kabuk ya da betik yorumlayıcısı"),
    ("curl_pipe_sh", 45, "internetten indirilen kod doğrudan kabuğa veriliyor (curl|sh)"),
    ("base64_calistirma", 35, "gizlenmiş (base64/hex) yük çözülüp çalıştırılıyor"),
    ("dev_tcp", 50, "/dev/tcp ile ağ bağlantısı; ters kabuk kalıbı"),
    ("ters_kabuk_kalibi", 45, "bilinen ters kabuk kalıbı (nc -e, socat exec, dup2+pty)"),
    ("gizlenmis", 20, "içerik gizlenmiş/karartılmış"),
    ("yetki_yukseltme", 25, "yetki yükseltme denemesi (setuid, sudoers, shadow)"),
    ("kalicilik", 20, "kalıcılık kurmaya çalışıyor (cron, systemd, autostart, ssh anahtarı)"),
    ("ld_so_preload", 45, "/etc/ld.so.preload'a dokunuyor; tüm süreçlere kod enjekte edilebilir"),
    ("ld_preload_env", 30, "LD_PRELOAD ile kitaplık enjeksiyonu"),
    ("iz_silme", 20, "günlük/geçmiş silerek iz gizliyor"),
    ("savunma_atlatma", 35, "güvenlik denetimlerini kapatmaya çalışıyor"),
    ("modul_yukleme", 20, "çekirdek modülü yüklüyor"),
    ("madenci", 35, "kripto para madencisi izleri"),
    ("paket_dosyasi", 10, "kurulum paketi/çalıştırılabilir paket"),
    ("calistirilabilir", 10, "çalıştırma izni verilmiş"),
    ("elf", 10, "derlenmiş Linux ikilisi"),
    ("uzanti_yaniltici", 40, "uzantısı belge/resim gibi görünüyor ama içi çalıştırılabilir"),
    ("tarayici_alt_sureci", 30, "web tarayıcısı bir kabuk/indirici başlattı"),
    ("tarayici_profil_erisimi", 40, "başka bir süreç tarayıcı profiline (parolalar, çerezler) erişiyor"),
    ("eklenti_degisikligi", 15, "tarayıcı eklenti dizini değişti"),
    ("hid", 35, "klavye/fare (HID) sınıfı; tuş vuruşu enjekte edebilir (BadUSB)"),
    ("hid_ve_depolama", 25, "aynı cihaz hem klavye hem depolama gibi davranıyor"),
    ("depolama", 10, "yığın depolama cihazı"),
    ("ag_adaptoru", 30, "yeni ağ adaptörü; trafik başka yoldan çıkabilir"),
    ("thunderbolt", 25, "Thunderbolt/PCI cihazı; doğrudan bellek erişimi (DMA) yapabilir"),
    ("izin_listesinde_yok", 15, "onaylı cihazlar listesinde değil"),
    ("engellendi", 0, "politika gereği yetkisiz bırakıldı"),
    ("kalkan_hedef", 40, "Kargu'nun kendisini hedefliyor"),
    ("hata_ayiklayici", 0, "bilinen bir hata ayıklayıcı"),
    ("cocuguna", 0, "yalnız kendi alt sürecini izliyor"),
    ("kullanici_disi", 25, "başka bir kullanıcının sürecine dokunuyor"),
    ("dns_atlatma", 0, "sistem çözümleyicisini atlayarak DNS sorgusu"),
    ("yukleme_sicramasi", 0, "giden trafik birden arttı"),
    ("sertlik_gerilemesi", 20, "güvenli bir ayar zayıflatıldı"),
    ("butunluk", 45, "Kargu dosyaları değiştirildi"),
    ("izinli", 0, "izin listesinde"),
    ("yol_kimlik_uyusmaz", 50, "gösterdiği yol gerçekte çalışan dosya değil; süreç kendi bağlama ad alanında başka bir dosyayı o yola bağlamış (kimlik gizleme)"),
    ("bellek_ici_calistirma", 40, "diske yazılmadan bellekten (memfd) çalıştırılıyor; dosyasız kötü amaçlı yazılım tekniği"),
    ("izleme_kaybi", 50, "çekirdek olay kuyruğu taştı; bu sırada oluşan dosya/süreç olayları kaçırılmış olabilir"),
];

fn agirlik(i: &str) -> Option<(u8, &'static str)> {
    ISARETLER.iter().find(|(a, _, _)| *a == i).map(|(_, w, g)| (*w, *g))
}

fn veri_str<'a>(v: &'a Value, yol: &[&str]) -> Option<&'a str> {
    let mut x = v;
    for k in yol {
        x = x.get(k)?;
    }
    x.as_str()
}

fn veri_i64(v: &Value, yol: &[&str]) -> Option<i64> {
    let mut x = v;
    for k in yol {
        x = x.get(k)?;
    }
    x.as_i64()
}

fn ozet_cumlesi(o: &Olay) -> String {
    let surec = veri_str(&o.veri, &["surec", "yol"])
        .filter(|s| !s.is_empty())
        .or(veri_str(&o.veri, &["surec", "ad"]))
        .unwrap_or("bilinmeyen süreç");
    let pid = veri_i64(&o.veri, &["surec", "pid"]).map(|p| format!(" (PID {p})")).unwrap_or_default();
    match o.tur {
        Tur::YeniDinleyenPort => format!(
            "{surec}{pid} yeni bir port dinlemeye açtı: {}",
            veri_str(&o.veri, &["yerel"]).unwrap_or("?")
        ),
        Tur::YeniDisBaglanti => format!(
            "{surec}{pid} dışarıya bağlandı: {}",
            veri_str(&o.veri, &["uzak"]).unwrap_or("?")
        ),
        Tur::TersKabuk => format!(
            "Olası ters kabuk: {surec}{pid} → {}",
            veri_str(&o.veri, &["uzak"]).unwrap_or("?")
        ),
        Tur::TrafikSicramasi => format!(
            "Giden trafik ani yükseldi: {} ({})",
            veri_str(&o.veri, &["hiz"]).unwrap_or("?"),
            veri_str(&o.veri, &["arayuz"]).unwrap_or("tüm arayüzler")
        ),
        Tur::DnsAtlatma => format!(
            "{surec}{pid} sistem dışı bir DNS sunucusuna soruyor: {}",
            veri_str(&o.veri, &["uzak"]).unwrap_or("?")
        ),
        Tur::CihazTakildi => format!(
            "Yeni cihaz takıldı: {} ({})",
            veri_str(&o.veri, &["ad"]).unwrap_or("adsız cihaz"),
            veri_str(&o.veri, &["kimlik"]).unwrap_or("?")
        ),
        Tur::CihazCikarildi => format!("Cihaz çıkarıldı: {}", veri_str(&o.veri, &["kimlik"]).unwrap_or("?")),
        Tur::SupheliCalistirma => format!("Şüpheli çalıştırma: {surec}{pid}"),
        Tur::CekirdekModulu => format!(
            "Çekirdek modülü yüklendi/yükleniyor: {}",
            veri_str(&o.veri, &["modul"]).unwrap_or(surec)
        ),
        Tur::PtraceEnjeksiyon => format!(
            "{} başka bir sürece bağlandı (ptrace): {}",
            veri_str(&o.veri, &["izleyen", "yol"]).unwrap_or("bir süreç"),
            veri_str(&o.veri, &["hedef", "yol"]).unwrap_or("?")
        ),
        Tur::LdPreload => format!("Kitaplık enjeksiyonu (LD_PRELOAD): {surec}{pid}"),
        Tur::TehlikeliDosya => {
            format!("Riskli dosya oluştu: {}", veri_str(&o.veri, &["yol"]).unwrap_or("?"))
        }
        Tur::TarayiciRiski => format!("Tarayıcı riski: {}", o.baslik),
        Tur::CalistirmaEngellendi => {
            format!("Çalıştırma engellendi: {}", veri_str(&o.veri, &["yol"]).unwrap_or("?"))
        }
        Tur::SertlikSapmasi => format!("Sistem sertliği zayıf: {}", o.baslik),
        Tur::KalkanDurumu => o.baslik.clone(),
    }
}

/// Sonlandırma hedefi `pid:başlangıç`: PID yeniden kullanılırsa kargud reddeder.
fn surec_hedefi(v: &Value, anahtar: &str) -> Option<String> {
    let pid = veri_i64(v, &[anahtar, "pid"])?;
    Some(match v.get(anahtar).and_then(|s| s.get("baslangic")).and_then(Value::as_u64) {
        Some(b) => format!("{pid}:{b}"),
        None => pid.to_string(),
    })
}

fn adimlar(o: &Olay, skor: u8) -> Vec<Adim> {
    let mut v = Vec::new();
    let pid = surec_hedefi(&o.veri, "surec");
    // Yolu doğrulanamayan (ad alanında başka dosya bağlanmış) süreçte yol, başka
    // birinin dosyası olabilir: ondan karantina/izin önerisi üretilmez.
    let kimlik_uyusmaz = o.veri.get("surec").and_then(|s| s.get("kimlik_uyusmaz")).is_some();
    let yol = if kimlik_uyusmaz {
        String::new()
    } else {
        veri_str(&o.veri, &["surec", "yol"]).unwrap_or("").trim_end_matches(" (deleted)").to_string()
    };
    let mut ekle = |eylem, hedef: String, aciklama: &str| {
        v.push(Adim { eylem, hedef, aciklama: aciklama.to_string() })
    };
    match o.tur {
        Tur::YeniDinleyenPort | Tur::YeniDisBaglanti | Tur::TersKabuk | Tur::DnsAtlatma => {
            if let Some(p) = pid {
                let ne = if o.tur == Tur::YeniDinleyenPort {
                    "Süreci sonlandır (port kapanır)"
                } else {
                    "Süreci sonlandır (bağlantı kopar)"
                };
                if skor >= 40 {
                    ekle(EylemTuru::SureciSonlandir, p, ne);
                }
            }
            if !yol.is_empty() && skor < 80 {
                let anahtar = match o.tur {
                    Tur::YeniDinleyenPort => format!(
                        "port {}:{}:{yol}",
                        veri_str(&o.veri, &["aile"]).unwrap_or("tcp"),
                        veri_i64(&o.veri, &["port"]).unwrap_or(0)
                    ),
                    _ => format!("surec {yol}"),
                };
                ekle(EylemTuru::IzinListesineEkle, anahtar, "Tanıdık ve beklenen ise izin listesine ekle");
            }
        }
        Tur::SupheliCalistirma | Tur::LdPreload | Tur::PtraceEnjeksiyon | Tur::TarayiciRiski => {
            let hedef_pid = pid.or_else(|| surec_hedefi(&o.veri, "izleyen"));
            if let Some(p) = hedef_pid {
                ekle(EylemTuru::SureciSonlandir, p, "Süreci hemen sonlandır");
            }
            let dosya = if !yol.is_empty() && crate::proc::gecici_mi(&yol) {
                Some(yol.clone())
            } else {
                veri_str(&o.veri, &["betik"]).map(str::to_string)
            };
            if let Some(d) = dosya {
                ekle(EylemTuru::Karantina, d, "Dosyayı karantinaya al");
            }
        }
        Tur::TehlikeliDosya | Tur::CalistirmaEngellendi => {
            if let Some(d) = veri_str(&o.veri, &["yol"]) {
                if skor >= 40 {
                    ekle(EylemTuru::Karantina, d.to_string(), "Dosyayı karantinaya al (çalıştırılamaz hale gelir)");
                }
                if let Some(h) = veri_str(&o.veri, &["sha256"]) {
                    ekle(EylemTuru::IzinListesineEkle, format!("dosya {h}"), "Güvendiğiniz bir dosyaysa izin ver");
                }
            }
        }
        Tur::CihazTakildi => {
            if let Some(b) = veri_str(&o.veri, &["veri_yolu"]) {
                // Hedef porta ve cihaz kimliğine bağlı (`1-2@vid:pid:seri`): aynı
                // porta başka cihaz takılmışsa kargud eylemi reddeder.
                let hedef = match veri_str(&o.veri, &["izin_anahtari"]) {
                    Some(k) => format!("{b}@{k}"),
                    None => b.to_string(),
                };
                if o.var_mi("engellendi") {
                    ekle(EylemTuru::CihazaIzinVer, hedef, "Cihazı tanıyorsanız etkinleştir");
                } else if skor >= 40 {
                    ekle(EylemTuru::CihaziEngelle, hedef, "Cihazı devre dışı bırak");
                }
            }
            if let Some(k) = veri_str(&o.veri, &["izin_anahtari"]) {
                ekle(EylemTuru::IzinListesineEkle, format!("cihaz {k}"), "Bu cihaza kalıcı olarak güven");
            }
        }
        Tur::SertlikSapmasi => {
            ekle(EylemTuru::SertlikUygula, "sysctl".into(), "Önerilen sertlik profilini uygula (kargu sertlestir)")
        }
        Tur::CekirdekModulu | Tur::KalkanDurumu | Tur::TrafikSicramasi | Tur::CihazCikarildi => {}
    }
    if skor >= 60 || v.is_empty() {
        v.push(Adim {
            eylem: EylemTuru::Incele,
            hedef: String::new(),
            aciklama: match o.tur {
                Tur::TrafikSicramasi => "`kargu portlar` ile en çok bağlantısı olan süreci bulun".into(),
                Tur::CekirdekModulu => "`modinfo` ile modülün kaynağını doğrulayın; tanımıyorsanız yeniden başlatın".into(),
                Tur::KalkanDurumu => format!("Kargu dosyalarını paket sürümüyle karşılaştırın ({})", paket_dogrulama()),
                _ => "Süreç ağacını ve dosyanın kaynağını inceleyin".into(),
            },
        });
    }
    v
}

pub fn degerlendir(o: &Olay) -> Degerlendirme {
    let mut skor = taban(o.tur) as u32;
    let mut gerekce = Vec::new();
    for i in &o.isaretler {
        if let Some((w, g)) = agirlik(i) {
            skor += w as u32;
            if w > 0 || matches!(*i, "engellendi" | "hata_ayiklayici" | "cocuguna") {
                gerekce.push(g);
            }
        }
    }
    // Hafifleticiler: hata ayıklayıcının kendi çocuğunu izlemesi olağandır.
    if o.var_mi("hata_ayiklayici") && o.var_mi("cocuguna") && !o.var_mi("kalkan_hedef") {
        skor = skor.saturating_sub(45);
    }
    let mut skor = skor.min(100) as u8;
    if o.var_mi("izinli") {
        skor = 0;
    }
    let neden = if gerekce.is_empty() {
        varsayilan_neden(o.tur).to_string()
    } else {
        buyuk_harfle(&gerekce.join("; ")) + "."
    };
    Degerlendirme {
        skor,
        onem: Onem::skordan(skor),
        ozet: ozet_cumlesi(o),
        neden,
        adimlar: adimlar(o, skor),
        kaynak: Kaynak::Kural,
    }
}

/// İlk harfi Türkçe kurala göre büyütür (i → İ, ı → I).
pub fn buyuk_harfle(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some('i') => format!("İ{}", c.as_str()),
        Some('ı') => format!("I{}", c.as_str()),
        Some(h) => h.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Kurulu paketi doğrulama komutu: Arch/ArchMan'da pacman, Debian'da dpkg.
fn paket_dogrulama() -> &'static str {
    if std::path::Path::new("/usr/bin/pacman").exists() && !std::path::Path::new("/usr/bin/dpkg").exists() {
        "pacman -Qkk kargu"
    } else {
        "dpkg --verify kargu"
    }
}

fn varsayilan_neden(t: Tur) -> &'static str {
    match t {
        Tur::YeniDinleyenPort => "Yeni dinlenen port saldırı yüzeyini büyütür; beklemediğiniz bir servisse arka kapı olabilir.",
        Tur::YeniDisBaglanti => "Daha önce görülmemiş bir dış bağlantı; veri sızdırma ya da komuta sunucusu olabilir.",
        Tur::TrafikSicramasi => "Ani giden trafik büyük bir veri sızdırmasının belirtisi olabilir.",
        Tur::DnsAtlatma => "Sistem çözümleyicisini atlayan DNS, DNS tüneli ya da filtre atlatma olabilir.",
        Tur::CihazTakildi => "Tanınmayan donanım kötü amaçlı (BadUSB, ağ adaptörü) olabilir.",
        Tur::CihazCikarildi => "Bilgi amaçlı.",
        Tur::CekirdekModulu => "Çekirdek modülleri tam yetkiyle çalışır; rootkit'ler bu yolla yüklenir.",
        Tur::PtraceEnjeksiyon => "ptrace ile başka sürecin belleği okunup kod enjekte edilebilir.",
        Tur::LdPreload => "LD_PRELOAD ile programlara gizlice kod yüklenebilir.",
        Tur::SertlikSapmasi => "Önerilen çekirdek güvenlik ayarlarından sapma istismarı kolaylaştırır.",
        Tur::KalkanDurumu => "Kargu'nun kendi durum bildirimi.",
        _ => "Bu davranış bilinen saldırı tekniklerine benziyor.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ters_kabuk_kritik_ve_adimlar() {
        let o = Olay::yeni(
            Tur::TersKabuk,
            "/usr/bin/bash 1.2.3.4:4444",
            "kabuk soketi",
            json!({"surec": {"pid": 4242, "baslangic": 777, "yol": "/usr/bin/bash", "ad": "bash"}, "uzak": "1.2.3.4:4444"}),
        )
        .isaretler(["kabuk_soket", "genel_internet"]);
        let d = degerlendir(&o);
        assert_eq!(d.skor, 100);
        assert_eq!(d.onem, Onem::Kritik);
        assert!(d.ozet.contains("4242"));
        assert_eq!(d.adimlar[0], Adim {
            eylem: EylemTuru::SureciSonlandir,
            hedef: "4242:777".into(),
            aciklama: "Süreci sonlandır (bağlantı kopar)".into()
        });
        assert!(d.neden.starts_with("Bir kabuğun"));
        assert_eq!(buyuk_harfle("internet"), "İnternet");
        assert_eq!(buyuk_harfle("çalışıyor"), "Çalışıyor");
        // deterministik
        assert_eq!(degerlendir(&o), d);
    }

    #[test]
    fn izinli_ve_hata_ayiklayici() {
        let o = Olay::yeni(Tur::YeniDinleyenPort, "x", "y", json!({})).isaret("tum_arayuzler").isaret("izinli");
        assert_eq!(degerlendir(&o).skor, 0);
        let p = Olay::yeni(Tur::PtraceEnjeksiyon, "gdb", "y", json!({})).isaretler(["hata_ayiklayici", "cocuguna"]);
        assert!(degerlendir(&p).skor < 20);
        let k = Olay::yeni(Tur::PtraceEnjeksiyon, "gdb", "y", json!({}))
            .isaretler(["hata_ayiklayici", "cocuguna", "kalkan_hedef"]);
        assert!(degerlendir(&k).skor >= 80);
    }

    #[test]
    fn engellenen_cihaz_izin_onerir() {
        let o = Olay::yeni(Tur::CihazTakildi, "usb", "y", json!({"veri_yolu": "1-2", "izin_anahtari": "046d:c31c:-"}))
            .isaretler(["hid", "izin_listesinde_yok", "engellendi"]);
        let d = degerlendir(&o);
        assert_eq!(d.onem, Onem::Yuksek);
        assert_eq!(d.adimlar[0].eylem, EylemTuru::CihazaIzinVer);
        assert_eq!(d.adimlar[0].hedef, "1-2@046d:c31c:-");
        assert_eq!(d.adimlar[1].hedef, "cihaz 046d:c31c:-");
    }

    #[test]
    fn tum_isaretler_benzersiz() {
        for (i, (a, _, _)) in ISARETLER.iter().enumerate() {
            assert!(!ISARETLER[i + 1..].iter().any(|(b, _, _)| a == b), "{a}");
        }
    }
}
