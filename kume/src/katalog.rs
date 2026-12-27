//! Katalog: depo paketleri + AppStream uygulamaları + kurulu paketler +
//! bekleyen güncellemeler. Arka planda bir kez yüklenir, arayüz salt okur.

use bacak_sdk::dil::tr;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::appstream::{self, Bilesen, Ekran};
use crate::deb822::{self, Paket};
use crate::{apt, flatpak};

/// Uygulamanın geldiği yer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kaynak {
    Apt,
    /// Flatpak uzak deposu adı (flathub…).
    Flatpak(String),
    /// Diskteki .deb dosyası.
    Deb(PathBuf),
}

impl Kaynak {
    pub fn etiket(&self) -> &'static str {
        match self {
            Kaynak::Apt => "APT",
            Kaynak::Flatpak(_) => "Flatpak",
            Kaynak::Deb(_) => ".deb",
        }
    }
}

/// Büyük kategoriler (Keşfet ve Kategoriler sayfası).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kategori {
    Internet,
    Medya,
    Grafik,
    Gelistirme,
    Ofis,
    Egitim,
    Oyun,
    Sistem,
}

pub const KATEGORILER: [Kategori; 8] = [
    Kategori::Internet,
    Kategori::Medya,
    Kategori::Grafik,
    Kategori::Ofis,
    Kategori::Egitim,
    Kategori::Oyun,
    Kategori::Gelistirme,
    Kategori::Sistem,
];

impl Kategori {
    pub fn ad(self) -> &'static str {
        match self {
            Kategori::Internet => tr("İnternet"),
            Kategori::Medya => tr("Medya"),
            Kategori::Grafik => tr("Grafik"),
            Kategori::Gelistirme => tr("Geliştirme"),
            Kategori::Ofis => tr("Ofis"),
            Kategori::Egitim => tr("Eğitim"),
            Kategori::Oyun => tr("Oyun"),
            Kategori::Sistem => tr("Sistem"),
        }
    }
    /// secimler.json'daki kısa ad: internet, medya, grafik, gelistirme, ofis, egitim, oyun, sistem.
    pub fn koddan(s: &str) -> Option<Kategori> {
        KATEGORILER.iter().copied().find(|k| katla(k.ad()) == katla(s))
    }
    pub fn sira(self) -> usize {
        KATEGORILER.iter().position(|k| *k == self).unwrap_or(0)
    }
    /// freedesktop kategorilerinden büyük kategori (ilk eşleşen kazanır).
    pub fn bul(fd: &[String]) -> Option<Kategori> {
        let var = |a: &[&str]| fd.iter().any(|k| a.contains(&k.as_str()));
        Some(if var(&["Game"]) {
            Kategori::Oyun
        } else if var(&["Education", "Science", "Math", "Astronomy", "Chemistry", "Geography", "Languages", "Physics", "Biology"]) {
            Kategori::Egitim
        } else if var(&["Development", "IDE", "Debugger", "RevisionControl", "WebDevelopment"]) {
            Kategori::Gelistirme
        } else if var(&["Office", "WordProcessor", "Spreadsheet", "Presentation", "Calendar", "ContactManagement", "Finance", "Viewer"]) {
            Kategori::Ofis
        } else if var(&["Graphics", "Photography", "2DGraphics", "3DGraphics", "VectorGraphics", "RasterGraphics", "Scanning"]) {
            Kategori::Grafik
        } else if var(&["AudioVideo", "Audio", "Video", "Music", "Player", "Recorder", "TV"]) {
            Kategori::Medya
        } else if var(&["Network", "WebBrowser", "Email", "Chat", "InstantMessaging", "FileTransfer", "P2P", "RemoteAccess", "News"]) {
            Kategori::Internet
        } else if var(&["System", "Settings", "Utility", "Monitor", "PackageManager", "Security", "Accessibility", "FileManager", "TerminalEmulator", "Archiving"]) {
            Kategori::Sistem
        } else {
            return None;
        })
    }
}

