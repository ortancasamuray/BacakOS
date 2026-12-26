//! Metin belgesindeki tablo (çizelge): model, işlemler, yerleşim ve çizim.
//!
//! Tablo belgede tek bir blok paragraftır ([`BlokTuru::Tablo`]). Hücreler
//! kendi paragraflarını taşır; Yazıt tabloyu bütün olarak bir resme çizer,
//! hücrelerin yerini de arayüze verir. Hücre yazısı arayüzde hücrenin
//! üstüne açılan bir yazı kutusuyla düzenlenir.
//!
//! Izgara: `sutunlar` her sütunun genişliği (twip). Bir satırın hücreleri
//! soldan sağa sütunları kaplar; `yayilim` yatay birleşim (DOCX `gridSpan`),
//! `dikey` dikey birleşim (DOCX `vMerge`): `Bas` birleşimin üstü, `Devam`
//! altındaki hücreler (içerikleri yok sayılır).

use bacak_sdk::dil::{tr, trf};
use std::rc::Rc;

use crate::belge::{Bicim, BlokTuru, Dilim, Iz, IzTuru, Paragraf, Tur, TWIP};
use crate::duzen;

/// Dikey birleşimdeki yer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Birlesim {
    #[default]
    Yok,
    Bas,
    Devam,
}

/// Tablonun çizgileri.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kenarlik {
    /// Bütün iç ve dış çizgiler.
    #[default]
    Hepsi,
    /// Yalnız dış çerçeve.
    Dis,
    /// Yalnız yatay çizgiler (üst, alt ve satır araları).
    Yatay,
    Yok,
}

impl Kenarlik {
    pub fn sira(self) -> i32 {
        match self {
            Kenarlik::Hepsi => 0,
            Kenarlik::Dis => 1,
            Kenarlik::Yatay => 2,
            Kenarlik::Yok => 3,
        }
    }

