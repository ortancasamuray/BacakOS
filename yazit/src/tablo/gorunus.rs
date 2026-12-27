//! Değerlerin hücrede görünüşü (Excel sayı biçimi kodları, Türkçe ayırıcılar)
//! ve hücreye yazılanın tanınması (sayı, yüzde, para, tarih, saat).

use chrono::{Datelike, Duration, NaiveDate, Timelike};

use super::model::{buyuk, Deger, Icerik};

// dil: tablo
pub const AYLAR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];
// dil: tablo
pub const GUNLER: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];

/// Tanınan girdilere verilen biçimler.
pub const TARIH: &str = "dd.mm.yyyy";
pub const SAAT: &str = "hh:mm";
pub const SAAT_SN: &str = "hh:mm:ss";
pub const TARIH_SAAT: &str = "dd.mm.yyyy hh:mm";
pub const YUZDE: &str = "0%";
pub const YUZDE2: &str = "0.00%";
pub const PARA: &str = "#,##0.00\\ \"₺\"";
pub const SAYI: &str = "#,##0.00";
pub const BINLIK: &str = "#,##0";

/// Excel'in yerleşik sayı biçimleri (numFmtId → kod; tarihler Türkçe düzende).
pub fn yerlesik(id: u32) -> Option<&'static str> {
    Some(match id {
        0 => "",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => TARIH,
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => TARIH_SAAT,
        37 => "#,##0 ;(#,##0)",
        38 => "#,##0 ;[Red](#,##0)",
        39 => "#,##0.00;(#,##0.00)",
        40 => "#,##0.00;[Red](#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

/// Hücrede gösterilecek metin ve (biçimde [Red] gibi bir renk varsa) renk.
#[derive(Debug, PartialEq, Default)]
pub struct Gorunus {
    pub metin: String,
    pub renk: Option<u32>,
}

pub fn mantik_metni(b: bool) -> &'static str {
    super::formul::mantik_yerel(b)
}

pub fn bicimle(d: &Deger, kod: &str) -> Gorunus {
    match d {
        Deger::Bos => Gorunus::default(),
        Deger::Mantik(b) => Gorunus { metin: mantik_metni(*b).into(), renk: None },
        Deger::Hata(h) => Gorunus { metin: h.yerel().into(), renk: None },
        Deger::Metin(m) => {
            let bolumler = bolumlere_ayir(kod);
            match bolumler.get(3).or_else(|| bolumler.first().filter(|b| b.contains('@'))) {
                Some(b) if b.contains('@') => {
                    let (renk, b) = renk_al(b);
                    Gorunus { metin: duz_metin(&b).replace('@', m), renk }
                }
                _ => Gorunus { metin: m.to_string(), renk: None },
            }
        }
        Deger::Sayi(n) => sayi_bicimle(*n, kod),
    }
}

/// Biçim kodunu `;` ile bölümlerine ayırır (tırnak ve köşeli parantez içi hariç).
fn bolumlere_ayir(kod: &str) -> Vec<String> {
    let mut v = vec![String::new()];
    let mut tirnak = false;
    let mut kose = false;
    let mut kacis = false;
    for c in kod.chars() {
        if kacis {
            v.last_mut().unwrap().push(c);
            kacis = false;
            continue;
        }
        match c {
            '\\' => kacis = true,
            '"' => tirnak = !tirnak,
            '[' if !tirnak => kose = true,
            ']' if !tirnak => kose = false,
            ';' if !tirnak && !kose => {
                v.push(String::new());
                continue;
            }
            _ => {}
        }
        v.last_mut().unwrap().push(c);
    }
    v
}

const RENKLER: [(&str, u32); 16] = [
    ("BLACK", 0x000000),
    ("SİYAH", 0x000000),
    ("RED", 0xFF0000),
    ("KIRMIZI", 0xFF0000),
    ("GREEN", 0x00A000),
    ("YEŞİL", 0x00A000),
    ("BLUE", 0x0000FF),
    ("MAVİ", 0x0000FF),
    ("YELLOW", 0xC0A000),
    ("SARI", 0xC0A000),
    ("MAGENTA", 0xFF00FF),
    ("CYAN", 0x00A0A0),
    ("WHITE", 0xFFFFFF),
    ("BEYAZ", 0xFFFFFF),
    ("MOR", 0xFF00FF),
    ("CAMGÖBEĞİ", 0x00A0A0),
];

/// Bölümden [Renk], [$₺-41F] ve koşulları ayıklar.
fn renk_al(b: &str) -> (Option<u32>, String) {
    let mut renk = None;
    let mut s = String::new();
    let mut k = b.chars().peekable();
    while let Some(c) = k.next() {
        if c == '"' {
            s.push(c);
            for d in k.by_ref() {
                s.push(d);
                if d == '"' {
                    break;
                }
            }
            continue;
        }
        if c == '\\' {
            s.push(c);
            if let Some(d) = k.next() {
                s.push(d);
            }
            continue;
        }
        if c == '[' {
            let ic: String = k.by_ref().take_while(|&d| d != ']').collect();
            let b = buyuk(&ic);
            if let Some((_, r)) = RENKLER.iter().find(|(a, _)| *a == b) {
                renk = Some(*r);
            } else if let Some(para) = ic.strip_prefix('$') {
                // [$₺-41F] → ₺
                let sembol = para.split('-').next().unwrap_or("");
                s.push('"');
                s.push_str(sembol);
                s.push('"');
            } else if matches!(b.as_str(), "H" | "HH" | "M" | "MM" | "S" | "SS") {
                // Geçen süre: [h]:mm
                s.push('[');
                s.push_str(&ic);
                s.push(']');
            }
            // Koşullar ([>100]) ve diğerleri yok sayılır.
            continue;
        }
        s.push(c);
    }
    (renk, s)
}

/// Tırnakları ve kaçışları çözer (metin bölümü için).
fn duz_metin(b: &str) -> String {
    let mut s = String::new();
    let mut k = b.chars();
    while let Some(c) = k.next() {
        match c {
            '"' => {
                for d in k.by_ref() {
                    if d == '"' {
                        break;
                    }
                    s.push(d);
                }
            }
            '\\' => {
                if let Some(d) = k.next() {
                    s.push(d);
                }
            }
            '_' => {
                k.next();
                s.push(' ');
            }
            '*' => {
                k.next();
            }
            c => s.push(c),
        }
    }
    s
}

pub(crate) fn tarih_bicimi_mi(b: &str) -> bool {
    let mut tirnak = false;
    let mut k = b.chars();
    while let Some(c) = k.next() {
        match c {
            '"' => tirnak = !tirnak,
            '\\' => {
                k.next();
            }
            'y' | 'Y' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' | 'm' | 'M' if !tirnak => return true,
            _ => {}
        }
    }
    false
}

fn sayi_bicimle(n: f64, kod: &str) -> Gorunus {
    let kod = kod.trim();
    if kod.is_empty() || kod.eq_ignore_ascii_case("general") || kod.eq_ignore_ascii_case("genel") {
        return Gorunus { metin: genel(n), renk: None };
    }
    let bolumler = bolumlere_ayir(kod);
    // Bölüm seçimi: pozitif;negatif;sıfır;metin
    let (bolum, isaretsiz) = match bolumler.len() {
        1 => (&bolumler[0], false),
        2 => {
            if n < 0.0 {
                (&bolumler[1], true)
            } else {
                (&bolumler[0], false)
            }
        }
        _ => {
            if n < 0.0 {
                (&bolumler[1], true)
            } else if n == 0.0 {
                (&bolumler[2], false)
            } else {
                (&bolumler[0], false)
            }
        }
    };
    let (renk, b) = renk_al(bolum);
    let deger = if isaretsiz { n.abs() } else { n };
    let b = b.trim_end_matches(' ').to_string();
    if b.eq_ignore_ascii_case("general") || b.eq_ignore_ascii_case("genel") {
        return Gorunus { metin: genel(deger), renk };
    }
    if b.contains('@') && !b.contains(['0', '#', '?']) {
        return Gorunus { metin: duz_metin(&b).replace('@', &genel(deger)), renk };
    }
    let metin = if tarih_bicimi_mi(&b) { tarih_bicimle(deger, &b) } else { sayi_desen(deger, &b) };
    Gorunus { metin, renk }
}

/// Genel biçim: en çok 10 anlamlı basamak, çok büyük/küçükte bilimsel.
pub fn genel(n: f64) -> String {
    if !n.is_finite() {
        return "#SAYI!".into();
    }
    if n == 0.0 {
        return "0".into();
    }
    let a = n.abs();
    if !(1e-9..1e11).contains(&a) {
        let s = format!("{:.5E}", n);
        // 1.23457E11 → 1,23457E+11
        let (m, e) = s.split_once('E').unwrap_or((&s, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.');
        let e: i32 = e.parse().unwrap_or(0);
        return format!("{}E{}{:02}", m.replace('.', ","), if e < 0 { '-' } else { '+' }, e.abs());
    }
    let basamak = a.log10().floor() as i32 + 1;
    let ondalik = (10 - basamak).clamp(0, 10) as usize;
    let s = format!("{:.*}", ondalik, n);
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let s = if s == "-0" { "0".to_string() } else { s };
    s.replace('.', ",")
}

/// Genel biçim, `sigar` olana dek daha az basamakla; hiç sığmazsa `None`.
pub fn genel_sigan(n: f64, sigar: impl Fn(&str) -> bool) -> Option<String> {
    let a = n.abs();
    if (1e-9..1e11).contains(&a) {
        let basamak = a.log10().floor() as i32 + 1;
        for ondalik in (0..=(10 - basamak).clamp(0, 10) as usize).rev() {
            let s = format!("{:.*}", ondalik, n);
            let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
            if s == "0" || s == "-0" {
                break;
            }
            let s = s.replace('.', ",");
            if sigar(&s) {
                return Some(s);
            }
        }
    }
    for ondalik in (0..=5).rev() {
        let s = format!("{:.*E}", ondalik, n);
        let (m, e) = s.split_once('E').unwrap_or((&s, "0"));
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        let e: i32 = e.parse().unwrap_or(0);
        let s = format!("{}E{}{:02}", m.replace('.', ","), if e < 0 { '-' } else { '+' }, e.abs());
        if sigar(&s) {
            return Some(s);
        }
    }
    None
}

/// Sayı deseni: 0, #, ?, ., ,, %, E+00, kesir; sabit metinler başta ve sonda.
fn sayi_desen(n: f64, b: &str) -> String {
    // Öğelere ayır: yer tutucu bölgesi ve sabitler.
    #[derive(Clone)]
    enum Oge {
        Sabit(String),
        Yer(char),
    }
    let mut ogeler: Vec<Oge> = Vec::new();
    let mut k = b.chars().peekable();
    while let Some(c) = k.next() {
        match c {
            '"' => {
                let mut m = String::new();
                for d in k.by_ref() {
                    if d == '"' {
                        break;
                    }
                    m.push(d);
                }
                ogeler.push(Oge::Sabit(m));
            }
            '\\' => {
                if let Some(d) = k.next() {
                    ogeler.push(Oge::Sabit(d.to_string()));
                }
            }
            '_' => {
                k.next();
                ogeler.push(Oge::Sabit(" ".into()));
            }
            '*' => {
                k.next();
            }
            '0' | '#' | '?' | '.' | ',' | '/' => ogeler.push(Oge::Yer(c)),
            'E' | 'e' if matches!(k.peek(), Some('+' | '-')) => {
                let isaret = k.next().unwrap_or('+');
                ogeler.push(Oge::Yer('E'));
                ogeler.push(Oge::Yer(isaret));
            }
            '%' => ogeler.push(Oge::Sabit("%".into())),
            c => ogeler.push(Oge::Sabit(c.to_string())),
        }
    }
    let ilk = ogeler.iter().position(|o| matches!(o, Oge::Yer(c) if matches!(c, '0' | '#' | '?')));
    let son = ogeler.iter().rposition(|o| matches!(o, Oge::Yer(c) if matches!(c, '0' | '#' | '?')));
    let (Some(ilk), Some(son)) = (ilk, son) else {
        // Yer tutucu yok: yalnız sabit (ör. "-").
        return ogeler.iter().map(|o| match o { Oge::Sabit(s) => s.clone(), Oge::Yer(c) => c.to_string() }).collect();
    };
    let on: String = ogeler[..ilk].iter().map(|o| match o { Oge::Sabit(s) => s.clone(), Oge::Yer(c) => c.to_string() }).collect();
    // Sondaki virgüller binlere böler.
    let mut son_bolge = son;
    let mut bolen = 0;
    while matches!(ogeler.get(son_bolge + 1), Some(Oge::Yer(','))) {
        son_bolge += 1;
        bolen += 1;
    }
    let arka: String = ogeler[son_bolge + 1..].iter().map(|o| match o { Oge::Sabit(s) => s.clone(), Oge::Yer(c) => c.to_string() }).collect();
    let desen: String = ogeler[ilk..=son]
        .iter()
        .map(|o| match o {
            Oge::Yer(c) => *c,
            // Bölgenin içindeki sabitler (ör. boşluk) kesirde ayırıcıdır.
            Oge::Sabit(s) if s == " " => ' ',
            Oge::Sabit(_) => '\u{1}',
        })
        .collect();
    let yuzde = b.chars().filter(|&c| c == '%').count() as i32 - b.matches("\"%\"").count() as i32;
    let mut x = n * 100f64.powi(yuzde.max(0)) / 1000f64.powi(bolen);
    let eksi = x < 0.0 && !on.contains('-');
    x = x.abs();

    let govde = if let Some(e) = desen.find('E') {
        // Bilimsel: 0.00E+00
        let mant = &desen[..e];
        let us_deseni = &desen[e + 2..];
        let (ond_min, ond_max) = ondalik_say(mant);
        let us_bas = us_deseni.chars().filter(|&c| c == '0').count().max(1);
        let (m, us) = if x == 0.0 {
            (0.0, 0)
        } else {
            let mut us = x.log10().floor() as i32;
            let mut m = x / 10f64.powi(us);
            if round_to(m, ond_max) >= 10.0 {
                us += 1;
                m /= 10.0;
            }
            (m, us)
        };
        let isaret = if us < 0 { "-" } else if desen.as_bytes()[e + 1] == b'+' { "+" } else { "" };
        format!("{}E{}{:0w$}", ondalik_yaz(m, ond_min, ond_max, false, 1), isaret, us.abs(), w = us_bas)
    } else if let Some(bolu) = desen.find('/') {
        // Kesir: # ?/? ya da ?/?
        let payda_bas = desen[bolu + 1..].chars().filter(|c| matches!(c, '0' | '#' | '?')).count().max(1) as u32;
        let tam_var = desen[..bolu].trim_end_matches(['0', '#', '?']).contains(' ');
        let tam = if tam_var { x.trunc() } else { 0.0 };
        let kalan = x - tam;
        let azami_payda = 10u64.pow(payda_bas) - 1;
        let (mut pay, mut payda) = kesir(kalan, azami_payda);
        let mut tam = tam;
        if payda > 0 && pay == payda {
            tam += 1.0;
            pay = 0;
            payda = 1;
        }
        if !tam_var && payda > 0 {
            pay += (x.trunc() as u64) * payda;
        }
        if pay == 0 {
            if tam_var {
                format!("{}", tam as i64)
            } else {
                "0".into()
            }
        } else if tam_var && tam != 0.0 {
            format!("{} {}/{}", tam as i64, pay, payda)
        } else {
            format!("{pay}/{payda}")
        }
    } else {
        let (tam_d, ond_d) = match desen.find('.') {
            Some(p) => (&desen[..p], &desen[p + 1..]),
            None => (&desen[..], ""),
        };
        let gruplu = tam_d.contains(',');
        let tam_min = tam_d.chars().filter(|&c| c == '0').count();
        let (ond_min, ond_max) = ondalik_say(&format!(".{ond_d}"));
        let mut s = ondalik_yaz(x, ond_min, ond_max, gruplu, tam_min);
        if desen.contains('.') && ond_max == 0 {
            s.push(',');
        }
        s
    };
    let eksi = eksi && govde.chars().any(|c| c.is_ascii_digit() && c != '0');
    format!("{}{}{}{}", if eksi { "-" } else { "" }, on, govde, arka)
}

fn round_to(x: f64, ond: usize) -> f64 {
    yuvarla(x, ond as i32)
}

/// Excel'deki gibi yuvarlama (yarım sıfırdan uzağa, kayan nokta artığı temizlenmiş).
pub fn yuvarla(x: f64, n: i32) -> f64 {
    let k = 10f64.powi(n);
    let y: f64 = format!("{:.14e}", x * k).parse().unwrap_or(x * k);
    y.round() / k
}

/// ".00##" → (en az 2, en çok 4) ondalık.
fn ondalik_say(d: &str) -> (usize, usize) {
    match d.find('.') {
        None => (0, 0),
        Some(p) => {
            let o = &d[p + 1..];
            let en_az = o.chars().filter(|&c| c == '0').count();
            let en_cok = o.chars().filter(|c| matches!(c, '0' | '#' | '?')).count();
            (en_az, en_cok)
        }
    }
}

/// Türkçe ayırıcılarla sayı: 1.234,50
fn ondalik_yaz(x: f64, ond_min: usize, ond_max: usize, gruplu: bool, tam_min: usize) -> String {
    let s = format!("{:.*}", ond_max, yuvarla(x, ond_max as i32));
    let (tam, ond) = match s.split_once('.') {
        Some((t, o)) => (t.to_string(), o.trim_end_matches('0').to_string()),
        None => (s.clone(), String::new()),
    };
    let mut ond = ond;
    while ond.len() < ond_min {
        ond.push('0');
    }
    let tam = if tam == "0" && tam_min == 0 { String::new() } else { format!("{:0>w$}", tam, w = tam_min) };
    let tam = if gruplu { grupla(&tam) } else { tam };
    if ond.is_empty() {
        if tam.is_empty() {
            "0".into()
        } else {
            tam
        }
    } else {
        format!("{tam},{ond}")
    }
}

fn grupla(t: &str) -> String {
    let b: Vec<char> = t.chars().collect();
    let mut s = String::new();
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i).is_multiple_of(3) {
            s.push('.');
        }
        s.push(*c);
    }
    s
}

/// En yakın kesir (Stern–Brocot), payda en çok `azami`.
fn kesir(x: f64, azami: u64) -> (u64, u64) {
    if x <= 0.0 {
        return (0, 1);
    }
    let mut en_iyi = (0u64, 1u64, x);
    for payda in 1..=azami.min(9999) {
        let pay = (x * payda as f64).round() as u64;
        let fark = (x - pay as f64 / payda as f64).abs();
        if fark < en_iyi.2 - 1e-12 {
            en_iyi = (pay, payda, fark);
        }
        if fark < 1e-9 {
            break;
        }
    }
    (en_iyi.0, en_iyi.1)
}

// ------------------------------------------------------------------ tarih

/// Excel gün sırası → tarih ve saniye (1900 sistemi, 1900 artık yıl hatasıyla).
pub fn sira_tarih(n: f64) -> Option<(NaiveDate, u32)> {
    if !(0.0..2_958_466.0).contains(&n) {
        return None;
    }
    let mut gun = n.floor() as i64;
    let mut sn = ((n - n.floor()) * 86400.0).round() as u32;
    if sn >= 86400 {
        sn -= 86400;
        gun += 1;
    }
    let taban = if gun < 61 { NaiveDate::from_ymd_opt(1899, 12, 31)? } else { NaiveDate::from_ymd_opt(1899, 12, 30)? };
    Some((taban + Duration::days(gun), sn))
}

pub fn tarih_sira(t: NaiveDate) -> f64 {
    let taban = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default();
    let g = (t - taban).num_days();
    // 1 Mart 1900 öncesi (Excel'in hayali 29 Şubat 1900'ü yüzünden bir eksik).
    (if g < 61 { g - 1 } else { g }) as f64
}

pub fn simdi_sira() -> f64 {
    let s = chrono::Local::now().naive_local();
    tarih_sira(s.date()) + s.time().num_seconds_from_midnight() as f64 / 86400.0
}

fn tarih_bicimle(n: f64, b: &str) -> String {
    let Some((t, sn)) = sira_tarih(n) else { return "#".repeat(8) };
    let (saat, dk, san) = (sn / 3600, (sn / 60) % 60, sn % 60);
    let ogleden = {
        let u = b.to_ascii_uppercase();
        u.contains("AM/PM") || u.contains("A/P")
    };
    // Öğeler: (tür, uzunluk)
    let k: Vec<char> = b.chars().collect();
    let mut ogeler: Vec<(char, usize, String)> = Vec::new();
    let mut i = 0;
    while i < k.len() {
        let c = k[i];
        let lc = c.to_ascii_lowercase();
        match lc {
            '"' => {
                let mut m = String::new();
                i += 1;
                while i < k.len() && k[i] != '"' {
                    m.push(k[i]);
                    i += 1;
                }
                i += 1;
                ogeler.push(('L', 0, m));
            }
            '\\' => {
                ogeler.push(('L', 0, k.get(i + 1).map(|c| c.to_string()).unwrap_or_default()));
                i += 2;
            }
            '[' => {
                let mut m = String::new();
                i += 1;
                while i < k.len() && k[i] != ']' {
                    m.push(k[i]);
                    i += 1;
                }
                i += 1;
                let l = m.to_ascii_lowercase();
                let toplam_saat = (n * 24.0).floor() as i64;
                let deger = match l.chars().next() {
                    Some('h') => toplam_saat,
                    Some('m') => (n * 1440.0).floor() as i64,
                    _ => (n * 86400.0).round() as i64,
                };
                ogeler.push(('H', 0, format!("{:0w$}", deger, w = l.len())));
            }
            'y' | 'm' | 'd' | 'h' | 's' => {
                let mut u = 1;
                while i + u < k.len() && k[i + u].to_ascii_lowercase() == lc {
                    u += 1;
                }
                ogeler.push((lc, u, String::new()));
                i += u;
            }
            'a' if k[i..].iter().take(5).collect::<String>().eq_ignore_ascii_case("AM/PM") => {
                ogeler.push(('L', 0, match (super::formul::turkce_adlar(), saat < 12) { (true, true) => "ÖÖ", (true, _) => "ÖS", (_, true) => "AM", _ => "PM" }.into()));
                i += 5;
            }
            'a' if k[i..].iter().take(3).collect::<String>().eq_ignore_ascii_case("A/P") => {
                ogeler.push(('L', 0, match (super::formul::turkce_adlar(), saat < 12) { (true, true) => "Ö", (true, _) => "S", (_, true) => "A", _ => "P" }.into()));
                i += 3;
            }
            '.' if k.get(i + 1) == Some(&'0') => {
                let mut u = 0;
                i += 1;
                while i < k.len() && k[i] == '0' {
                    u += 1;
                    i += 1;
                }
                let kesir = (n * 86400.0).fract();
                let s = format!("{:.*}", u, kesir);
                ogeler.push(('L', 0, format!(",{}", s.split_once('.').map(|x| x.1).unwrap_or(""))));
            }
            _ => {
                ogeler.push(('L', 0, c.to_string()));
                i += 1;
            }
        }
    }
    // "m" saatten sonra ya da saniyeden önceyse dakikadır.
    let mut dakika = vec![false; ogeler.len()];
    for j in 0..ogeler.len() {
        if ogeler[j].0 == 'm' {
            let once = ogeler[..j].iter().rev().find(|o| o.0 != 'L').map(|o| o.0);
            let sonra = ogeler[j + 1..].iter().find(|o| o.0 != 'L').map(|o| o.0);
            dakika[j] = matches!(once, Some('h' | 'H')) || sonra == Some('s');
        }
    }
    let saat12 = if ogleden { (saat + 11) % 12 + 1 } else { saat };
    let mut s = String::new();
    for (j, (tur, u, m)) in ogeler.iter().enumerate() {
        match tur {
            'L' | 'H' => s.push_str(m),
            'y' => {
                if *u <= 2 {
                    s.push_str(&format!("{:02}", t.year() % 100));
                } else {
                    s.push_str(&format!("{:04}", t.year()));
                }
            }
            'm' if dakika[j] => s.push_str(&if *u >= 2 { format!("{dk:02}") } else { dk.to_string() }),
            'm' => {
                let ay = t.month0() as usize;
                match u {
                    1 => s.push_str(&(ay + 1).to_string()),
                    2 => s.push_str(&format!("{:02}", ay + 1)),
                    3 => s.extend(AYLAR[ay].chars().take(3)),
                    5 => s.extend(AYLAR[ay].chars().take(1)),
                    _ => s.push_str(AYLAR[ay]),
                }
            }
            'd' => {
                let g = t.weekday().num_days_from_monday() as usize;
                match u {
                    1 => s.push_str(&t.day().to_string()),
                    2 => s.push_str(&format!("{:02}", t.day())),
                    3 => s.extend(GUNLER[g].chars().take(3)),
                    _ => s.push_str(GUNLER[g]),
                }
            }
            'h' => s.push_str(&if *u >= 2 { format!("{saat12:02}") } else { saat12.to_string() }),
            's' => s.push_str(&if *u >= 2 { format!("{san:02}") } else { san.to_string() }),
            _ => {}
        }
    }
    s
}

// ------------------------------------------------------------------ girdi

/// Hücreye yazılanı tanır: (içerik, önerilen sayı biçimi).
/// Formül (`=`) çağıran tarafından ayrıca çözümlenir.
pub fn girdi_coz(s: &str) -> (Icerik, Option<&'static str>) {
    let t = s.trim();
    if s.is_empty() {
        return (Icerik::Bos, None);
    }
    if let Some(m) = s.strip_prefix('\'') {
        return (Icerik::Metin(m.into()), None);
    }
    match buyuk(t).as_str() {
        "DOĞRU" | "TRUE" => return (Icerik::Mantik(true), None),
        "YANLIŞ" | "FALSE" => return (Icerik::Mantik(false), None),
        _ => {}
    }
    if let Some(h) = super::model::Hata::coz(t) {
        return (Icerik::Hata(h), None);
    }
    if let Some((n, b)) = sayi_tani(t) {
        return (Icerik::Sayi(n), b);
    }
    if let Some((n, b)) = tarih_tani(t) {
        return (Icerik::Sayi(n), Some(b));
    }
    (Icerik::Metin(s.into()), None)
}

/// "1.234,5", "-12", "%15", "15%", "1.250 ₺", "3,5 TL", "1E3".
pub fn sayi_tani(t: &str) -> Option<(f64, Option<&'static str>)> {
    let mut s = t.trim().to_string();
    let mut bicim = None;
    let mut yuzde = false;
    if let Some(g) = s.strip_prefix('%').or_else(|| s.strip_suffix('%')) {
        s = g.trim().to_string();
        yuzde = true;
    }
    for p in ["₺", "TL", "tl"] {
        if let Some(g) = s.strip_suffix(p).or_else(|| s.strip_prefix(p)) {
            s = g.trim().to_string();
            bicim = Some(PARA);
            break;
        }
    }
    let (eksi, govde) = match s.strip_prefix('-') {
        Some(g) => (true, g.trim()),
        None => (false, s.strip_prefix('+').unwrap_or(&s).trim()),
    };
    if govde.is_empty() || !govde.chars().next().is_some_and(|c| c.is_ascii_digit() || c == ',') {
        return None;
    }
    let n = sayi_govdesi(govde)?;
    let mut n = if eksi { -n } else { n };
    if yuzde {
        n /= 100.0;
        bicim = Some(if (n * 100.0).fract() == 0.0 { YUZDE } else { YUZDE2 });
    } else if bicim.is_none() && govde.contains('.') && govde.matches('.').count() >= 1 && binlik_mi(govde) {
        bicim = Some(if govde.contains(',') { SAYI } else { BINLIK });
    }
    Some((n, bicim))
}

/// Binlik noktalar doğru mu: 1.234.567(,89)
fn binlik_mi(g: &str) -> bool {
    let tam = g.split(',').next().unwrap_or("");
    let parca: Vec<&str> = tam.split('.').collect();
    parca.len() > 1 && !parca[0].is_empty() && parca[0].len() <= 3 && parca[1..].iter().all(|p| p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn sayi_govdesi(g: &str) -> Option<f64> {
    if !g.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'e' | b'E' | b'+' | b'-')) {
        return None;
    }
    let s = if g.contains(',') {
        // Türkçe: nokta binlik, virgül ondalık.
        if g.contains('.') && !binlik_mi(g) {
            return None;
        }
        if g.matches(',').count() > 1 {
            return None;
        }
        g.replace('.', "").replace(',', ".")
    } else if binlik_mi(g) {
        g.replace('.', "")
    } else if g.matches('.').count() == 1 {
        // 3.5 → 3,5 (nokta ondalık alışkanlığı)
        g.to_string()
    } else if g.contains('.') {
        return None;
    } else {
        g.to_string()
    };
    s.parse().ok().filter(|n: &f64| n.is_finite())
}

/// "12.03.2026", "12/3/26", "2026-03-12", "14:30", "12.03.2026 14:30".
pub fn tarih_tani(t: &str) -> Option<(f64, &'static str)> {
    let (gun, saat) = match t.split_once(' ') {
        Some((a, b)) => (Some(a.trim()), Some(b.trim())),
        None if t.contains(':') => (None, Some(t)),
        None => (Some(t), None),
    };
    let mut n = 0.0;
    let mut bicim = TARIH;
    if let Some(g) = gun {
        let p: Vec<&str> = g.split(['.', '/', '-']).collect();
        if p.len() != 3 || !p.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let (y, m, d) = if p[0].len() == 4 {
            (p[0].parse::<i32>().ok()?, p[1].parse::<u32>().ok()?, p[2].parse::<u32>().ok()?)
        } else {
            let mut y: i32 = p[2].parse().ok()?;
            if p[2].len() <= 2 {
                y += if y < 30 { 2000 } else { 1900 };
            }
            (y, p[1].parse().ok()?, p[0].parse().ok()?)
        };
        n += tarih_sira(NaiveDate::from_ymd_opt(y, m, d)?);
    }
    if let Some(s) = saat {
        let p: Vec<&str> = s.split(':').collect();
        if !(2..=3).contains(&p.len()) || !p.iter().all(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let h: u32 = p[0].parse().ok()?;
        let m: u32 = p[1].parse().ok()?;
        let sn: u32 = p.get(2).map_or(Some(0), |x| x.parse().ok())?;
        if h > 23 && gun.is_some() || m > 59 || sn > 59 {
            return None;
        }
        n += (h * 3600 + m * 60 + sn) as f64 / 86400.0;
        bicim = match (gun.is_some(), p.len()) {
            (true, _) => TARIH_SAAT,
            (false, 3) => SAAT_SN,
            _ => SAAT,
        };
    }
    Some((n, bicim))
}

/// Formül çubuğunda gösterilecek girdi metni (sayının biçimsiz hali, tarihler tarih olarak).
pub fn girdi_metni(icerik: &Icerik, kod: &str) -> String {
    match icerik {
        Icerik::Bos => String::new(),
        Icerik::Sayi(n) => {
            let b = bolumlere_ayir(kod).into_iter().next().unwrap_or_default();
            let (_, b) = renk_al(&b);
            if !b.is_empty() && tarih_bicimi_mi(&b) && !b.contains(['0', '#']) {
                let saatli = b.to_ascii_lowercase().contains('h');
                let gunlu = b.to_ascii_lowercase().contains(['d', 'y']);
                let k = match (gunlu, saatli) {
                    (true, true) => "dd.mm.yyyy hh:mm:ss",
                    (false, true) => "hh:mm:ss",
                    _ => TARIH,
                };
                return tarih_bicimle(*n, k);
            }
            if b.contains('%') {
                return format!("{}%", genel(n * 100.0));
            }
            genel_tam(*n)
        }
        Icerik::Metin(m) => {
            // Sayı ya da formül gibi görünen metin ' ile korunur.
            if m.starts_with('=') || sayi_tani(m).is_some() || tarih_tani(m).is_some() {
                format!("'{m}")
            } else {
                m.to_string()
            }
        }
        Icerik::Mantik(b) => mantik_metni(*b).into(),
        Icerik::Hata(h) => h.yerel().into(),
        Icerik::Formul(e) => format!("={}", super::formul::yaz(e, true)),
    }
}

/// Düzenleme için tam duyarlıklı sayı (15 anlamlı basamak).
fn genel_tam(n: f64) -> String {
    let s = format!("{}", n);
    let s = if s.contains('e') { format!("{:E}", n) } else { s };
    s.replace('.', ",")
}

#[cfg(test)]
mod testler {

    #[test]
    fn genel_sigan_basamak_azaltir() {
        let en = |k: usize| move |m: &str| m.chars().count() <= k;
        assert_eq!(genel_sigan(83.333333333, en(5)).as_deref(), Some("83,33"));
        assert_eq!(genel_sigan(83.333333333, en(2)).as_deref(), Some("83"));
        assert_eq!(genel_sigan(123456789.0, en(7)).as_deref(), Some("1,2E+08"));
        assert_eq!(genel_sigan(0.000123, en(6)).as_deref(), Some("0,0001"));
        assert_eq!(genel_sigan(123456.0, en(1)), None);
    }

    use super::*;

    fn b(n: f64, k: &str) -> String {
        bicimle(&Deger::Sayi(n), k).metin
    }

    #[test]
    fn sayi_bicimleri() {
        assert_eq!(b(1234.5, ""), "1234,5");
        assert_eq!(b(1234.5, "#,##0.00"), "1.234,50");
        assert_eq!(b(-1234.5, "#,##0"), "-1.235");
        assert_eq!(b(0.256, "0%"), "26%");
        assert_eq!(b(0.256, "0.00%"), "25,60%");
        assert_eq!(b(1250.0, PARA), "1.250,00 ₺");
        assert_eq!(b(12345.0, "0.00E+00"), "1,23E+04");
        assert_eq!(b(-5.0, "#,##0;[Red]-#,##0"), "-5");
        assert_eq!(bicimle(&Deger::Sayi(-5.0), "#,##0;[Red]-#,##0").renk, Some(0xFF0000));
        assert_eq!(b(0.0, "#,##0;-#,##0;\"-\""), "-");
        assert_eq!(b(1.5, "# ?/?"), "1 1/2");
        assert_eq!(b(7.0, "000"), "007");
        assert_eq!(b(1.0 / 3.0, ""), "0,3333333333");
        assert_eq!(b(123456789012.0, ""), "1,23457E+11");
        assert_eq!(b(1500000.0, "#,##0,\" B\""), "1.500 B");
    }

    #[test]
    fn tarihler() {
        // 45000 = 15.03.2023
        assert_eq!(b(45000.0, TARIH), "15.03.2023");
        assert_eq!(b(45000.75, TARIH_SAAT), "15.03.2023 18:00");
        assert_eq!(b(45000.0, "d mmmm yyyy dddd"), "15 Mart 2023 Çarşamba");
        assert_eq!(b(0.5, "h:mm AM/PM"), "12:00 ÖS");
        assert_eq!(b(1.25, "[h]:mm"), "30:00");
        assert_eq!(b(61.0, TARIH), "01.03.1900");
        assert_eq!(tarih_sira(NaiveDate::from_ymd_opt(2023, 3, 15).unwrap()), 45000.0);
    }

    #[test]
    fn girdi_tanima() {
        let s = |t: &str| match girdi_coz(t) {
            (Icerik::Sayi(n), b) => Some((n, b)),
            _ => None,
        };
        assert_eq!(s("12,5"), Some((12.5, None)));
        assert_eq!(s("1.234,5"), Some((1234.5, Some(SAYI))));
        assert_eq!(s("1.234"), Some((1234.0, Some(BINLIK))));
        assert_eq!(s("3.5"), Some((3.5, None)));
        assert_eq!(s("%15"), Some((0.15, Some(YUZDE))));
        assert_eq!(s("1.250 ₺"), Some((1250.0, Some(PARA))));
        assert_eq!(s("15.03.2023"), Some((45000.0, Some(TARIH))));
        assert_eq!(s("18:00"), Some((0.75, Some(SAAT))));
        assert!(matches!(girdi_coz("ali"), (Icerik::Metin(_), None)));
        assert!(matches!(girdi_coz("doğru"), (Icerik::Mantik(true), None)));
        assert!(matches!(girdi_coz("1.2.3.4"), (Icerik::Metin(_), None)));
        assert!(matches!(girdi_coz("'12"), (Icerik::Metin(_), None)));
        assert_eq!(girdi_metni(&Icerik::Sayi(45000.0), TARIH), "15.03.2023");
        assert_eq!(girdi_metni(&Icerik::Sayi(0.15), YUZDE), "15%");
        assert_eq!(girdi_metni(&Icerik::Metin("12".into()), ""), "'12");
    }
}