/// AppStream verisi yayımlamayan bir depodaki uygulamanın elle yazılmış
/// kaydı (secimler.json "depo"); yoksa paket yalnız düz paket olarak görünür.
#[derive(Clone, Debug, Default)]
pub struct EkUygulama {
    pub paket: String,
    pub ad: String,
    pub ozet: String,
    pub kategori: Option<Kategori>,
    /// Simge teması adı ya da mutlak yol; boşsa paket adı.
    pub simge: String,
    /// .desktop kimliği; boşsa "<paket>.desktop".
    pub masaustu: String,
    pub anahtarlar: Vec<String>,
}

/// Dağıtım deposundaki uygulama olmayan paketler: hata ayıklama, geliştirme,
/// kitaplık, eklenti ve secimler.json'daki "haric" listesi (`*` ile biten önek).
fn uygulama_degil(ad: &str, haric: &[String]) -> bool {
    ad.ends_with("-dbgsym")
        || ad.ends_with("-dev")
        || ad.ends_with("-dbg")
        || ad.starts_with("lib")
        || haric.iter().any(|h| match h.strip_suffix('*') {
            Some(on) => ad.starts_with(on),
            None => ad == h,
        })
}

/// Katalogdaki bir uygulama ya da (AppStream kaydı olmayan) paket.
#[derive(Clone, Debug, Default)]
pub struct Uygulama {
    /// Tekil anahtar: "apt:<appstream kimliği>", "paket:<ad>", "flatpak:<kimlik>", "deb:<yol>".
    pub anahtar: String,
    pub kaynak: Option<Kaynak>,
    /// APT paket adı ya da Flatpak kimliği.
    pub paket: String,
    /// Flatpak ref'i (app/kimlik/mimari/dal).
    pub flatpak_ref: String,
    pub ad: String,
    pub ozet: String,
    pub aciklama: String,
    pub fd_kategoriler: Vec<String>,
    pub kategori: Option<Kategori>,
    pub anahtarlar: Vec<String>,
    pub simge_yerel: Option<PathBuf>,
    pub simge_uzak: Option<String>,
    pub simge_stok: Option<String>,
    pub ekranlar: Vec<Ekran>,
    pub site: String,
    pub lisans: String,
    pub gelistirici: String,
    pub masaustu: Option<String>,
    pub surum: String,
    /// AppStream kaydı var mı (yoksa düz paket).
    pub uygulama_mi: bool,
    /// Aynı uygulamanın öteki kaynaktaki kaydı (APT ↔ Flatpak).
    pub alternatif: Option<usize>,
    /// APT kaydıyla birleştirildiği için listelerde gösterilmeyen Flatpak kaydı.
    pub gizli: bool,
    /// Arama için katlanmış metinler: ad, anahtar kelimeler+paket, özet.
    pub ara_ad: String,
    pub ara_ek: String,
    pub ara_ozet: String,
}

impl Uygulama {
    fn bilesenden(b: Bilesen, kaynak: Kaynak) -> Self {
        let (anahtar, paket, flatpak_ref) = match &kaynak {
            Kaynak::Flatpak(_) => (format!("flatpak:{}", b.kimlik), b.kimlik.clone(), b.paket.clone()),
            _ => (format!("apt:{}", b.kimlik), b.paket.clone(), String::new()),
        };
        let mut u = Uygulama {
            anahtar,
            kaynak: Some(kaynak),
            paket,
            flatpak_ref,
            kategori: Kategori::bul(&b.kategoriler),
            ad: b.ad,
            ozet: b.ozet,
            aciklama: b.aciklama,
            fd_kategoriler: b.kategoriler,
            anahtarlar: b.anahtarlar,
            simge_yerel: b.simge_yerel,
            simge_uzak: b.simge_uzak,
            simge_stok: b.simge_stok,
            ekranlar: b.ekranlar,
            site: b.site,
            lisans: b.lisans,
            gelistirici: b.gelistirici,
            masaustu: b.masaustu,
            surum: b.surum,
            uygulama_mi: true,
            ..Default::default()
        };
        u.dizinle();
        u
    }