    pub fn sira_ile(i: i32) -> Kenarlik {
        match i {
            1 => Kenarlik::Dis,
            2 => Kenarlik::Yatay,
            3 => Kenarlik::Yok,
            _ => Kenarlik::Hepsi,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hucre {
    /// En az bir paragraf.
    pub paragraflar: Vec<Paragraf>,
    /// Kapladığı sütun sayısı (en az 1).
    pub yayilim: u16,
    pub dikey: Birlesim,
    /// Dolgu rengi (RGB).
    pub dolgu: Option<u32>,
    /// Özgün `w:tcPr` çocukları (ad, XML): Yazıt'ın bilmediği özellikler korunur.
    pub ozgun_pr: Vec<(String, String)>,
}

impl Hucre {
    pub fn bos() -> Hucre {
        Hucre { paragraflar: vec![Paragraf::default()], yayilim: 1, ..Default::default() }
    }

    fn yayilim(&self) -> usize {
        self.yayilim.max(1) as usize
    }

    /// Hücrenin yazısı: paragraflar satır satır.
    pub fn metin(&self) -> String {
        self.paragraflar.iter().map(|p| p.metin.as_str()).collect::<Vec<_>>().join("\n")
    }

    fn bos_mu(&self) -> bool {
        self.paragraflar.iter().all(|p| p.metin.trim().is_empty())
    }

    /// Silinmiş metin çıkarılmış yazı (düzenleme kutusunda görünen).
    pub fn gorunen_metin(&self) -> String {
        self.paragraflar.iter().map(|p| p.gorunen_metin()).collect::<Vec<_>>().join("\n")
    }

    pub fn izli_mi(&self) -> bool {
        self.paragraflar.iter().any(|p| p.izli_mi())
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Satir {
    pub hucreler: Vec<Hucre>,
    /// Özgün `w:trPr` çocukları.
    pub ozgun_pr: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tablo {
    /// Sütun genişlikleri (twip).
    pub sutunlar: Vec<u32>,
    pub satirlar: Vec<Satir>,
    pub kenarlik: Kenarlik,
    /// Okunduğundaki kenarlık (değişmediyse özgün tanım korunur); yeni tabloda `None`.
    pub okunan_kenarlik: Option<Kenarlik>,
    /// İlk satır başlık: her sayfada yinelenir, zeminli ve kalın.
    pub baslik: bool,
    /// Özgün `w:tblPr` çocukları.
    pub ozgun_pr: Vec<(String, String)>,
    /// Okunduğundan beri değişti mi (değişmeyen tablo özgün XML'iyle yazılır).
    pub degisti: bool,
}

/// Başlık satırının öntanımlı zemini.
pub const BASLIK_ZEMINI: u32 = 0xE7EEF8;

/// Hücre iç boşluğu (mantıksal piksel, yakınlık 1): yanlar ve üst/alt.
const PAY_YAN: f32 = 7.2;
const PAY_UST: f32 = 3.0;

/// Twip sütun genişliği → mantıksal piksel.
fn px(twip: u32) -> f32 {
    twip as f32 / TWIP
}

impl Tablo {
    /// `satir` × `sutun` boş tablo; sütunlar `en` (twip) genişliği eşit paylaşır.
    pub fn yeni(satir: usize, sutun: usize, en: u32) -> Tablo {
        let (satir, sutun) = (satir.max(1), sutun.max(1));
        let w = (en / sutun as u32).max(300);
        Tablo {
            sutunlar: vec![w; sutun],
            satirlar: (0..satir).map(|_| Satir { hucreler: (0..sutun).map(|_| Hucre::bos()).collect(), ozgun_pr: Vec::new() }).collect(),
            degisti: true,
            ..Default::default()
        }
    }

    /// Metin satırlarından (hücreler sekmeyle ayrılmış) tablo.
    pub fn metinden(satirlar: &[Vec<String>], en: u32) -> Tablo {
        let sutun = satirlar.iter().map(Vec::len).max().unwrap_or(1).max(1);
        let mut t = Tablo::yeni(satirlar.len().max(1), sutun, en);
        for (r, s) in satirlar.iter().enumerate() {
            for (k, h) in s.iter().enumerate() {
                t.satirlar[r].hucreler[k].paragraflar = h.split('\n').map(Paragraf::yeni).collect();
            }
        }
        t
    }

    pub fn sutun_sayisi(&self) -> usize {
        self.sutunlar.len()
    }

    /// Satırdaki hücrelerin ilk sütunu.
    pub fn baslangiclar(&self, r: usize) -> Vec<usize> {
        let mut c = 0;
        self.satirlar[r]
            .hucreler
            .iter()
            .map(|h| {
                let b = c;
                c += h.yayilim();
                b
            })
            .collect()
    }

    /// `r` satırında `c` sütununu kaplayan hücrenin sırası.
    pub fn sutundaki(&self, r: usize, c: usize) -> Option<usize> {
        let mut bas = 0;
        for (k, h) in self.satirlar.get(r)?.hucreler.iter().enumerate() {
            if c < bas + h.yayilim() {
                return Some(k);
            }
            bas += h.yayilim();
        }
        None
    }

    /// Dikey birleşimin üst hücresi (r, k): `Devam` hücresinde yukarı çıkar.
    pub fn birlesim_basi(&self, mut r: usize, k: usize) -> (usize, usize) {
        let c = self.baslangiclar(r).get(k).copied().unwrap_or(0);
        let mut kk = k;
        while r > 0 && self.satirlar[r].hucreler.get(kk).is_some_and(|h| h.dikey == Birlesim::Devam) {
            match self.sutundaki(r - 1, c) {
                Some(u) if self.baslangiclar(r - 1)[u] == c => {
                    r -= 1;
                    kk = u;
                }
                _ => break,
            }
        }
        (r, kk)
    }

    /// Dikey birleşimin son satırı (`Bas` hücresinden aşağı).
    pub fn birlesim_sonu(&self, r: usize, k: usize) -> usize {
        let c = self.baslangiclar(r).get(k).copied().unwrap_or(0);
        let span = self.satirlar[r].hucreler.get(k).map_or(1, Hucre::yayilim);
        let mut son = r;
        if self.satirlar[r].hucreler.get(k).is_none_or(|h| h.dikey == Birlesim::Yok) {
            return r;
        }
        while son + 1 < self.satirlar.len() {
            let Some(a) = self.sutundaki(son + 1, c) else { break };
            let h = &self.satirlar[son + 1].hucreler[a];
            if self.baslangiclar(son + 1)[a] != c || h.yayilim() != span || h.dikey != Birlesim::Devam {
                break;
            }
            son += 1;
        }
        son
    }

    /// Tutarsızlıkları giderir: boş hücreye paragraf, sahipsiz `Devam` → `Yok`,
    /// devamı olmayan `Bas` → `Yok`, eksik sütun genişlikleri.
    pub fn duzelt(&mut self) {
        let gerek = self.satirlar.iter().map(|s| s.hucreler.iter().map(Hucre::yayilim).sum::<usize>()).max().unwrap_or(1).max(1);
        while self.sutunlar.len() < gerek {
            let w = self.sutunlar.last().copied().unwrap_or(1440);
            self.sutunlar.push(w);
        }
        for s in &mut self.satirlar {
            for h in &mut s.hucreler {
                if h.paragraflar.is_empty() {
                    h.paragraflar.push(Paragraf::default());
                }
                h.yayilim = h.yayilim.max(1);
            }
        }
        for r in 0..self.satirlar.len() {
            let baslar = self.baslangiclar(r);
            for k in 0..self.satirlar[r].hucreler.len() {
                let (c, span) = (baslar[k], self.satirlar[r].hucreler[k].yayilim());
                let ust_uyar = r > 0
                    && self.sutundaki(r - 1, c).is_some_and(|u| {
                        let h = &self.satirlar[r - 1].hucreler[u];
                        self.baslangiclar(r - 1)[u] == c && h.yayilim() == span && h.dikey != Birlesim::Yok
                    });
                let alt_uyar = r + 1 < self.satirlar.len()
                    && self.sutundaki(r + 1, c).is_some_and(|a| {
                        let h = &self.satirlar[r + 1].hucreler[a];
                        self.baslangiclar(r + 1)[a] == c && h.yayilim() == span && h.dikey == Birlesim::Devam
                    });
                let h = &mut self.satirlar[r].hucreler[k];
                match h.dikey {
                    Birlesim::Devam if !ust_uyar => h.dikey = if alt_uyar { Birlesim::Bas } else { Birlesim::Yok },
                    Birlesim::Bas if !alt_uyar => h.dikey = Birlesim::Yok,
                    _ => {}
                }
            }
        }
    }

    // ------------------------------------------------------------ işlemler

    /// `r` satırının üstüne/altına aynı yapıda boş satır.
    pub fn satir_ekle(&mut self, r: usize, alta: bool) {
        let r = r.min(self.satirlar.len().saturating_sub(1));
        let yer = if alta { r + 1 } else { r };
        let hucreler = self.satirlar.get(r).map_or_else(Vec::new, |s| {
            s.hucreler
                .iter()
                .map(|h| {
                    let mut y = Hucre::bos();
                    y.yayilim = h.yayilim;
                    y.dolgu = h.dolgu;
                    // Birleşimin içine eklenen satır birleşime katılır.
                    let ic = (alta && matches!(h.dikey, Birlesim::Bas | Birlesim::Devam)) || (!alta && h.dikey == Birlesim::Devam);
                    if ic {
                        y.dikey = Birlesim::Devam;
                    }
                    y
                })
                .collect()
        });
        let ozgun_pr = self.satirlar.get(r).map(|s| s.ozgun_pr.iter().filter(|(ad, _)| ad != "tblHeader").cloned().collect()).unwrap_or_default();
        self.satirlar.insert(yer, Satir { hucreler, ozgun_pr });
        self.duzelt();
        self.degisti = true;
    }

    /// `c` sütununun soluna/sağına boş sütun; genişlik `c`'ninkinin yarısıyla paylaşılır.
    pub fn sutun_ekle(&mut self, c: usize, saga: bool) {
        let c = c.min(self.sutunlar.len().saturating_sub(1));
        let yer = if saga { c + 1 } else { c };
        let yarim = (self.sutunlar[c] / 2).max(300);
        self.sutunlar[c] = (self.sutunlar[c] - yarim.min(self.sutunlar[c] / 2)).max(300);
        self.sutunlar.insert(yer, yarim);
        for r in 0..self.satirlar.len() {
            let baslar = self.baslangiclar(r);
            // Yeni sütunun yerindeki hücre: yayılımı yeri kapsıyorsa genişler.
            let mut eklendi = false;
            for (k, &b) in baslar.iter().enumerate() {
                let span = self.satirlar[r].hucreler[k].yayilim();
                if yer > b && yer < b + span {
                    self.satirlar[r].hucreler[k].yayilim += 1;
                    eklendi = true;
                    break;
                }
            }
            if !eklendi {
                let k = baslar.iter().position(|&b| b >= yer).unwrap_or(baslar.len());
                let komsu = self.satirlar[r].hucreler.get(if saga { k.saturating_sub(1) } else { k }).map(|h| (h.dikey, h.dolgu));
                let mut h = Hucre::bos();
                if let Some((d, dolgu)) = komsu {
                    h.dikey = d;
                    h.dolgu = dolgu;
                }
                self.satirlar[r].hucreler.insert(k, h);
            }
        }
        self.duzelt();
        self.degisti = true;
    }

    pub fn satir_sil(&mut self, r: usize) -> bool {
        if self.satirlar.len() <= 1 || r >= self.satirlar.len() {
            return false;
        }
        // Silinen satır birleşimin üstüyse içerik ve "baş" alttakine geçer.
        let baslar = self.baslangiclar(r);
        for (k, b) in baslar.into_iter().enumerate() {
            if self.satirlar[r].hucreler[k].dikey != Birlesim::Bas || r + 1 >= self.satirlar.len() {
                continue;
            }
            if let Some(a) = self.sutundaki(r + 1, b) {
                let ust = std::mem::take(&mut self.satirlar[r].hucreler[k].paragraflar);
                let h = &mut self.satirlar[r + 1].hucreler[a];
                if h.dikey == Birlesim::Devam {
                    h.dikey = Birlesim::Bas;
                    h.paragraflar = ust;
                }
            }
        }
        self.satirlar.remove(r);
        self.duzelt();
        self.degisti = true;
        true
    }

    pub fn sutun_sil(&mut self, c: usize) -> bool {
        if self.sutunlar.len() <= 1 || c >= self.sutunlar.len() {
            return false;
        }
        for r in 0..self.satirlar.len() {
            if let Some(k) = self.sutundaki(r, c) {
                let h = &mut self.satirlar[r].hucreler[k];
                if h.yayilim() > 1 {
                    h.yayilim -= 1;
                } else {
                    self.satirlar[r].hucreler.remove(k);
                }
            }
        }
        self.sutunlar.remove(c);
        self.satirlar.retain(|s| !s.hucreler.is_empty());
        if self.satirlar.is_empty() {
            return false;
        }
        self.duzelt();
        self.degisti = true;
        true
    }

    /// Hücreyi sağındakiyle birleştirir (içerikler alt alta).
    pub fn birlestir_sag(&mut self, r: usize, k: usize) -> bool {
        let Some(s) = self.satirlar.get(r) else { return false };
        let (Some(a), Some(b)) = (s.hucreler.get(k), s.hucreler.get(k + 1)) else { return false };
        if a.dikey != Birlesim::Yok || b.dikey != Birlesim::Yok {
            return false;
        }
        let b = self.satirlar[r].hucreler.remove(k + 1);
        let a = &mut self.satirlar[r].hucreler[k];
        a.yayilim += b.yayilim.max(1);
        icerik_kat(a, b.paragraflar);
        self.degisti = true;
        true
    }

    /// Hücreyi (dikey birleşimiyse birleşimi) altındakiyle birleştirir.
    pub fn birlestir_alt(&mut self, r: usize, k: usize) -> bool {
        let (r0, k0) = self.birlesim_basi(r, k);
        let son = self.birlesim_sonu(r0, k0);
        if son + 1 >= self.satirlar.len() {
            return false;
        }
        let c = self.baslangiclar(r0)[k0];
        let span = self.satirlar[r0].hucreler[k0].yayilim();
        let Some(a) = self.sutundaki(son + 1, c) else { return false };
        {
            let h = &self.satirlar[son + 1].hucreler[a];
            if self.baslangiclar(son + 1)[a] != c || h.yayilim() != span || h.dikey == Birlesim::Bas {
                return false;
            }
        }
        let alt = std::mem::take(&mut self.satirlar[son + 1].hucreler[a].paragraflar);
        self.satirlar[son + 1].hucreler[a].paragraflar = vec![Paragraf::default()];
        self.satirlar[son + 1].hucreler[a].dikey = Birlesim::Devam;
        let bas = &mut self.satirlar[r0].hucreler[k0];
        bas.dikey = Birlesim::Bas;
        icerik_kat(bas, alt);
        self.degisti = true;
        true
    }

    /// Birleşimi çözer: yatay birleşim tek sütunlara, dikey birleşim satırlara ayrılır.
    pub fn coz(&mut self, r: usize, k: usize) -> bool {
        let (r0, k0) = self.birlesim_basi(r, k);
        let son = self.birlesim_sonu(r0, k0);
        let c = self.baslangiclar(r0)[k0];
        let mut oldu = false;
        for rr in r0..=son {
            let Some(kk) = self.sutundaki(rr, c) else { continue };
            let h = &mut self.satirlar[rr].hucreler[kk];
            if h.dikey != Birlesim::Yok {
                h.dikey = Birlesim::Yok;
                oldu = true;
            }
            let fazla = h.yayilim() - 1;
            if fazla > 0 {
                h.yayilim = 1;
                let dolgu = h.dolgu;
                for _ in 0..fazla {
                    let mut y = Hucre::bos();
                    y.dolgu = dolgu;
                    self.satirlar[rr].hucreler.insert(kk + 1, y);
                }
                oldu = true;
            }
        }
        if oldu {
            self.duzelt();
            self.degisti = true;
        }
        oldu
    }

    pub fn dolgu(&mut self, r: usize, k: usize, renk: Option<u32>) {
        if let Some(h) = self.satirlar.get_mut(r).and_then(|s| s.hucreler.get_mut(k)) {
            h.dolgu = renk;
            self.degisti = true;
        }
    }

    pub fn kenarlik_koy(&mut self, k: Kenarlik) {
        self.kenarlik = k;
        self.degisti = true;
    }

    /// Başlık satırını açar/kapatır; ilk satırın yazısı kalınlaşır.
    pub fn baslik_koy(&mut self, acik: bool) {
        self.baslik = acik;
        if let Some(s) = self.satirlar.first_mut() {
            for h in &mut s.hucreler {
                if acik && h.dolgu.is_none() {
                    h.dolgu = Some(BASLIK_ZEMINI);
                } else if !acik && h.dolgu == Some(BASLIK_ZEMINI) {
                    h.dolgu = None;
                }
                for p in &mut h.paragraflar {
                    p.duzelt();
                    for d in &mut p.dilimler {
                        d.bicim.kalin = acik.then_some(true);
                    }
                }
            }
        }
        self.degisti = true;
    }

    /// Bütün sütunlar eşit genişlikte (toplam korunur).
    pub fn sutunlari_esitle(&mut self) {
        let n = self.sutunlar.len().max(1) as u32;
        let toplam: u32 = self.sutunlar.iter().sum();
        self.sutunlar = vec![(toplam / n).max(300); n as usize];
        self.degisti = true;
    }

    /// Sütun genişliğini `fark` twip değiştirir (komşu sütun telafi eder).
    pub fn sutun_genislet(&mut self, c: usize, fark: i32) {
        let n = self.sutunlar.len();
        if c >= n {
            return;
        }
        let komsu = if c + 1 < n { c + 1 } else if c > 0 { c - 1 } else { return };
        let yeni = (self.sutunlar[c] as i32 + fark).max(400);
        let ver = yeni - self.sutunlar[c] as i32;
        let k = self.sutunlar[komsu] as i32 - ver;
        if k < 400 {
            return;
        }
        self.sutunlar[c] = yeni as u32;
        self.sutunlar[komsu] = k as u32;
        self.degisti = true;
    }

    pub fn hucre(&self, r: usize, k: usize) -> Option<&Hucre> {
        self.satirlar.get(r)?.hucreler.get(k)
    }

    /// Hücre yazısını değiştirir; satırlar paragraf olur, biçim ilk dilimden.
    pub fn hucre_metni_koy(&mut self, r: usize, k: usize, metin: &str) -> bool {
        let Some(h) = self.satirlar.get_mut(r).and_then(|s| s.hucreler.get_mut(k)) else { return false };
        if h.metin() == metin {
            return false;
        }
        h.paragraflar = metinden(&h.paragraflar, metin);
        self.degisti = true;
        true
    }

    /// Hücre yazısını izli değiştirir (izleme açık ya da hücrede iz var):
    /// görünen yazıyla fark işaretlenir. `izler` yoksa fark doğrudan uygulanır.
    pub fn hucre_metni_izli(&mut self, r: usize, k: usize, metin: &str, izler: Option<&(Rc<Iz>, Rc<Iz>)>) -> bool {
        let Some(h) = self.satirlar.get_mut(r).and_then(|s| s.hucreler.get_mut(k)) else { return false };
        if h.gorunen_metin() == metin {
            return false;
        }
        h.paragraflar = izli_duzenle(&h.paragraflar, metin, izler);
        self.degisti = true;
        true
    }

    pub fn izli_mi(&self) -> bool {
        self.satirlar.iter().flat_map(|s| &s.hucreler).any(Hucre::izli_mi)
    }

    /// Hücrelerdeki bütün izleri kabul/ret eder.
    pub fn izleri_coz(&mut self, kabul: bool) -> bool {
        let mut degisti = false;
        for h in self.satirlar.iter_mut().flat_map(|s| s.hucreler.iter_mut()) {
            for p in &mut h.paragraflar {
                let n = p.metin.len();
                degisti |= p.izleri_coz(0..n, kabul);
                degisti |= p.par_izi_coz(kabul);
            }
            for i in (0..h.paragraflar.len()).rev() {
                let Some(iz) = h.paragraflar[i].isaret.take() else { continue };
                degisti = true;
                if (iz.tur == IzTuru::Silme) == kabul && i + 1 < h.paragraflar.len() {
                    let sonraki = h.paragraflar.remove(i + 1);
                    h.paragraflar[i].sona_ekle(&sonraki);
                    h.paragraflar[i].isaret = sonraki.isaret.clone();
                }
            }
        }
        if degisti {
            self.degisti = true;
        }
        degisti
    }

    /// Tablonun düz metni: hücreler sekmeyle, satırlar satır sonuyla.
    pub fn duz_metin(&self) -> Vec<String> {
        self.satirlar
            .iter()
            .map(|s| s.hucreler.iter().filter(|h| h.dikey != Birlesim::Devam).map(|h| h.metin().replace('\n', " ")).collect::<Vec<_>>().join("\t"))
            .collect()
    }

    /// Paragrafın metni: dolu hücreler " · " ile (arama, sayaç).
    pub fn onizleme(&self) -> String {
        self.satirlar
            .iter()
            .flat_map(|s| s.hucreler.iter())
            .filter(|h| h.dikey != Birlesim::Devam)
            .map(|h| h.metin().replace('\n', " "))
            .filter(|m| !m.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Önizleme/etiket metni (arama, gezinti).
    pub fn ozet(&self) -> String {
        trf("Tablo · {}×{}", &[&self.satirlar.len(), &self.sutun_sayisi()])
    }
}

/// `b` paragraflarını (boş değilse) `a`'nın sonuna ekler.
fn icerik_kat(a: &mut Hucre, b: Vec<Paragraf>) {
    let b_bos = b.iter().all(|p| p.metin.trim().is_empty());
    if b_bos {
        return;
    }
    if a.bos_mu() {
        a.paragraflar = b;
    } else {
        a.paragraflar.extend(b);
    }
}

/// Düz yazıdan hücre paragrafları: satır başına paragraf, biçim ve paragraf
/// özellikleri aynı sıradaki eski paragraftan (yoksa sonuncudan).
pub fn metinden(eski: &[Paragraf], metin: &str) -> Vec<Paragraf> {
    metin
        .split('\n')
        .enumerate()
        .map(|(i, satir)| match eski.get(i).or(eski.last()) {
            Some(o) if o.metin == satir => o.clone(),
            Some(o) => {
                let mut bicim: Bicim = o.dilimler.first().map(|d| d.bicim.clone()).unwrap_or_default();
                bicim.alan = None;
                bicim.kopru = None;
                Paragraf {
                    metin: satir.to_string(),
                    dilimler: vec![Dilim { uzunluk: satir.len(), bicim }],
                    stil: o.stil,
                    hiza: o.hiza,
                    aralik: o.aralik,
                    ozgun: o.ozgun.first().cloned().into_iter().collect(),
                    ..Default::default()
                }
            }
            None => Paragraf::yeni(satir),
        })
        .collect()
}

/// Görünen konum (silinmemiş yazıda bayt) → paragraftaki bayt. `sonra`:
/// sınırdaki silinmiş metnin ardına.
fn gorunenden(p: &Paragraf, mut kalan: usize, sonra: bool) -> usize {
    for (r, bc) in p.araliklar() {
        if bc.iz.as_ref().is_some_and(|i| i.tur == IzTuru::Silme) {
            continue;
        }
        if kalan < r.len() || (!sonra && kalan == r.len()) {
            return r.start + kalan;
        }
        kalan -= r.len();
    }
    p.metin.len()
}

/// Hücre paragraflarında görünen yazıdaki fark: ortak baş ve son dışında
/// kalan eski yazı silinir (izliyse işaretlenir), yenisi eklenir.
pub fn izli_duzenle(eski: &[Paragraf], yeni: &str, izler: Option<&(Rc<Iz>, Rc<Iz>)>) -> Vec<Paragraf> {
    let mut ps: Vec<Paragraf> = if eski.is_empty() { vec![Paragraf::default()] } else { eski.to_vec() };
    let gorunen: Vec<String> = ps.iter().map(|p| p.gorunen_metin()).collect();
    let v = gorunen.join("\n");
    let bas = v.chars().zip(yeni.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    let son = v[bas..].chars().rev().zip(yeni[bas..].chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    let (v_son, y_son) = (v.len() - son, yeni.len() - son);
    // Görünen yazıdaki konum → (paragraf, bayt).
    let konum = |ps: &[Paragraf], mut off: usize, sonra: bool| -> (usize, usize) {
        for (k, g) in gorunen.iter().enumerate() {
            if off <= g.len() {
                return (k, gorunenden(&ps[k], off, sonra));
            }
            off -= g.len() + 1;
        }
        let k = ps.len() - 1;
        (k, ps[k].metin.len())
    };
    let (mut ip, mut ib) = konum(&ps, bas, true);
    if v_son > bas {
        let (ap, ab) = konum(&ps, bas, false);
        let (bp, bb) = konum(&ps, v_son, false);
        match izler {
            Some((_, silme)) => {
                #[allow(clippy::needless_range_loop)]
                for k in ap..=bp {
                    let s = if k == ap { ab } else { 0 };
                    let e = if k == bp { bb } else { ps[k].metin.len() };
                    let yeni_son = ps[k].izli_sil(s..e, silme);
                    if k == bp {
                        (ip, ib) = (k, yeni_son);
                    }
                    if k < bp {
                        ps[k].isaret = Some(silme.clone());
                    }
                }
            }
            None => {
                for k in (ap..=bp).rev() {
                    let s = if k == ap { ab } else { 0 };
                    let e = if k == bp { bb } else { ps[k].metin.len() };
                    ps[k].aralik_sil(s..e);
                }
                for k in (ap..bp).rev() {
                    let alt = ps.remove(k + 1);
                    ps[k].sona_ekle(&alt);
                    ps[k].isaret = alt.isaret.clone();
                }
                (ip, ib) = (ap, ab);
            }
        }
    }
    let eklenen = &yeni[bas..y_son];
    for (n, parca) in eklenen.split('\n').enumerate() {
        if n > 0 {
            let (mut ilk, ikinci) = crate::belge::bol(&ps[ip], ib);
            if let Some((ekleme, _)) = izler {
                ilk.isaret = Some(ekleme.clone());
            }
            ps[ip] = ilk;
            ps.insert(ip + 1, ikinci);
            (ip, ib) = (ip + 1, 0);
        }
        if !parca.is_empty() {
            let mut bicim = ps[ip].yazma_bicimi(ib);
            bicim.iz = izler.map(|(e, _)| e.clone());
            bicim.bicim_izi = None;
            ps[ip].araya(ib, parca, &bicim);
            ib += parca.len();
        }
    }
    ps
}

/// Tablo bloğu paragrafı.
pub fn paragraf(t: Tablo) -> Paragraf {
    let mut p = Paragraf { tur: Tur::Blok, blok: BlokTuru::Tablo, etiket: t.ozet(), ..Default::default() };
    p.metin = t.onizleme();
    p.tablo = Some(Rc::new(t));
    p.duzelt();
    p
}

/// Tablo paragrafının tablosunu değiştirip paragrafı yeniler (etiket, metin).
pub fn guncelle(p: &mut Paragraf, t: Tablo) {
    p.etiket = t.ozet();
    p.metin = t.onizleme();
    p.tablo = Some(Rc::new(t));
    p.duzelt();
}

// ---------------------------------------------------------------- yerleşim

/// Hücrenin yeri (mantıksal piksel, yakınlık dahil).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HucreKutu {
    pub satir: usize,
    pub hucre: usize,
    pub x: f32,
    pub y: f32,
    pub en: f32,
    pub boy: f32,
}

/// Dizilmiş tablo.
pub struct Yerlesim {
    pub en: f32,
    pub boy: f32,
    /// Satır sınırları (satır sayısı + 1).
    pub satir_y: Vec<f32>,
    /// Görünen hücreler (`Devam` hücreleri yok).
    pub kutular: Vec<HucreKutu>,
    yazilar: Vec<(usize, Vec<duzen::Dizim>)>,
    yakinlik: f32,
    ekran: f32,
}

fn hucre_gorunusu(p: &Paragraf) -> duzen::Gorunus {
    duzen::Gorunus { boy: duzen::stil_boyu(p.stil), renk: 0x1a1c22 }
}

/// Tabloyu `en` (mantıksal piksel, yakınlık 1) genişliğe dizer.
pub fn diz(t: &Tablo, en: f32, yakinlik: f32, ekran: f32) -> Yerlesim {
    let toplam: f32 = t.sutunlar.iter().map(|w| px(*w)).sum::<f32>().max(1.0);
    let sigdir = (en / toplam).min(1.0) * yakinlik;
    let mut sutun_x = vec![0.0f32];
    for w in &t.sutunlar {
        let son = *sutun_x.last().expect("ilk");
        sutun_x.push(son + px(*w) * sigdir);
    }
    let (pay_yan, pay_ust) = (PAY_YAN * yakinlik, PAY_UST * yakinlik);
    let en_az = (15.0 * 1.25 + 2.0 * PAY_UST) * yakinlik;

    // Hücre yazıları ve içerik yükseklikleri.
    let mut icerik: Vec<Vec<Option<(f32, Vec<duzen::Dizim>)>>> = Vec::with_capacity(t.satirlar.len());
    for (r, s) in t.satirlar.iter().enumerate() {
        let baslar = t.baslangiclar(r);
        let mut satir = Vec::with_capacity(s.hucreler.len());
        for (k, h) in s.hucreler.iter().enumerate() {
            if h.dikey == Birlesim::Devam {
                satir.push(None);
                continue;
            }
            let c = baslar[k];
            let son = (c + h.yayilim()).min(t.sutunlar.len());
            let w = sutun_x[son] - sutun_x[c.min(son)];
            let ic = (w - 2.0 * pay_yan).max(4.0);
            let dizimler: Vec<duzen::Dizim> = h
                .paragraflar
                .iter()
                .map(|p| {
                    let mut d = duzen::diz(p, hucre_gorunusu(p), ic, yakinlik, ekran);
                    d.dalgalar = crate::imla::hatalar(p);
                    d
                })
                .collect();
            let boy: f32 = dizimler.iter().map(|d| d.boy).sum();
            satir.push(Some((boy + 2.0 * pay_ust, dizimler)));
        }
        icerik.push(satir);
    }

    // Satır yükseklikleri: birleşmemiş hücreler; sonra dikey birleşimler son satırı uzatır.
    let mut yuks: Vec<f32> = t
        .satirlar
        .iter()
        .enumerate()
        .map(|(r, s)| {
            s.hucreler
                .iter()
                .enumerate()
                .filter(|(_, h)| h.dikey == Birlesim::Yok)
                .filter_map(|(k, _)| icerik[r][k].as_ref().map(|(b, _)| *b))
                .fold(en_az, f32::max)
        })
        .collect();
    for (r, s) in t.satirlar.iter().enumerate() {
        for (k, h) in s.hucreler.iter().enumerate() {
            if h.dikey != Birlesim::Bas {
                continue;
            }
            let son = t.birlesim_sonu(r, k);
            let gerek = icerik[r][k].as_ref().map_or(0.0, |(b, _)| *b);
            let var: f32 = yuks[r..=son].iter().sum();
            if gerek > var {
                yuks[son] += gerek - var;
            }
        }
    }
    let mut satir_y = vec![0.0f32];
    for y in &yuks {
        let son = *satir_y.last().expect("ilk");
        satir_y.push(son + y);
    }

    let mut kutular = Vec::new();
    let mut yazilar = Vec::new();
    for (r, satir) in icerik.into_iter().enumerate() {
        let baslar = t.baslangiclar(r);
        for (k, ic) in satir.into_iter().enumerate() {
            let Some((_, dizimler)) = ic else { continue };
            let h = &t.satirlar[r].hucreler[k];
            let c = baslar[k];
            let son_c = (c + h.yayilim()).min(t.sutunlar.len());
            let son_r = t.birlesim_sonu(r, k);
            kutular.push(HucreKutu {
                satir: r,
                hucre: k,
                x: sutun_x[c.min(son_c)],
                y: satir_y[r],
                en: sutun_x[son_c] - sutun_x[c.min(son_c)],
                boy: satir_y[son_r + 1] - satir_y[r],
            });
            yazilar.push((kutular.len() - 1, dizimler));
        }
    }
    Yerlesim {
        en: *sutun_x.last().expect("ilk"),
        boy: *satir_y.last().expect("ilk"),
        satir_y,
        kutular,
        yazilar,
        yakinlik,
        ekran,
    }
}

// ---------------------------------------------------------------- çizim

/// Önceden çarpılmış RGBA tuval.
struct Tuval {
    en: u32,
    boy: u32,
    veri: Vec<u8>,
}

impl Tuval {
    fn karistir(&mut self, x: i32, y: i32, renk: [u8; 4], alfa: u32) {
        if x < 0 || y < 0 || x >= self.en as i32 || y >= self.boy as i32 {
            return;
        }
        let a = alfa * renk[3] as u32 / 255;
        if a == 0 {
            return;
        }
        let i = ((y as usize) * (self.en as usize) + x as usize) * 4;
        let ters = 255 - a;
        for k in 0..3 {
            self.veri[i + k] = ((renk[k] as u32 * a + self.veri[i + k] as u32 * ters) / 255) as u8;
        }
        self.veri[i + 3] = (a + self.veri[i + 3] as u32 * ters / 255) as u8;
    }

    fn dikdortgen(&mut self, x: f32, y: f32, en: f32, boy: f32, renk: [u8; 4]) {
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        let x1 = (x + en).round().max(x0 as f32 + 1.0) as i32;
        let y1 = (y + boy).round().max(y0 as f32 + 1.0) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.karistir(xx, yy, renk, 255);
            }
        }
    }

    /// Kesik çizgi (kılavuz): yatay ya da dikey.
    fn kesik(&mut self, x: f32, y: f32, uzunluk: f32, yatay: bool, kalinlik: f32, renk: [u8; 4]) {
        let adim = (4.0 * kalinlik).max(3.0);
        let mut t = 0.0;
        while t < uzunluk {
            let l = adim.min(uzunluk - t);
            if yatay {
                self.dikdortgen(x + t, y, l, kalinlik, renk);
            } else {
                self.dikdortgen(x, y + t, kalinlik, l, renk);
            }
            t += 2.0 * adim;
        }
    }

    fn yapistir(&mut self, (en, boy, v): (u32, u32, Vec<u8>), x: i32, y: i32) {
        for ky in 0..boy {
            for kx in 0..en {
                let i = ((ky * en + kx) * 4) as usize;
                let a = v[i + 3] as u32;
                if a == 0 {
                    continue;
                }
                let (tx, ty) = (x + kx as i32, y + ky as i32);
                if tx < 0 || ty < 0 || tx >= self.en as i32 || ty >= self.boy as i32 {
                    continue;
                }
                let j = ((ty as usize) * (self.en as usize) + tx as usize) * 4;
                let ters = 255 - a;
                for c in 0..3 {
                    self.veri[j + c] = (v[i + c] as u32 + self.veri[j + c] as u32 * ters / 255).min(255) as u8;
                }
                self.veri[j + 3] = (a + self.veri[j + 3] as u32 * ters / 255) as u8;
            }
        }
    }
}

fn rgba(rgb: u32) -> [u8; 4] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255]
}

impl Yerlesim {
    /// Fiziksel pikselde çizer (önceden çarpılmış RGBA). `kilavuz`: çizgisiz
    /// tabloda hücre sınırları kesik çizgiyle gösterilir (ekranda; baskıda değil).
    pub fn piksel(&self, t: &Tablo, kilavuz: bool) -> (u32, u32, Vec<u8>) {
        let s = self.ekran;
        let cizgi = (self.yakinlik * s).round().max(1.0);
        let en = (self.en * s).ceil() as u32 + cizgi as u32;
        let boy = (self.boy * s).ceil() as u32 + cizgi as u32;
        let mut tv = Tuval { en, boy, veri: vec![0u8; (en as usize) * (boy as usize) * 4] };
        let (pay_yan, pay_ust) = (PAY_YAN * self.yakinlik * s, PAY_UST * self.yakinlik * s);

        // Dolgular.
        for k in &self.kutular {
            let h = &t.satirlar[k.satir].hucreler[k.hucre];
            if let Some(d) = h.dolgu {
                tv.dikdortgen(k.x * s, k.y * s, k.en * s, k.boy * s, duzen::zemin_rgba(d));
            }
        }
        // Yazılar.
        for (i, dizimler) in &self.yazilar {
            let k = self.kutular[*i];
            let mut y = k.y * s + pay_ust;
            for d in dizimler {
                tv.yapistir(d.piksel(), (k.x * s + pay_yan).round() as i32, y.round() as i32);
                y += d.boy * s;
            }
        }
        // Çizgiler.
        let renk = if duzen::koyu_mu() { rgba(0x9aa0aa) } else { rgba(0x404040) };
        let soluk = if duzen::koyu_mu() { rgba(0x4a505a) } else { rgba(0xc3c9d4) };
        let (gen, yuk) = (self.en * s, self.boy * s);
        let dis = |tv: &mut Tuval| {
            tv.dikdortgen(0.0, 0.0, gen + cizgi, cizgi, renk);
            tv.dikdortgen(0.0, yuk, gen + cizgi, cizgi, renk);
            tv.dikdortgen(0.0, 0.0, cizgi, yuk + cizgi, renk);
            tv.dikdortgen(gen, 0.0, cizgi, yuk + cizgi, renk);
        };
        match t.kenarlik {
            Kenarlik::Hepsi => {
                for k in &self.kutular {
                    let (x, y, w, h) = (k.x * s, k.y * s, k.en * s, k.boy * s);
                    tv.dikdortgen(x, y, w + cizgi, cizgi, renk);
                    tv.dikdortgen(x, y + h, w + cizgi, cizgi, renk);
                    tv.dikdortgen(x, y, cizgi, h + cizgi, renk);
                    tv.dikdortgen(x + w, y, cizgi, h + cizgi, renk);
                }
            }
            Kenarlik::Dis => dis(&mut tv),
            Kenarlik::Yatay => {
                for k in &self.kutular {
                    tv.dikdortgen(k.x * s, k.y * s, k.en * s + cizgi, cizgi, renk);
                }
                tv.dikdortgen(0.0, yuk, gen + cizgi, cizgi, renk);
            }
            Kenarlik::Yok => {}
        }
        if kilavuz && t.kenarlik != Kenarlik::Hepsi {
            for k in &self.kutular {
                let (x, y, w, h) = (k.x * s, k.y * s, k.en * s, k.boy * s);
                tv.kesik(x, y, w, true, cizgi.min(1.0 * s), soluk);
                tv.kesik(x, y + h, w, true, cizgi.min(1.0 * s), soluk);
                tv.kesik(x, y, h, false, cizgi.min(1.0 * s), soluk);
                tv.kesik(x + w, y, h, false, cizgi.min(1.0 * s), soluk);
            }
        }
        (en, boy, tv.veri)
    }

    pub fn ciz(&self, t: &Tablo) -> slint::Image {
        let (en, boy, veri) = self.piksel(t, true);
        let buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(&veri, en, boy);
        slint::Image::from_rgba8_premultiplied(buf)
    }

    /// Satırların alt sınırı (fiziksel piksel): sayfa bölünebilecek yerler.
    pub fn satir_kesimleri(&self, t: &Tablo) -> Vec<f32> {
        // Dikey birleşimin içinden bölünmesin.
        (1..self.satir_y.len())
            .filter(|&r| {
                let r = r - 1;
                !t.satirlar.get(r + 1).is_some_and(|s| s.hucreler.iter().any(|h| h.dikey == Birlesim::Devam))
            })
            .map(|r| self.satir_y[r] * self.ekran)
            .collect()
    }
}

/// Yeni tablonun öntanımlı genişliği (twip): metin alanı.
pub fn varsayilan_en() -> u32 {
    (crate::tasarim::metin_alani() * TWIP) as u32
}

// ---------------------------------------------------------------- arayüz

use crate::{durum, Uygulama};
use slint::ComponentHandle;

/// İmleçteki tablo paragrafı ve tablosu.
fn imlecteki() -> Option<(usize, Tablo)> {
    durum(|d| {
        let i = d.hucre.map(|h| h.0).filter(|&i| i == d.imlec.p).unwrap_or(d.imlec.p);
        let p = d.paragraflar.get(i)?;
        (p.blok == BlokTuru::Tablo).then(|| p.tablo.as_deref().cloned()).flatten().map(|t| (i, t))
    })
}

/// Seçili hücre (yoksa ilk hücre).
fn secili_hucre(i: usize, t: &Tablo) -> (usize, usize) {
    let (r, k) = durum(|d| d.hucre.filter(|h| h.0 == i).map_or((0, 0), |h| (h.1, h.2)));
    let r = r.min(t.satirlar.len().saturating_sub(1));
    let k = k.min(t.satirlar[r].hucreler.len().saturating_sub(1));
    t.birlesim_basi(r, k)
}

/// İmleç değişince Tablo sekmesi görünür/gizlenir; tablodan çıkınca düzenleme biter.
pub fn imlec_degisti(ui: &Uygulama) {
    let (tabloda, hucre) = durum(|d| {
        let tabloda = d.paragraflar.get(d.imlec.p).is_some_and(|p| p.blok == BlokTuru::Tablo);
        if !tabloda || d.hucre.is_some_and(|h| h.0 != d.imlec.p) {
            d.hucre = None;
        }
        (tabloda, d.hucre)
    });
    ui.set_tablo_secili(tabloda);
    if let Some((_, t)) = tabloda.then(imlecteki).flatten() {
        ui.set_tablo_baslik(t.baslik);
        ui.set_tablo_kenar(t.kenarlik.sira());
    }
    if hucre.is_none() {
        ui.set_tablo_par(-1);
        if !tabloda && ui.get_sekme() == 8 {
            ui.set_sekme(0);
        }
    }
}

/// Seçili hücrenin yerini ve (istenirse) yazısını arayüze verir.
fn hucre_goster(ui: &Uygulama, yaziyi_koy: bool) {
    let Some((i, r, k)) = durum(|d| d.hucre) else {
        ui.set_tablo_par(-1);
        return;
    };
    let Some((t, en, yakinlik, ekran)) = durum(|d| d.paragraflar.get(i).and_then(|p| p.tablo.as_deref().cloned()).map(|t| (t, crate::metin_eni(&d.paragraflar[i]), d.yakinlik, d.ekran))) else {
        return;
    };
    let y = diz(&t, en, yakinlik, ekran);
    let Some(kutu) = y.kutular.iter().find(|b| b.satir == r && b.hucre == k) else { return };
    ui.set_hucre_x(kutu.x);
    ui.set_hucre_y(kutu.y);
    ui.set_hucre_en(kutu.en);
    ui.set_hucre_boy(kutu.boy);
    ui.set_hucre_satir(r as i32);
    ui.set_hucre_no(k as i32);
    if yaziyi_koy {
        let h = &t.satirlar[r].hucreler[k];
        let p0 = h.paragraflar.first();
        ui.set_hucre_metin(h.gorunen_metin().into());
        ui.set_hucre_punto(p0.map_or(15.0, |p| p.dilimler.first().and_then(|d| d.bicim.punto).map_or(duzen::stil_boyu(p.stil), |v| v as f32 * 2.0 / 3.0)));
        ui.set_hucre_kalin(p0.is_some_and(|p| p.dilimler.first().is_some_and(|d| d.bicim.kalin_mi(p.stil))));
        ui.set_hucre_hiza(p0.map_or(0, |p| p.hiza.sira()));
        ui.set_hucre_dolgu(slint::Color::from_argb_encoded(0xff000000 | h.dolgu.unwrap_or(if duzen::koyu_mu() { 0x1e2127 } else { 0xffffff })));
        ui.set_hucre_surum(ui.get_hucre_surum().wrapping_add(1));
    }
    ui.set_tablo_par(i as i32);
}

pub fn sec(ui: &Uygulama, i: i32, r: i32, k: i32) {
    let (Ok(i), Ok(r), Ok(k)) = (usize::try_from(i), usize::try_from(r), usize::try_from(k)) else { return };
    if durum(|d| d.koruma.is_some()) {
        crate::bildir(ui, tr("Belge korumalı: düzenlemek için Koruma sekmesinden “Korumayı kaldır”ı seçin."));
        return;
    }
    let ok = durum(|d| {
        let var = d.paragraflar.get(i).and_then(|p| p.tablo.as_ref()).is_some_and(|t| t.hucre(r, k).is_some());
        if var {
            d.imlec = crate::yazim::Konum { p: i, b: 0 };
            d.capa = d.imlec;
            d.hucre = Some((i, r, k));
        }
        var
    });
    if !ok {
        return;
    }
    crate::yazim::imleci_goster(ui);
    hucre_goster(ui, true);
}

/// Hücre yazı kutusu değişti.
pub fn yaz(ui: &Uygulama, metin: &str) {
    let Some((i, r, k)) = durum(|d| d.hucre) else { return };
    let Some(mut p) = durum(|d| d.paragraflar.get(i).cloned()) else { return };
    let Some(mut t) = p.tablo.as_deref().cloned() else { return };
    let izler = crate::izleme::izler();
    let izli = izler.is_some() || t.hucre(r, k).is_some_and(Hucre::izli_mi);
    let degisti = if izli { t.hucre_metni_izli(r, k, metin, izler.as_ref()) } else { t.hucre_metni_koy(r, k, metin) };
    if !degisti {
        return;
    }
    guncelle(&mut p, t);
    crate::koy(i, p);
    crate::yazim::bitti(ui, true);
    hucre_goster(ui, false);
}

pub fn bitir(ui: &Uygulama) {
    durum(|d| d.hucre = None);
    ui.set_tablo_par(-1);
}

/// Sekme/Shift+Sekme: sonraki/önceki hücre; son hücreden sonra yeni satır.
pub fn gec(ui: &Uygulama, ileri: bool) {
    let Some((i, r, k)) = durum(|d| d.hucre) else { return };
    let Some(t) = durum(|d| d.paragraflar.get(i).and_then(|p| p.tablo.as_deref().cloned())) else { return };
    let gorunur = |r: usize, k: usize| t.satirlar[r].hucreler[k].dikey != Birlesim::Devam;
    let mut sira: Vec<(usize, usize)> = Vec::new();
    for (rr, s) in t.satirlar.iter().enumerate() {
        for kk in 0..s.hucreler.len() {
            if gorunur(rr, kk) {
                sira.push((rr, kk));
            }
        }
    }
    let yer = sira.iter().position(|&h| h == (r, k)).unwrap_or(0);
    let hedef = if ileri {
        match sira.get(yer + 1) {
            Some(&h) => h,
            None => {
                tablo_degistir(ui, i, |t, _, _| {
                    t.satir_ekle(t.satirlar.len() - 1, true);
                    true
                });
                (t.satirlar.len(), 0)
            }
        }
    } else if yer == 0 {
        return;
    } else {
        sira[yer - 1]
    };
    sec(ui, i as i32, hedef.0 as i32, hedef.1 as i32);
}

/// Tabloyu değiştirir; `f` değişiklik yaptıysa belge güncellenir.
fn tablo_degistir(ui: &Uygulama, i: usize, f: impl FnOnce(&mut Tablo, usize, usize) -> bool) -> bool {
    let Some(mut p) = durum(|d| d.paragraflar.get(i).cloned()) else { return false };
    let Some(mut t) = p.tablo.as_deref().cloned() else { return false };
    let (r, k) = secili_hucre(i, &t);
    if !f(&mut t, r, k) {
        return false;
    }
    let (r2, k2) = durum(|d| d.hucre.map_or((r, k), |h| (h.1, h.2)));
    let r2 = r2.min(t.satirlar.len() - 1);
    let k2 = k2.min(t.satirlar[r2].hucreler.len() - 1);
    let (r2, k2) = t.birlesim_basi(r2, k2);
    guncelle(&mut p, t);
    crate::koy(i, p);
    durum(|d| {
        if d.hucre.is_some() {
            d.hucre = Some((i, r2, k2));
        }
    });
    crate::yazim::bitti(ui, false);
    hucre_goster(ui, true);
    true
}

fn onaltilik(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
}

/// Tablo sekmesi komutları.
pub fn komut(ui: &Uygulama, k: &str) {
    if let Some(boyut) = k.strip_prefix("ekle:") {
        let (r, c) = boyut.split_once('x').and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?))).unwrap_or((2, 2));
        let i = crate::blok_koy(ui, paragraf(Tablo::yeni(r.clamp(1, 60), c.clamp(1, 20), varsayilan_en())));
        sec(ui, i as i32, 0, 0);
        ui.set_sekme(8);
        return;
    }
    if k == "metinden" {
        return metinden_tablo(ui);
    }
    let Some((i, _)) = imlecteki() else {
        crate::bildir(ui, tr("Önce bir tablo hücresine dokunun."));
        return;
    };
    let tamam = match k {
        "satir-ust" => tablo_degistir(ui, i, |t, r, _| {
            t.satir_ekle(r, false);
            durum(|d| d.hucre = d.hucre.map(|h| (h.0, h.1 + 1, h.2)));
            true
        }),
        "satir-alt" => tablo_degistir(ui, i, |t, r, k| {
            let son = t.birlesim_sonu(r, k);
            t.satir_ekle(son, true);
            true
        }),
        "sutun-sol" => tablo_degistir(ui, i, |t, r, k| {
            let c = t.baslangiclar(r)[k];
            t.sutun_ekle(c, false);
            durum(|d| d.hucre = d.hucre.map(|h| (h.0, h.1, h.2 + 1)));
            true
        }),
        "sutun-sag" => tablo_degistir(ui, i, |t, r, k| {
            let c = t.baslangiclar(r)[k] + t.satirlar[r].hucreler[k].yayilim.max(1) as usize - 1;
            t.sutun_ekle(c, true);
            true
        }),
        "satir-sil" => {
            let tek = imlecteki().is_some_and(|(_, t)| t.satirlar.len() <= 1);
            if tek {
                return tabloyu_sil(ui, i);
            }
            tablo_degistir(ui, i, |t, r, _| t.satir_sil(r))
        }
        "sutun-sil" => {
            let tek = imlecteki().is_some_and(|(_, t)| t.sutun_sayisi() <= 1);
            if tek {
                return tabloyu_sil(ui, i);
            }
            tablo_degistir(ui, i, |t, r, k| {
                let c = t.baslangiclar(r)[k];
                t.sutun_sil(c)
            })
        }
        "sil" => return tabloyu_sil(ui, i),
        "birlestir-sag" => tablo_degistir(ui, i, |t, r, k| t.birlestir_sag(r, k)),
        "birlestir-alt" => tablo_degistir(ui, i, |t, r, k| t.birlestir_alt(r, k)),
        "coz" => tablo_degistir(ui, i, |t, r, k| t.coz(r, k)),
        "baslik" => tablo_degistir(ui, i, |t, _, _| {
            let ac = !t.baslik;
            t.baslik_koy(ac);
            true
        }),
        "esitle" => tablo_degistir(ui, i, |t, _, _| {
            t.sutunlari_esitle();
            true
        }),
        "daralt" | "genislet" => {
            let fark = if k == "daralt" { -288 } else { 288 };
            tablo_degistir(ui, i, |t, r, kk| {
                let c = t.baslangiclar(r)[kk];
                let once = t.sutunlar.clone();
                t.sutun_genislet(c, fark);
                t.sutunlar != once
            })
        }
        "metne" => return tabloyu_metne(ui, i),
        _ if k.starts_with("kenar:") => {
            let n = k[6..].parse().unwrap_or(0);
            tablo_degistir(ui, i, |t, _, _| {
                t.kenarlik_koy(Kenarlik::sira_ile(n));
                true
            })
        }
        _ if k.starts_with("dolgu:") => {
            let renk = onaltilik(&k[6..]);
            tablo_degistir(ui, i, |t, r, kk| {
                t.dolgu(r, kk, renk);
                true
            })
        }
        _ => false,
    };
    if !tamam && matches!(k, "birlestir-sag" | "birlestir-alt") {
        crate::bildir(ui, tr("Bu hücreler birleştirilemez (yanındaki/altındaki hücre yok ya da boyutları farklı)."));
    }
    let _ = ui.as_weak();
}

fn tabloyu_sil(ui: &Uygulama, i: usize) {
    durum(|d| d.hucre = None);
    ui.set_tablo_par(-1);
    crate::yazim::blok_sil(ui, i);
}

/// Tabloyu metne çevirir: her satır bir paragraf, hücreler sekmeyle.
fn tabloyu_metne(ui: &Uygulama, i: usize) {
    let Some(t) = durum(|d| d.paragraflar.get(i).and_then(|p| p.tablo.as_deref().cloned())) else { return };
    durum(|d| d.hucre = None);
    ui.set_tablo_par(-1);
    let satirlar: Vec<Paragraf> = t.duz_metin().into_iter().map(Paragraf::yeni).collect();
    crate::kaldir(i);
    for (k, p) in satirlar.into_iter().enumerate() {
        crate::araya(i + k, p);
    }
    durum(|d| {
        d.imlec = crate::yazim::Konum { p: i, b: 0 };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
}

/// Seçili paragrafları tabloya çevirir: her paragraf bir satır, sekmeler
/// (yoksa noktalı virgüller) hücre ayırır.
fn metinden_tablo(ui: &Uygulama) {
    let (a, b) = crate::yazim::sirala(durum(|d| d.imlec), durum(|d| d.capa));
    let paragraflar: Vec<Paragraf> = durum(|d| d.paragraflar[a.p..=b.p.min(d.paragraflar.len() - 1)].to_vec());
    if paragraflar.iter().any(|p| !p.duz_mu()) || paragraflar.iter().all(|p| p.metin.trim().is_empty()) {
        crate::bildir(ui, tr("Tabloya dönüştürmek için düz metin paragrafları seçin (hücreleri sekme ya da ; ayırır)."));
        return;
    }
    let ayirac = if paragraflar.iter().any(|p| p.metin.contains('\t')) { '\t' } else { ';' };
    let satirlar: Vec<Vec<String>> = paragraflar.iter().map(|p| p.metin.split(ayirac).map(|h| h.trim().to_string()).collect()).collect();
    let t = Tablo::metinden(&satirlar, varsayilan_en());
    for _ in a.p..=b.p {
        crate::kaldir(a.p);
    }
    crate::araya(a.p, paragraf(t));
    if durum(|d| d.paragraflar.get(a.p + 1).is_none_or(|p| !p.duz_mu())) {
        crate::araya(a.p + 1, Paragraf::default());
    }
    durum(|d| {
        d.imlec = crate::yazim::Konum { p: a.p, b: 0 };
        d.capa = d.imlec;
    });
    crate::yazim::bitti(ui, false);
    sec(ui, a.p as i32, 0, 0);
    ui.set_sekme(8);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metinler(t: &Tablo) -> Vec<Vec<String>> {
        t.satirlar.iter().map(|s| s.hucreler.iter().map(Hucre::metin).collect()).collect()
    }

    #[test]
    fn yeni_ve_metin() {
        let mut t = Tablo::yeni(2, 3, 9000);
        assert_eq!(t.sutunlar, vec![3000; 3]);
        assert!(t.hucre_metni_koy(0, 1, "a\nb"));
        assert!(!t.hucre_metni_koy(0, 1, "a\nb"));
        assert_eq!(t.hucre(0, 1).unwrap().paragraflar.len(), 2);
        assert_eq!(t.duz_metin()[0], "\ta b\t");
    }

    #[test]
    fn satir_sutun_ekle_sil() {
        let mut t = Tablo::metinden(&[vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]], 6000);
        t.satir_ekle(0, true);
        assert_eq!(metinler(&t), vec![vec!["1", "2"], vec!["", ""], vec!["3", "4"]]);
        t.sutun_ekle(0, false);
        assert_eq!(t.sutun_sayisi(), 3);
        assert_eq!(metinler(&t)[0], vec!["", "1", "2"]);
        assert!(t.sutun_sil(0));
        assert!(t.satir_sil(1));
        assert_eq!(metinler(&t), vec![vec!["1", "2"], vec!["3", "4"]]);
        assert!(!Tablo::yeni(1, 1, 1000).satir_sil(0), "son satır silinmez");
    }

    #[test]
    fn birlestir_ve_coz() {
        let mut t = Tablo::metinden(&[vec!["a".into(), "b".into(), "c".into()], vec!["d".into(), "e".into(), "f".into()]], 9000);
        assert!(t.birlestir_sag(0, 0));
        assert_eq!(t.satirlar[0].hucreler.len(), 2);
        assert_eq!(t.satirlar[0].hucreler[0].yayilim, 2);
        assert_eq!(t.hucre(0, 0).unwrap().metin(), "a\nb");
        // Yayılımı farklı hücreler dikey birleşmez.
        assert!(!t.birlestir_alt(0, 0));
        assert!(t.birlestir_alt(0, 1));
        assert_eq!(t.satirlar[1].hucreler[2].dikey, Birlesim::Devam);
        assert_eq!(t.hucre(0, 1).unwrap().metin(), "c\nf");
        // Sütun eklemek yayılımın içine düşerse yayılım büyür.
        t.sutun_ekle(0, true);
        assert_eq!(t.satirlar[0].hucreler[0].yayilim, 3);
        assert!(t.coz(1, 3));
        assert_eq!(t.satirlar[1].hucreler[3].dikey, Birlesim::Yok);
        assert!(t.coz(0, 0));
        assert_eq!(t.satirlar[0].hucreler.len(), 4);
    }

    #[test]
    fn dikey_birlesimde_satir_silme() {
        let mut t = Tablo::metinden(&[vec!["a".into()], vec!["".into()], vec!["c".into()]], 3000);
        assert!(t.birlestir_alt(0, 0));
        assert!(t.satir_sil(0));
        assert_eq!(t.satirlar[0].hucreler[0].dikey, Birlesim::Yok, "tek satır kalınca birleşim biter");
        assert_eq!(t.hucre(0, 0).unwrap().metin(), "a");
    }

    #[test]
    fn yerlesim_birlesimli() {
        let mut t = Tablo::metinden(&[vec!["uzun bir hücre yazısı burada".into(), "b".into()], vec!["c".into(), "d".into()]], 3000);
        t.birlestir_alt(0, 1);
        let y = diz(&t, 600.0, 1.0, 1.0);
        assert_eq!(y.kutular.len(), 3);
        let b = y.kutular.iter().find(|k| k.satir == 0 && k.hucre == 1).unwrap();
        assert!((b.boy - y.boy).abs() < 0.01, "birleşik hücre iki satırı kaplar");
        assert!((y.en - 200.0).abs() < 0.5, "3000 twip = 200 px");
        let (en, boy, _) = y.piksel(&t, false);
        assert!(en >= 200 && boy as f32 >= y.boy);
        // Dar alana sığar.
        let dar = diz(&t, 100.0, 1.0, 1.0);
        assert!((dar.en - 100.0).abs() < 0.5);
        assert!(dar.boy > y.boy, "sarılan yazı satırı uzatır");
    }
}

#[cfg(test)]
mod izli_testler {
    use super::*;

    fn izler() -> (Rc<Iz>, Rc<Iz>) {
        (Iz::yeni(IzTuru::Ekleme, "Ayşe", "2026-12-09T00:00:00Z"), Iz::yeni(IzTuru::Silme, "Ayşe", "2026-12-09T00:00:00Z"))
    }

    #[test]
    fn hucrede_izli_duzenleme() {
        let iz = izler();
        let eski = vec![Paragraf::yeni("elma armut")];
        let ps = izli_duzenle(&eski, "elma kiraz", Some(&iz));
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].metin, "elma armutkiraz");
        assert_eq!(ps[0].gorunen_metin(), "elma kiraz");
        // İkinci düzenleme: görünen yazıya göre; kendi eklediği gerçekten gider.
        let ps = izli_duzenle(&ps, "elma kivi", Some(&iz));
        assert_eq!(ps[0].gorunen_metin(), "elma kivi");
        assert_eq!(ps[0].metin, "elma armutkivi");
        // Yeni satır: eklenen paragraf sonu.
        let ps = izli_duzenle(&ps, "elma kivi\nüzüm", Some(&iz));
        assert_eq!(ps.len(), 2);
        assert!(ps[0].isaret.as_ref().is_some_and(|i| i.tur == IzTuru::Ekleme));
        assert_eq!(ps[1].gorunen_metin(), "üzüm");
        // Kabul: silinen gider, işaretler kalkar.
        let mut t = Tablo::yeni(1, 1, 9000);
        t.satirlar[0].hucreler[0].paragraflar = ps;
        assert!(t.izli_mi());
        assert!(t.izleri_coz(true));
        assert!(!t.izli_mi());
        assert_eq!(t.satirlar[0].hucreler[0].metin(), "elma kivi\nüzüm");
    }

    #[test]
    fn hucrede_izsiz_duzenleme_izleri_korur() {
        let iz = izler();
        let ps = izli_duzenle(&[Paragraf::yeni("bir iki")], "bir üç", Some(&iz));
        // İzleme kapalıyken düzenleme: eski izler kalır, yeni yazı izsiz.
        let ps = izli_duzenle(&ps, "bir üç dört", None);
        assert_eq!(ps[0].gorunen_metin(), "bir üç dört");
        assert!(ps[0].izli_mi());
        // Ret: eski yazıya döner.
        let mut t = Tablo::yeni(1, 1, 9000);
        t.satirlar[0].hucreler[0].paragraflar = ps;
        t.izleri_coz(false);
        assert_eq!(t.satirlar[0].hucreler[0].metin(), "bir iki dört");
    }
}
