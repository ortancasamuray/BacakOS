//! Ajanda defteri: kayıtlar, yinelemeler ve iCalendar (RFC 5545) dosyası.
//!
//! Yazıt'ın yazdığı alt küme okunur (yerel saat, tek gün, basit yinelemeler).
//! Anlaşılmayan bileşen ve özellikler atılmaz, dosyaya olduğu gibi geri yazılır.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use bacak_sdk::dil::{tr, trf};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tekrar {
    #[default]
    Yok,
    HerGun,
    HaftaIci,
    HerHafta,
    HerAy,
    HerYil,
}

impl Tekrar {
    pub const HEPSI: [Tekrar; 6] = [Tekrar::Yok, Tekrar::HerGun, Tekrar::HaftaIci, Tekrar::HerHafta, Tekrar::HerAy, Tekrar::HerYil];

    pub fn sira(self) -> i32 {
        self as i32
    }

    pub fn ad(self) -> &'static str {
        match self {
            Tekrar::Yok => tr("Yinelenmez"),
            Tekrar::HerGun => tr("Her gün"),
            Tekrar::HaftaIci => tr("Hafta içi"),
            Tekrar::HerHafta => tr("Her hafta"),
            Tekrar::HerAy => tr("Her ay"),
            Tekrar::HerYil => tr("Her yıl"),
        }
    }

    fn kural(self) -> &'static str {
        match self {
            Tekrar::Yok => "",
            Tekrar::HerGun => "FREQ=DAILY",
            Tekrar::HaftaIci => "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR",
            Tekrar::HerHafta => "FREQ=WEEKLY",
            Tekrar::HerAy => "FREQ=MONTHLY",
            Tekrar::HerYil => "FREQ=YEARLY",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Kayit {
    pub kimlik: String,
    pub baslik: String,
    pub aciklama: String,
    /// İlk (yinelenmiyorsa tek) gün.
    pub gun: NaiveDate,
    /// `None`: tüm gün.
    pub saat: Option<NaiveTime>,
    pub bitis: Option<NaiveTime>,
    pub tekrar: Tekrar,
    /// Yinelemenin son günü.
    pub son: Option<NaiveDate>,
    /// Yinelemeden çıkarılan günler.
    pub haric: BTreeSet<NaiveDate>,
    /// Yapıldı diye işaretlenen günler.
    pub tamam: BTreeSet<NaiveDate>,
    /// Hatırlatma: başlangıca göre dakika (eksi: önce; tüm gün için 00.00'a göre).
    pub hatirlat: Option<i64>,
    /// Son yazılış damgası ve bilmediğimiz özellikler (özgün satırlar).
    pub(super) damga: String,
    pub(super) ek: Vec<String>,
}

impl Kayit {
    pub fn yeni(gun: NaiveDate) -> Kayit {
        Kayit { gun, ..Default::default() }
    }

    /// Kayıt `t` gününde var mı. Olmayan güne (31 Şubat) düşen yineleme atlanır.
    pub fn var_mi(&self, t: NaiveDate) -> bool {
        if t < self.gun || self.son.is_some_and(|s| t > s) || self.haric.contains(&t) {
            return false;
        }
        match self.tekrar {
            Tekrar::Yok => t == self.gun,
            Tekrar::HerGun => true,
            Tekrar::HaftaIci => t.weekday().num_days_from_monday() < 5,
            Tekrar::HerHafta => t.weekday() == self.gun.weekday(),
            Tekrar::HerAy => t.day() == self.gun.day(),
            Tekrar::HerYil => t.day() == self.gun.day() && t.month() == self.gun.month(),
        }
    }

    fn hatirlatma_ani(&self, gun: NaiveDate) -> Option<NaiveDateTime> {
        gun.and_time(self.saat.unwrap_or_default()).checked_add_signed(Duration::minutes(self.hatirlat?))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Defter {
    pub kayitlar: Vec<Kayit>,
    /// Anlaşılmayan bileşenler (özgün satırlar).
    diger: Vec<String>,
}

/// Dosyanın hangi sırayla gösterileceği: önce tüm gün, sonra saat sırası.
fn sirala(l: &mut [&Kayit]) {
    l.sort_by(|a, b| (a.saat, a.bitis, a.baslik.as_str()).cmp(&(b.saat, b.bitis, b.baslik.as_str())));
}

impl Defter {
    pub fn gunun(&self, t: NaiveDate) -> Vec<&Kayit> {
        let mut l: Vec<&Kayit> = self.kayitlar.iter().filter(|k| k.var_mi(t)).collect();
        sirala(&mut l);
        l
    }

    /// `ilk` gününden başlayarak `gun` gün boyunca (gün, kayıt).
    pub fn aralik(&self, ilk: NaiveDate, gun: i64) -> Vec<(NaiveDate, &Kayit)> {
        (0..gun).filter_map(|n| ilk.checked_add_signed(Duration::days(n))).flat_map(|t| self.gunun(t).into_iter().map(move |k| (t, k))).collect()
    }

    pub fn bul(&self, kimlik: &str) -> Option<&Kayit> {
        self.kayitlar.iter().find(|k| k.kimlik == kimlik)
    }

    /// Aynı kimlikli kaydın yerine koyar, yoksa ekler (kimliği boşsa üretir).
    pub fn koy(&mut self, mut k: Kayit) {
        if k.kimlik.is_empty() {
            let mut b = [0u8; 16];
            let _ = getrandom::fill(&mut b);
            k.kimlik = b.iter().map(|x| format!("{x:02x}")).collect::<String>() + "@yazit";
        }
        k.damga = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        match self.kayitlar.iter_mut().find(|x| x.kimlik == k.kimlik) {
            Some(x) => *x = k,
            None => self.kayitlar.push(k),
        }
    }

    pub fn sil(&mut self, kimlik: &str) {
        self.kayitlar.retain(|k| k.kimlik != kimlik);
    }

    /// Anı (`son`, `simdi`] içinde kalan, yapılmamış hatırlatmalar.
    pub fn hatirlatmalar(&self, son: NaiveDateTime, simdi: NaiveDateTime) -> Vec<(NaiveDate, &Kayit)> {
        let mut l = Vec::new();
        for k in &self.kayitlar {
            let Some(m) = k.hatirlat else { continue };
            // Anı aralığa düşebilecek günler.
            let (Some(a), Some(b)) = (son.checked_sub_signed(Duration::minutes(m)), simdi.checked_sub_signed(Duration::minutes(m))) else { continue };
            let mut t = a.date();
            while t <= b.date() {
                if k.var_mi(t) && !k.tamam.contains(&t) && k.hatirlatma_ani(t).is_some_and(|z| son < z && z <= simdi) {
                    l.push((t, k));
                }
                let Some(s) = t.succ_opt() else { break };
                t = s;
            }
        }
        l.sort_by_key(|(t, k)| (*t, k.saat));
        l
    }

    // ------------------------------------------------------------ iCalendar

    pub fn oku(metin: &str) -> Result<Defter, String> {
        // Katlanmış satırlar açılır (devamı boşluk ya da sekmeyle başlar).
        let mut satirlar: Vec<String> = Vec::new();
        for s in metin.trim_start_matches('\u{feff}').split('\n') {
            let s = s.strip_suffix('\r').unwrap_or(s);
            match (s.strip_prefix([' ', '\t']), satirlar.last_mut()) {
                (Some(devam), Some(son)) => son.push_str(devam),
                _ if s.is_empty() => {}
                _ => satirlar.push(s.to_string()),
            }
        }
        // Yarım kalmış dosya okunmuş sayılmasın: üzerine yazmak kayıtları silerdi.
        let ic = match satirlar.as_slice() {
            [bas, ic @ .., son] if bas == "BEGIN:VCALENDAR" && son == "END:VCALENDAR" => ic,
            _ => return Err(tr("Ajanda dosyası bozuk ya da yarım").into()),
        };
        let mut d = Defter::default();
        let mut i = 0;
        while i < ic.len() {
            let Some(tur) = ic[i].strip_prefix("BEGIN:") else {
                // Takvimin kendi özellikleri: bizimkiler yazarken üretilir.
                if !ic[i].starts_with("VERSION:") && !ic[i].starts_with("PRODID:") {
                    d.diger.push(ic[i].clone());
                }
                i += 1;
                continue;
            };
            let kapanis = format!("END:{tur}");
            let n = ic[i..].iter().position(|s| *s == kapanis).ok_or_else(|| tr("Ajanda dosyası bozuk ya da yarım").to_string())?;
            let parca = &ic[i..=i + n];
            match (tur == "VEVENT").then(|| kayit_oku(&parca[1..n])).flatten() {
                Some(k) => d.kayitlar.push(k),
                None => d.diger.extend_from_slice(parca),
            }
            i += n + 1;
        }
        Ok(d)
    }

    pub fn yaz(&self) -> String {
        // Takvim özellikleri bileşenlerden önce gelmeli.
        let bilesen = self.diger.iter().position(|s| s.starts_with("BEGIN:")).unwrap_or(self.diger.len());
        let mut s: Vec<String> = vec!["BEGIN:VCALENDAR".into(), "VERSION:2.0".into(), "PRODID:-//BacakOS//Yazit Ajanda//TR".into()];
        s.extend_from_slice(&self.diger[..bilesen]);
        self.kayitlar.iter().for_each(|k| kayit_yaz(k, &mut s));
        s.extend_from_slice(&self.diger[bilesen..]);
        s.push("END:VCALENDAR".into());
        s.iter().map(|s| katla(s)).collect()
    }
}

/// 75 baytı aşan satırı harf ortasından bölmeden katlar.
fn katla(s: &str) -> String {
    let mut c = String::with_capacity(s.len() + 8);
    let mut boy = 0;
    for h in s.chars() {
        if boy + h.len_utf8() > 74 {
            c.push_str("\r\n ");
            boy = 1;
        }
        c.push(h);
        boy += h.len_utf8();
    }
    c + "\r\n"
}

fn kacis(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\n").replace(['\n', '\r'], "\\n")
}

fn coz(s: &str) -> String {
    let mut c = String::new();
    let mut h = s.chars();
    while let Some(x) = h.next() {
        match x {
            '\\' => match h.next() {
                Some('n' | 'N') => c.push('\n'),
                Some(y) => c.push(y),
                None => {}
            },
            _ => c.push(x),
        }
    }
    c
}

/// "20261226" ya da "20261226T093000" (yerel saat; UTC desteklenmez).
fn an_oku(s: &str) -> Option<(NaiveDate, Option<NaiveTime>)> {
    match s.split_once('T') {
        None => Some((NaiveDate::parse_from_str(s, "%Y%m%d").ok()?, None)),
        Some((g, z)) => Some((NaiveDate::parse_from_str(g, "%Y%m%d").ok()?, Some(NaiveTime::parse_from_str(z, "%H%M%S").ok()?))),
    }
}

fn gunler_oku(s: &str) -> Option<Vec<NaiveDate>> {
    s.split(',').map(|x| an_oku(x).map(|a| a.0)).collect()
}

/// `-PT10M`, `-P1D`, `PT8H` → dakika.
fn sure_oku(s: &str) -> Option<i64> {
    let (isaret, s) = match s.strip_prefix('-') {
        Some(k) => (-1, k),
        None => (1, s.strip_prefix('+').unwrap_or(s)),
    };
    let (mut toplam, mut sayi, mut saatte) = (0i64, String::new(), false);
    for h in s.strip_prefix('P')?.chars() {
        if h.is_ascii_digit() {
            sayi.push(h);
            continue;
        }
        if h == 'T' {
            saatte = true;
            continue;
        }
        let kat = match (h, saatte) {
            ('W', false) => 7 * 1440,
            ('D', false) => 1440,
            ('H', true) => 60,
            ('M', true) => 1,
            ('S', true) if sayi.parse() == Ok(0) => 0,
            _ => return None,
        };
        // Aşırı büyük süre tarih hesabını taşırmasın.
        toplam += sayi.parse::<i64>().ok().filter(|n| *n <= 10_000)? * kat;
        sayi.clear();
    }
    sayi.is_empty().then_some(isaret * toplam)
}

fn sure_yaz(m: i64) -> String {
    format!("{}PT{}M", if m < 0 { "-" } else { "" }, m.abs())
}

/// VEVENT'in içi. Tam karşılayamadığımız kayıtta `None` (özgün hali korunur).
fn kayit_oku(satirlar: &[String]) -> Option<Kayit> {
    let mut k = Kayit::default();
    let (mut bas, mut bit) = (None, None);
    let mut i = 0;
    while i < satirlar.len() {
        let s = &satirlar[i];
        i += 1;
        if s == "BEGIN:VALARM" {
            let n = satirlar[i..].iter().position(|s| s == "END:VALARM")?;
            for a in &satirlar[i..i + n] {
                if let Some(t) = a.strip_prefix("TRIGGER:") {
                    if k.hatirlat.replace(sure_oku(t)?).is_some() {
                        return None;
                    }
                } else if a != "ACTION:DISPLAY" && !a.starts_with("DESCRIPTION:") {
                    return None;
                }
            }
            i += n + 1;
            continue;
        }
        if s.starts_with("BEGIN:") {
            return None;
        }
        let (ad, deger) = s.split_once(':')?;
        match ad {
            "UID" => k.kimlik = deger.into(),
            "DTSTAMP" => k.damga = deger.into(),
            "SUMMARY" => k.baslik = coz(deger),
            "DESCRIPTION" => k.aciklama = coz(deger),
            "DTSTART" | "DTSTART;VALUE=DATE" => bas = Some(an_oku(deger)?),
            "DTEND" => bit = Some(an_oku(deger)?),
            "RRULE" => {
                let (kural, son) = match deger.split_once(";UNTIL=") {
                    Some((kural, u)) => (kural, Some(an_oku(u)?.0)),
                    None => (deger, None),
                };
                k.tekrar = *Tekrar::HEPSI[1..].iter().find(|t| t.kural() == kural)?;
                k.son = son;
            }
            "EXDATE" | "EXDATE;VALUE=DATE" => k.haric.extend(gunler_oku(deger)?),
            "X-YAZIT-TAMAM" => k.tamam.extend(gunler_oku(deger)?),
            // Anlamı değiştirecek özellikler başka biçimde yazılmışsa dokunma.
            _ if ["UID", "SUMMARY", "DESCRIPTION", "DTSTART", "DTEND", "DURATION", "RRULE", "RDATE", "EXDATE", "RECURRENCE-ID"].contains(&ad.split(';').next()?) => return None,
            _ => k.ek.push(s.clone()),
        }
    }
    (k.gun, k.saat) = bas?;
    if let Some((g, z)) = bit {
        // Ertesi güne sarkan kayıt gösterilemez.
        if g != k.gun || z.is_none() || k.saat.is_none() {
            return None;
        }
        k.bitis = z;
    }
    (!k.kimlik.is_empty()).then_some(k)
}

fn kayit_yaz(k: &Kayit, c: &mut Vec<String>) {
    let gun = |t: &NaiveDate| t.format("%Y%m%d").to_string();
    let an = |t: &NaiveDate, z: NaiveTime| format!("{}T{}", gun(t), z.format("%H%M%S"));
    let gunler = |l: &BTreeSet<NaiveDate>| l.iter().map(gun).collect::<Vec<_>>().join(",");
    c.push("BEGIN:VEVENT".into());
    c.push(format!("UID:{}", k.kimlik));
    c.push(format!("DTSTAMP:{}", k.damga));
    match k.saat {
        Some(z) => c.push(format!("DTSTART:{}", an(&k.gun, z))),
        None => c.push(format!("DTSTART;VALUE=DATE:{}", gun(&k.gun))),
    }
    if let (Some(_), Some(b)) = (k.saat, k.bitis) {
        c.push(format!("DTEND:{}", an(&k.gun, b)));
    }
    if k.tekrar != Tekrar::Yok {
        let son = k.son.map(|s| match k.saat {
            Some(_) => format!(";UNTIL={}T235959", gun(&s)),
            None => format!(";UNTIL={}", gun(&s)),
        });
        c.push(format!("RRULE:{}{}", k.tekrar.kural(), son.unwrap_or_default()));
    }
    if !k.haric.is_empty() {
        c.push(match k.saat {
            Some(z) => format!("EXDATE:{}", k.haric.iter().map(|t| an(t, z)).collect::<Vec<_>>().join(",")),
            None => format!("EXDATE;VALUE=DATE:{}", gunler(&k.haric)),
        });
    }
    c.push(format!("SUMMARY:{}", kacis(&k.baslik)));
    if !k.aciklama.is_empty() {
        c.push(format!("DESCRIPTION:{}", kacis(&k.aciklama)));
    }
    if !k.tamam.is_empty() {
        c.push(format!("X-YAZIT-TAMAM:{}", gunler(&k.tamam)));
    }
    c.extend_from_slice(&k.ek);
    if let Some(m) = k.hatirlat {
        c.extend(["BEGIN:VALARM".into(), "ACTION:DISPLAY".into(), format!("DESCRIPTION:{}", kacis(&k.baslik)), format!("TRIGGER:{}", sure_yaz(m)), "END:VALARM".into()]);
    }
    c.push("END:VEVENT".into());
}

// -------------------------------------------------------------------- dosya

pub fn yol() -> PathBuf {
    crate::kuantum::dizin().join("ajanda.ics")
}

/// Dosya yoksa boş defter; okunamıyorsa hata (üzerine yazılmasın).
pub fn yukle(yol: &Path) -> Result<Defter, String> {
    let hata = |e: &dyn std::fmt::Display| trf("Ajanda okunamadı ({}): {}", &[&yol.display(), e]);
    match std::fs::read_to_string(yol) {
        Ok(m) => Defter::oku(&m).map_err(|e| hata(&e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Defter::default()),
        Err(e) => Err(hata(&e)),
    }
}

/// Geçici dosya + taşıma; ajanda kişiseldir, yalnız sahibi okur.
pub fn kaydet(yol: &Path, d: &Defter) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    // Dosya başka yere bağlıysa (eşitlenen klasör) bağ korunsun.
    let yol = &yol.canonicalize().unwrap_or_else(|_| yol.to_path_buf());
    let gecici = yol.with_extension("ics.yeni");
    (|| {
        if let Some(ust) = yol.parent() {
            std::fs::create_dir_all(ust)?;
        }
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&gecici)?;
        f.write_all(d.yaz().as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&gecici, yol)
    })()
    .map_err(|e: std::io::Error| {
        let _ = std::fs::remove_file(&gecici);
        trf("Ajanda kaydedilemedi: {}", &[&e])
    })
}

#[cfg(test)]
mod testler {
    use super::*;

    fn t(y: i32, a: u32, g: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, a, g).unwrap()
    }
    fn z(s: u32, d: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(s, d, 0).unwrap()
    }

    #[test]
    fn yinelemeler() {
        let gunler = |tekrar, gun: NaiveDate, n| {
            let mut d = Defter::default();
            d.koy(Kayit { tekrar, ..Kayit::yeni(gun) });
            d.aralik(t(2026, 12, 1), n).into_iter().map(|x| x.0).collect::<Vec<_>>()
        };
        assert_eq!(gunler(Tekrar::Yok, t(2026, 12, 26), 60), [t(2026, 12, 26)]);
        assert_eq!(gunler(Tekrar::HerGun, t(2026, 12, 29), 31).len(), 3);
        // 26 Aralık 2026 cumartesi: hafta içi yineleme pazartesi başlar.
        assert_eq!(gunler(Tekrar::HaftaIci, t(2026, 12, 26), 31), [28, 29, 30, 31].map(|g| t(2026, 12, g)));
        assert_eq!(gunler(Tekrar::HerHafta, t(2026, 12, 15), 31), [15, 22, 29].map(|g| t(2026, 12, g)));
        // Olmayan gün atlanır.
        assert_eq!(gunler(Tekrar::HerAy, t(2026, 12, 31), 125), [t(2026, 12, 31), t(2027, 1, 31), t(2027, 3, 31)]);
        assert_eq!(gunler(Tekrar::HerYil, t(2024, 2, 29), 500), [t(2028, 2, 29)]);
        assert_eq!(gunler(Tekrar::HerYil, t(2020, 12, 5), 400), [t(2026, 12, 5), t(2027, 12, 5)]);
        let mut k = Kayit { tekrar: Tekrar::HerGun, son: Some(t(2026, 12, 5)), ..Kayit::yeni(t(2026, 12, 1)) };
        k.haric.insert(t(2026, 12, 3));
        assert_eq!((1..9).filter(|g| k.var_mi(t(2026, 12, *g))).collect::<Vec<_>>(), [1, 2, 4, 5]);
    }

    #[test]
    fn gidis_donus() {
        let mut d = Defter::default();
        d.koy(Kayit { baslik: "Veli toplantısı; 9/A, 9/B\\".into(), aciklama: "Çağrı:\nöğretmenler odası ".repeat(12), saat: Some(z(9, 30)), bitis: Some(z(10, 15)), hatirlat: Some(-10), ..Kayit::yeni(t(2026, 12, 28)) });
        for (n, tekrar) in Tekrar::HEPSI.into_iter().enumerate() {
            let saat = (n % 2 == 0).then(|| z(8, 0));
            let mut k = Kayit { baslik: format!("k{n}"), tekrar, saat, hatirlat: Some(480), ..Kayit::yeni(t(2026, 12, 1)) };
            if tekrar != Tekrar::Yok {
                k.son = Some(t(2027, 6, 18));
                k.haric.extend([t(2026, 12, 8), t(2026, 12, 9)]);
            }
            k.tamam.insert(t(2026, 12, 1));
            d.koy(k);
        }
        let m = d.yaz();
        assert!(m.split("\r\n").all(|s| s.len() <= 75), "satır katlanmadı");
        assert_eq!(Defter::oku(&m).unwrap(), d);
        assert_eq!(Defter::oku(&m.replace("\r\n", "\n")).unwrap(), d);
    }

    #[test]
    fn yabanci_kayit_korunur() {
        let m = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:x\r\nX-WR-CALNAME:Okul\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261228T090000Z\r\nSUMMARY:UTC\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b\r\nDTSTAMP:20260101T000000Z\r\nDTSTART:20261228T090000\r\nSUMMARY:yerel\r\nLOCATION:Lab\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let d = Defter::oku(m).unwrap();
        assert_eq!(d.kayitlar.len(), 1);
        let c = d.yaz();
        for s in ["X-WR-CALNAME:Okul", "DTSTART:20261228T090000Z", "LOCATION:Lab"] {
            assert!(c.contains(s), "{s}");
        }
        assert_eq!(Defter::oku(&c).unwrap(), d);
    }

    #[test]
    fn bozuk_dosya_hatadir() {
        let tam = { let mut d = Defter::default(); d.koy(Kayit::yeni(t(2026, 1, 1))); d.yaz() };
        for m in ["", "merhaba", &tam[..tam.len() - 20], &tam.replace("END:VEVENT\r\n", "")] {
            assert!(Defter::oku(m).is_err(), "{m:?}");
        }
    }

    #[test]
    fn hatirlatma_araligi() {
        let mut d = Defter::default();
        d.koy(Kayit { baslik: "ders".into(), saat: Some(z(0, 5)), hatirlat: Some(-10), tekrar: Tekrar::HerGun, ..Kayit::yeni(t(2026, 12, 20)) });
        d.koy(Kayit { baslik: "gün".into(), hatirlat: Some(480), ..Kayit::yeni(t(2026, 12, 26)) });
        d.koy(Kayit { baslik: "önce".into(), hatirlat: Some(-960), ..Kayit::yeni(t(2026, 12, 27)) });
        let bak = |a: NaiveDateTime, b: NaiveDateTime| d.hatirlatmalar(a, b).into_iter().map(|(t, k)| (t.day(), k.baslik.clone())).collect::<Vec<_>>();
        // 00.05 kaydının hatırlatması bir önceki gün 23.55'te.
        assert_eq!(bak(t(2026, 12, 25).and_time(z(23, 54)), t(2026, 12, 25).and_time(z(23, 55))), [(26, "ders".into())]);
        assert!(bak(t(2026, 12, 25).and_time(z(23, 55)), t(2026, 12, 26).and_time(z(7, 59))).is_empty());
        // İkisi de 26 Aralık 08.00.
        assert_eq!(bak(t(2026, 12, 26).and_time(z(7, 59)), t(2026, 12, 26).and_time(z(8, 0))), [(26, "gün".into()), (27, "önce".into())]);
    }

    #[test]
    fn dosya() {
        use std::os::unix::fs::PermissionsExt;
        let dizin = std::env::temp_dir().join(format!("yazit-ajanda-{}", std::process::id()));
        let y = dizin.join("alt/ajanda.ics");
        assert_eq!(yukle(&y).unwrap(), Defter::default());
        let mut d = Defter::default();
        d.koy(Kayit::yeni(t(2026, 12, 26)));
        kaydet(&y, &d).unwrap();
        assert_eq!(yukle(&y).unwrap(), d);
        assert_eq!(std::fs::metadata(&y).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(dizin).unwrap();
    }

    #[test]
    fn sureler() {
        for (s, m) in [("-PT10M", Some(-10)), ("-P1D", Some(-1440)), ("PT8H", Some(480)), ("PT0S", Some(0)), ("P1DT2H", Some(1560)), ("10", None), ("PT5", None), ("-PT99999999M", None)] {
            assert_eq!(sure_oku(s), m, "{s}");
        }
    }
}