    /// AppStream kaydı olmayan depo paketi.
    pub fn paketten(p: &Paket) -> Self {
        let mut u = Uygulama {
            anahtar: format!("paket:{}", p.ad),
            kaynak: Some(Kaynak::Apt),
            paket: p.ad.clone(),
            ad: p.ad.clone(),
            ozet: p.ozet.clone(),
            aciklama: p.aciklama.clone(),
            site: p.site.clone(),
            surum: p.surum.clone(),
            simge_stok: None,
            ..Default::default()
        };
        u.dizinle();
        u
    }

    pub fn dizinle(&mut self) {
        self.ara_ad = katla(&self.ad);
        self.ara_ek = katla(&format!("{} {} {}", self.paket, self.anahtarlar.join(" "), self.gelistirici));
        self.ara_ozet = katla(&self.ozet);
        // Raf uygulamalarının özeti çevrilir: gösterilen yazıyla da bulunsun.
        let ceviri = bacak_sdk::dil::tr(&self.ozet);
        if ceviri != self.ozet {
            self.ara_ozet = format!("{} {}", self.ara_ozet, katla(ceviri));
        }
    }

    pub fn flatpak_mi(&self) -> bool {
        matches!(self.kaynak, Some(Kaynak::Flatpak(_)))
    }
}

/// Arama için katlama: küçük harf, Türkçe harfler ve aksanlar ASCII'ye.
pub fn katla(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        let d = match c {
            'İ' | 'I' | 'ı' | 'î' | 'ï' | 'í' | 'ì' => 'i',
            'Ş' | 'ş' => 's',
            'Ğ' | 'ğ' => 'g',
            'Ü' | 'ü' | 'û' | 'ú' | 'ù' => 'u',
            'Ö' | 'ö' | 'ô' | 'ó' | 'ò' => 'o',
            'Ç' | 'ç' => 'c',
            'Â' | 'â' | 'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            c => {
                for l in c.to_lowercase() {
                    o.push(l);
                }
                continue;
            }
        };
        o.push(d);
    }
    o
}

/// Bekleyen bir güncelleme.
#[derive(Clone, Debug)]
pub struct Guncelleme {
    pub kaynak: Kaynak,
    pub paket: String,
    pub eski: String,
    pub yeni: String,
}

#[derive(Default)]
pub struct Katalog {
    pub uygulamalar: Vec<Uygulama>,
    pub paketler: HashMap<String, Paket>,
    pub kurulu: HashMap<String, Paket>,
    /// Flatpak kimliği → (sürüm, uzak depo).
    pub flatpak_kurulu: HashMap<String, (String, String)>,
    pub guncellemeler: Vec<Guncelleme>,
    /// APT paket adı → uygulama sırası.
    pub paket_uygulama: HashMap<String, usize>,
    pub anahtar_sira: HashMap<String, usize>,
    pub flatpak_var: bool,
    pub appstream_var: bool,
}

impl Katalog {
    /// Tüm kaynakları okur (birkaç saniye sürebilir: arka planda çağrılmalı).
    pub fn yukle() -> Katalog {
        let mimari = deb822::yerel_mimari();
        let mut k = Katalog::default();
        // Paket listeleri ve dpkg ayrı iş parçacıklarında; AppStream bu iş parçacığında.
        let m2 = mimari.clone();
        let depo = std::thread::spawn(move || deb822::depo_paketleri("/var/lib/apt/lists", &m2));
        let kurulu = std::thread::spawn(|| deb822::kurulu_paketler("/var/lib/dpkg/status"));
        let fp = std::thread::spawn(flatpak::kurulu);

        let mut gorulen = HashSet::new();
        for y in appstream::dep11_dosyalari() {
            appstream::dep11_dosyasi(&y, |b| {
                if b.tur != "desktop-application" && b.tur != "desktop" {
                    return;
                }
                if b.paket.is_empty() || !gorulen.insert(b.kimlik.clone()) {
                    return;
                }
                k.uygulamalar.push(Uygulama::bilesenden(b, Kaynak::Apt));
            });
        }
        k.appstream_var = !k.uygulamalar.is_empty();
        k.flatpak_var = crate::komut_var("flatpak");
        if k.flatpak_var {
            for (uzak, dizin) in flatpak::appstream_dizinleri() {
                appstream::flatpak_xml(&dizin, |b| {
                    if gorulen.insert(format!("flatpak:{}", b.kimlik)) {
                        k.uygulamalar.push(Uygulama::bilesenden(b, Kaynak::Flatpak(uzak.clone())));
                    }
                });
            }
        }
        k.paketler = depo.join().unwrap_or_default();
        k.kurulu = kurulu.join().unwrap_or_default();
        k.flatpak_kurulu = fp.join().unwrap_or_default();
        // Depoda olmayan (silinmiş/elle kurulmuş) APT uygulamalarını gizleme: kuruluysa kalsın.
        k.uygulamalar.retain(|u| u.flatpak_mi() || k.paketler.contains_key(&u.paket) || k.kurulu.contains_key(&u.paket));
        k.uygulamalar.sort_by(|a, b| a.ara_ad.cmp(&b.ara_ad));
        k.birlestir();
        k.dizinle();
        k
    }

    /// Aynı AppStream kimliğine sahip APT ve Flatpak kayıtlarını eşler: APT
    /// kaydı öne çıkar, Flatpak kaydı onun ikinci kaynağı olur.
    fn birlestir(&mut self) {
        let kok = |a: &str| a.split_once(':').map(|x| x.1).unwrap_or(a).trim_end_matches(".desktop").to_lowercase();
        let mut apt: HashMap<String, usize> = HashMap::new();
        for (i, u) in self.uygulamalar.iter().enumerate() {
            if !u.flatpak_mi() {
                apt.entry(kok(&u.anahtar)).or_insert(i);
            }
        }
        for i in 0..self.uygulamalar.len() {
            if !self.uygulamalar[i].flatpak_mi() {
                continue;
            }
            if let Some(&j) = apt.get(&kok(&self.uygulamalar[i].anahtar)) {
                self.uygulamalar[i].alternatif = Some(j);
                self.uygulamalar[i].gizli = true;
                self.uygulamalar[j].alternatif = Some(i);
                // Flatpak'in yerel simgesi ve ekran görüntüleri APT kaydında eksikse kullan.
                if self.uygulamalar[j].simge_yerel.is_none() {
                    self.uygulamalar[j].simge_yerel = self.uygulamalar[i].simge_yerel.clone();
                }
                if self.uygulamalar[j].ekranlar.is_empty() {
                    self.uygulamalar[j].ekranlar = self.uygulamalar[i].ekranlar.clone();
                }
            }
        }
    }

    pub fn dizinle(&mut self) {
        self.paket_uygulama.clear();
        self.anahtar_sira.clear();
        for (i, u) in self.uygulamalar.iter().enumerate() {
            if !u.flatpak_mi() {
                self.paket_uygulama.entry(u.paket.clone()).or_insert(i);
            }
            self.anahtar_sira.insert(u.anahtar.clone(), i);
        }
    }

    /// Elle yazılmış depo uygulamalarını ekler; depoda (ya da kurulu) olanların
    /// sırasını verilen düzende döndürür. AppStream kaydı olan paket yeniden
    /// eklenmez, var olan kaydı kullanılır.
    pub fn ek_uygulamalar(&mut self, ek: &[EkUygulama], kaynak: &str, haric: &[String]) -> Vec<usize> {
        let mut sira = Vec::new();
        // secimler.json'da yazılmamış, depoya sonradan eklenmiş paketler de rafta
        // görünsün: listedeki her ad (uygulama olmayanlar hariç) varsayılanlarla eklenir.
        let mut tum: Vec<EkUygulama> = ek.to_vec();
        if !kaynak.is_empty() {
            let bilinen: HashSet<&str> = ek.iter().map(|e| e.paket.as_str()).collect();
            for ad in deb822::listedeki_adlar("/var/lib/apt/lists", &deb822::yerel_mimari(), kaynak) {
                if bilinen.contains(ad.as_str()) || uygulama_degil(&ad, haric) {
                    continue;
                }
                tum.push(EkUygulama { paket: ad, ..Default::default() });
            }
        }
        for e in &tum {
            if let Some(&i) = self.paket_uygulama.get(&e.paket) {
                sira.push(i);
                continue;
            }
            let Some(p) = self.paketler.get(&e.paket).or_else(|| self.kurulu.get(&e.paket)) else { continue };
            let mut u = Uygulama::paketten(p);
            u.anahtar = format!("depo:{}", e.paket);
            u.uygulama_mi = true;
            if !e.ad.is_empty() {
                u.ad = e.ad.clone();
            }
            if !e.ozet.is_empty() {
                u.ozet = e.ozet.clone();
            }
            if e.kategori.is_some() {
                u.kategori = e.kategori;
            }
            let simge = if e.simge.is_empty() { e.paket.clone() } else { e.simge.clone() };
            if simge.starts_with('/') {
                u.simge_yerel = Some(PathBuf::from(simge));
            } else {
                u.simge_stok = Some(simge);
            }
            u.masaustu = Some(if e.masaustu.is_empty() { format!("{}.desktop", e.paket) } else { e.masaustu.clone() });
            u.anahtarlar = e.anahtarlar.clone();
            u.dizinle();
            self.uygulamalar.push(u);
            let i = self.uygulamalar.len() - 1;
            self.paket_uygulama.insert(e.paket.clone(), i);
            self.anahtar_sira.insert(self.uygulamalar[i].anahtar.clone(), i);
            sira.push(i);
        }
        sira
    }

    /// Güncellemeleri (apt simülasyonu + flatpak) yeniden hesaplar.
    pub fn guncellemeleri_bul(&mut self, flatpak_da: bool) {
        let mut v: Vec<Guncelleme> = apt::guncellenebilir()
            .into_iter()
            .map(|(paket, eski, yeni)| Guncelleme { kaynak: Kaynak::Apt, paket, eski, yeni })
            .collect();
        if flatpak_da && self.flatpak_var {
            for (kimlik, yeni) in flatpak::guncellemeler() {
                let eski = self.flatpak_kurulu.get(&kimlik).map(|x| x.0.clone()).unwrap_or_default();
                let uzak = self.flatpak_kurulu.get(&kimlik).map(|x| x.1.clone()).unwrap_or_default();
                v.push(Guncelleme { kaynak: Kaynak::Flatpak(uzak), paket: kimlik, eski, yeni });
            }
        }
        self.guncellemeler = v;
    }

    pub fn bul(&self, anahtar: &str) -> Option<&Uygulama> {
        self.anahtar_sira.get(anahtar).map(|&i| &self.uygulamalar[i])
    }

    /// Anahtardan uygulama; "paket:" anahtarları için anında üretilir.
    pub fn uygulama(&self, anahtar: &str) -> Option<Uygulama> {
        if let Some(u) = self.bul(anahtar) {
            return Some(u.clone());
        }
        let ad = anahtar.strip_prefix("paket:").or_else(|| anahtar.strip_prefix("depo:"))?;
        if let Some(&i) = self.paket_uygulama.get(ad) {
            return Some(self.uygulamalar[i].clone());
        }
        self.paketler.get(ad).or_else(|| self.kurulu.get(ad)).map(Uygulama::paketten)
    }

    pub fn kurulu_mu(&self, u: &Uygulama) -> bool {
        match &u.kaynak {
            Some(Kaynak::Flatpak(_)) => self.flatpak_kurulu.contains_key(&u.paket),
            _ => self.kurulu.contains_key(&u.paket),
        }
    }

    pub fn guncelleme(&self, u: &Uygulama) -> Option<&Guncelleme> {
        let fp = u.flatpak_mi();
        self.guncellemeler.iter().find(|g| g.paket == u.paket && matches!(g.kaynak, Kaynak::Flatpak(_)) == fp)
    }

    /// Kurulu sürüm.
    pub fn kurulu_surum(&self, u: &Uygulama) -> Option<String> {
        match &u.kaynak {
            Some(Kaynak::Flatpak(_)) => self.flatpak_kurulu.get(&u.paket).map(|x| x.0.clone()),
            _ => self.kurulu.get(&u.paket).map(|p| p.surum.clone()),
        }
    }

    pub fn kategori_uygulamalari(&self, k: Kategori) -> Vec<usize> {
        (0..self.uygulamalar.len()).filter(|&i| !self.uygulamalar[i].gizli && self.uygulamalar[i].kategori == Some(k)).collect()
    }

    /// Kurulu uygulamalar (AppStream kaydı olan; düz paketler kitaplıkta ayrı sayılır).
    pub fn kurulu_uygulamalar(&self) -> Vec<usize> {
        (0..self.uygulamalar.len()).filter(|&i| self.kurulu_mu(&self.uygulamalar[i])).collect()
    }

    /// Uygulama ya da birleştirildiği öteki kaynak kurulu mu.
    pub fn herhangi_kurulu(&self, i: usize) -> bool {
        let u = &self.uygulamalar[i];
        self.kurulu_mu(u) || u.alternatif.is_some_and(|j| self.kurulu_mu(&self.uygulamalar[j]))
    }
}

/// Arama sonucu: uygulama sırası ya da düz paket adı.
#[derive(Clone, Debug, PartialEq)]
pub enum Sonuc {
    Uygulama(usize),
    Paket(String),
}

/// Arama süzgeci.
#[derive(Clone, Debug, Default)]
pub struct Suzgec {
    pub kategori: Option<Kategori>,
    /// None: hepsi; Some(false) APT, Some(true) Flatpak.
    pub flatpak: Option<bool>,
    /// AppStream kaydı olmayan paketler de.
    pub tum_paketler: bool,
    pub yalniz_kurulu: bool,
}

/// Puanlı arama. Boş sorguda süzgece uyan uygulamalar ad sırasıyla döner.
pub fn ara(k: &Katalog, sorgu: &str, s: &Suzgec, sinir: usize) -> Vec<Sonuc> {
    let q = katla(sorgu.trim());
    let kelimeler: Vec<&str> = q.split_whitespace().collect();
    let mut puanli: Vec<(i32, Sonuc)> = Vec::new();
    for (i, u) in k.uygulamalar.iter().enumerate() {
        // Birleştirilmiş Flatpak kaydı yalnız Flatpak süzgecinde ayrıca görünür.
        if u.gizli && s.flatpak != Some(true) {
            continue;
        }
        if s.kategori.is_some() && u.kategori != s.kategori {
            continue;
        }
        if let Some(fp) = s.flatpak {
            if u.flatpak_mi() != fp {
                continue;
            }
        }
        if s.yalniz_kurulu && !k.kurulu_mu(u) {
            continue;
        }
        let p = puan(&kelimeler, &u.ara_ad, &u.ara_ek, &u.ara_ozet);
        if p > 0 || kelimeler.is_empty() {
            // Ekran görüntüsü ve simgesi olanlar biraz öne.
            let ek = (!u.ekranlar.is_empty()) as i32 * 3 + (u.simge_yerel.is_some() || u.simge_uzak.is_some()) as i32 * 2;
            puanli.push((p + ek, Sonuc::Uygulama(i)));
        }
    }
    if s.tum_paketler && s.flatpak != Some(true) && s.kategori.is_none() && !kelimeler.is_empty() {
        for (ad, p) in &k.paketler {
            if k.paket_uygulama.contains_key(ad) {
                continue;
            }
            if s.yalniz_kurulu && !k.kurulu.contains_key(ad) {
                continue;
            }
            let n = puan(&kelimeler, &katla(ad), "", &katla(&p.ozet));
            if n > 0 {
                // Kütüphane/hata ayıklama paketleri sona.
                let ceza = if ad.starts_with("lib") || ad.ends_with("-dev") || ad.ends_with("-dbgsym") || ad.ends_with("-doc") { 25 } else { 0 };
                puanli.push((n - 10 - ceza, Sonuc::Paket(ad.clone())));
            }
        }
    }
    puanli.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| sira_adi(k, &a.1).cmp(sira_adi(k, &b.1))));
    puanli.truncate(sinir);
    puanli.into_iter().map(|(_, s)| s).collect()
}

fn sira_adi<'a>(k: &'a Katalog, s: &'a Sonuc) -> &'a str {
    match s {
        Sonuc::Uygulama(i) => &k.uygulamalar[*i].ara_ad,
        Sonuc::Paket(a) => a,
    }
}

fn puan(kelimeler: &[&str], ad: &str, ek: &str, ozet: &str) -> i32 {
    let mut toplam = 0;
    for w in kelimeler {
        let p = if ad == *w {
            100
        } else if ad.starts_with(w) {
            80
        } else if ad.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(w)) {
            65
        } else if ad.contains(w) {
            50
        } else if ek.split(|c: char| !c.is_alphanumeric() && c != '-').any(|p| p == *w) {
            45
        } else if ek.contains(w) {
            30
        } else if ozet.contains(w) {
            15
        } else {
            return 0;
        };
        toplam += p;
    }
    toplam
}

/// Bayt boyunu okunur yazar (Türkçe ondalık virgül).
pub fn boyut_yazi(b: u64) -> String {
    let b = b as f64;
    let (v, birim) = if b >= 1e9 {
        (b / 1e9, "GB")
    } else if b >= 1e6 {
        (b / 1e6, "MB")
    } else if b >= 1e3 {
        (b / 1e3, "kB")
    } else {
        return format!("{} B", b as u64);
    };
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {birim}", s.replace('.', ","))
}

#[cfg(test)]
mod testler {
    use super::*;

    #[test]
    fn katlama() {
        assert_eq!(katla("İnternet Şüphe ĞÇÖ"), "internet suphe gco");
        assert_eq!(katla("IŞIK"), "isik");
    }

    #[test]
    fn puanlama() {
        assert!(puan(&["krita"], "krita", "", "") > puan(&["krita"], "kritaa", "", ""));
        assert_eq!(puan(&["yok"], "krita", "boya", "çizim"), 0);
        assert!(puan(&["boya"], "krita", "boya", "") > 0);
        assert!(puan(&["kri", "boy"], "krita", "boya", "") > 0);
    }

    #[test]
    fn kategori_esleme() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(Kategori::bul(&v(&["Education", "Game"])), Some(Kategori::Oyun));
        assert_eq!(Kategori::bul(&v(&["Graphics", "Education", "Math"])), Some(Kategori::Egitim));
        assert_eq!(Kategori::bul(&v(&["Network", "WebBrowser"])), Some(Kategori::Internet));
        assert_eq!(Kategori::bul(&v(&["X-Foo"])), None);
    }

    #[test]
    fn boyutlar() {
        assert_eq!(boyut_yazi(1_234_567), "1,2 MB");
        assert_eq!(boyut_yazi(512), "512 B");
        assert_eq!(boyut_yazi(250_000_000), "250 MB");
    }
}
