//! Denklemler: doğrusal yazım ("x=(-b±√(b^2-4ac))/(2a)") ↔ Office Math (OMML).
//!
//! Yazıt denklemi doğrusal metin olarak tutar ve ekranda üst/alt simge
//! karakterleriyle gösterir; DOCX'e kesir, üs, alt simge ve kök yapılarıyla
//! (`m:f`, `m:sSup`, `m:sSub`, `m:rad`, `m:d`) yazar, Word bunları gerçek
//! denklem olarak açar.

use roxmltree::Node;

pub const M_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum D {
    Metin(String),
    /// Görünmez gruplama: `{…}`
    Grup(Vec<D>),
    /// Görünür parantez: `(…)`
    Parantez(Vec<D>),
    Kesir(Box<D>, Box<D>),
    Ust(Box<D>, Box<D>),
    Alt(Box<D>, Box<D>),
    Kok(Box<D>),
}

struct Cozucu {
    c: Vec<char>,
    i: usize,
}

impl Cozucu {
    fn dizi(&mut self, son: Option<char>) -> Vec<D> {
        let mut ogeler = Vec::new();
        while self.i < self.c.len() {
            let c = self.c[self.i];
            if Some(c) == son {
                self.i += 1;
                break;
            }
            if c.is_whitespace() {
                self.i += 1;
                continue;
            }
            let Some(mut d) = self.atom() else { continue };
            loop {
                match self.c.get(self.i) {
                    Some('^') => {
                        self.i += 1;
                        let a = self.atom().unwrap_or(D::Metin(String::new()));
                        d = D::Ust(Box::new(d), Box::new(a));
                    }
                    Some('_') => {
                        self.i += 1;
                        let a = self.atom().unwrap_or(D::Metin(String::new()));
                        d = D::Alt(Box::new(d), Box::new(a));
                    }
                    _ => break,
                }
            }
            ogeler.push(d);
        }
        kesirleri_kur(ogeler)
    }

    fn atom(&mut self) -> Option<D> {
        while self.c.get(self.i).is_some_and(|c| c.is_whitespace()) {
            self.i += 1;
        }
        let c = *self.c.get(self.i)?;
        self.i += 1;
        Some(match c {
            '(' => D::Parantez(self.dizi(Some(')'))),
            '{' => D::Grup(self.dizi(Some('}'))),
            '√' => D::Kok(Box::new(self.atom().unwrap_or(D::Metin(String::new())))),
            c if c.is_ascii_digit() => {
                let mut s = c.to_string();
                while let Some(&n) = self.c.get(self.i) {
                    let ondalik = (n == '.' || n == ',') && self.c.get(self.i + 1).is_some_and(|c| c.is_ascii_digit());
                    if !n.is_ascii_digit() && !ondalik {
                        break;
                    }
                    s.push(n);
                    self.i += 1;
                }
                D::Metin(s)
            }
            c => D::Metin(c.to_string()),
        })
    }
}

/// `a / b` → kesir (soldan sağa).
fn kesirleri_kur(ogeler: Vec<D>) -> Vec<D> {
    let mut cikti: Vec<D> = Vec::new();
    let mut it = ogeler.into_iter().peekable();
    while let Some(d) = it.next() {
        if d == D::Metin("/".into()) && !cikti.is_empty() && it.peek().is_some() {
            let pay = cikti.pop().expect("pay");
            let payda = it.next().expect("payda");
            cikti.push(D::Kesir(Box::new(pay), Box::new(payda)));
        } else {
            cikti.push(d);
        }
    }
    cikti
}

/// Doğrusal yazımın ağacı (çizim için).
pub(crate) fn agac(s: &str) -> Vec<D> {
    coz(s)
}

fn coz(s: &str) -> Vec<D> {
    Cozucu { c: s.chars().collect(), i: 0 }.dizi(None)
}

/// Kesir payı, üs, kök içi: dış parantez yazılmaz.
pub(crate) fn ic(d: &D) -> Vec<D> {
    match d {
        D::Parantez(v) | D::Grup(v) => v.clone(),
        d => vec![d.clone()],
    }
}

fn kacir(s: &str, x: &mut String) {
    for c in s.chars() {
        match c {
            '&' => x.push_str("&amp;"),
            '<' => x.push_str("&lt;"),
            '>' => x.push_str("&gt;"),
            '"' => x.push_str("&quot;"),
            c if (c as u32) < 0x20 => {}
            c => x.push(c),
        }
    }
}

fn omml_dizi(v: &[D], x: &mut String) {
    let mut metin = String::new();
    let bosalt = |metin: &mut String, x: &mut String| {
        if !metin.is_empty() {
            x.push_str("<m:r><m:t>");
            kacir(metin, x);
            x.push_str("</m:t></m:r>");
            metin.clear();
        }
    };
    for d in v {
        match d {
            D::Metin(t) => metin.push_str(&t.replace('-', "−").replace('*', "·")),
            d => {
                bosalt(&mut metin, x);
                omml(d, x);
            }
        }
    }
    bosalt(&mut metin, x);
}

fn omml(d: &D, x: &mut String) {
    match d {
        D::Metin(_) => omml_dizi(std::slice::from_ref(d), x),
        D::Grup(v) => omml_dizi(v, x),
        D::Parantez(v) => {
            x.push_str("<m:d><m:e>");
            omml_dizi(v, x);
            x.push_str("</m:e></m:d>");
        }
        D::Kesir(a, b) => {
            x.push_str("<m:f><m:num>");
            omml_dizi(&ic(a), x);
            x.push_str("</m:num><m:den>");
            omml_dizi(&ic(b), x);
            x.push_str("</m:den></m:f>");
        }
        D::Ust(t, u) => {
            if let D::Alt(t2, a) = t.as_ref() {
                x.push_str("<m:sSubSup><m:e>");
                omml(t2, x);
                x.push_str("</m:e><m:sub>");
                omml_dizi(&ic(a), x);
                x.push_str("</m:sub><m:sup>");
                omml_dizi(&ic(u), x);
                x.push_str("</m:sup></m:sSubSup>");
            } else {
                x.push_str("<m:sSup><m:e>");
                omml(t, x);
                x.push_str("</m:e><m:sup>");
                omml_dizi(&ic(u), x);
                x.push_str("</m:sup></m:sSup>");
            }
        }
        D::Alt(t, a) => {
            x.push_str("<m:sSub><m:e>");
            omml(t, x);
            x.push_str("</m:e><m:sub>");
            omml_dizi(&ic(a), x);
            x.push_str("</m:sub></m:sSub>");
        }
        D::Kok(k) => {
            x.push_str(r#"<m:rad><m:radPr><m:degHide m:val="1"/></m:radPr><m:deg/><m:e>"#);
            omml_dizi(&ic(k), x);
            x.push_str("</m:e></m:rad>");
        }
    }
}

/// Doğrusal denklemden `m:oMath` içeriği.
pub fn omml_yaz(dogrusal: &str) -> String {
    let mut x = String::new();
    omml_dizi(&coz(dogrusal), &mut x);
    x
}

/// Ortalanmış denklem paragrafı.
pub fn paragraf_xml(dogrusal: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr><m:oMathPara xmlns:m="{M_NS}"><m:oMath>{}</m:oMath></m:oMathPara></w:p>"#,
        omml_yaz(dogrusal)
    )
}

// ---------------------------------------------------------------- gösterim

const UST: &[(char, char)] = &[
    ('0', '⁰'), ('1', '¹'), ('2', '²'), ('3', '³'), ('4', '⁴'), ('5', '⁵'), ('6', '⁶'), ('7', '⁷'), ('8', '⁸'),
    ('9', '⁹'), ('+', '⁺'), ('-', '⁻'), ('−', '⁻'), ('=', '⁼'), ('(', '⁽'), (')', '⁾'), ('n', 'ⁿ'), ('i', 'ⁱ'),
    ('a', 'ᵃ'), ('b', 'ᵇ'), ('c', 'ᶜ'), ('d', 'ᵈ'), ('e', 'ᵉ'), ('f', 'ᶠ'), ('g', 'ᵍ'), ('h', 'ʰ'), ('j', 'ʲ'),
    ('k', 'ᵏ'), ('l', 'ˡ'), ('m', 'ᵐ'), ('o', 'ᵒ'), ('p', 'ᵖ'), ('r', 'ʳ'), ('s', 'ˢ'), ('t', 'ᵗ'), ('u', 'ᵘ'),
    ('v', 'ᵛ'), ('w', 'ʷ'), ('x', 'ˣ'), ('y', 'ʸ'), ('z', 'ᶻ'),
];
const ALT: &[(char, char)] = &[
    ('0', '₀'), ('1', '₁'), ('2', '₂'), ('3', '₃'), ('4', '₄'), ('5', '₅'), ('6', '₆'), ('7', '₇'), ('8', '₈'),
    ('9', '₉'), ('+', '₊'), ('-', '₋'), ('−', '₋'), ('=', '₌'), ('(', '₍'), (')', '₎'), ('a', 'ₐ'), ('e', 'ₑ'),
    ('h', 'ₕ'), ('i', 'ᵢ'), ('j', 'ⱼ'), ('k', 'ₖ'), ('l', 'ₗ'), ('m', 'ₘ'), ('n', 'ₙ'), ('o', 'ₒ'), ('p', 'ₚ'),
    ('r', 'ᵣ'), ('s', 'ₛ'), ('t', 'ₜ'), ('u', 'ᵤ'), ('v', 'ᵥ'), ('x', 'ₓ'),
];

fn simgele(s: &str, tablo: &[(char, char)], yedek: &str) -> String {
    let donusum: Option<String> =
        s.chars().filter(|c| !c.is_whitespace()).map(|c| tablo.iter().find(|(a, _)| *a == c).map(|(_, b)| *b)).collect();
    donusum.unwrap_or_else(|| format!("{yedek}({s})"))
}

/// Paranteze gerek yok: tek karakter, sayı ya da harf dizisi (ardında üs/alt simge olabilir).
fn tek_parca(s: &str) -> bool {
    let govde = s.trim_end_matches(|c| "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓ".contains(c));
    govde.chars().count() <= 1
        || govde.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',')
        || govde.chars().all(char::is_alphabetic)
}

fn sarmala(s: String) -> String {
    if tek_parca(&s) { s } else { format!("({s})") }
}

fn goster_dizi(v: &[D]) -> String {
    let mut s = String::new();
    for d in v {
        match d {
            D::Metin(t) => {
                let t = t.replace('-', "−").replace('*', "·");
                if matches!(t.as_str(), "=" | "+" | "−" | "±" | "×" | "÷" | "<" | ">" | "≤" | "≥" | "≠" | "≈" | "·") {
                    let geri = s.trim_end().len();
                    s.truncate(geri);
                    // Baştaki eksi işareti (−b) boşluksuz kalır.
                    if s.is_empty() || s.ends_with('(') || s.ends_with("= ") {
                        s.push_str(&t);
                    } else {
                        s.push_str(&format!(" {t} "));
                    }
                } else {
                    s.push_str(&t);
                }
            }
            d => s.push_str(&goster(d)),
        }
    }
    s.trim().to_string()
}

fn goster(d: &D) -> String {
    match d {
        D::Metin(_) => goster_dizi(std::slice::from_ref(d)),
        D::Grup(v) => goster_dizi(v),
        D::Parantez(v) => format!("({})", goster_dizi(v)),
        D::Kesir(a, b) => format!("{} / {}", sarmala(goster_dizi(&ic(a))), sarmala(goster_dizi(&ic(b)))),
        D::Ust(t, u) => format!("{}{}", goster(t), simgele(&goster_dizi(&ic(u)), UST, "^")),
        D::Alt(t, a) => format!("{}{}", goster(t), simgele(&goster_dizi(&ic(a)), ALT, "_")),
        D::Kok(k) => format!("√{}", sarmala(goster_dizi(&ic(k)))),
    }
}

/// Ekranda gösterilecek biçim: "x = (−b ± √(b² − 4ac)) / (2a)".
pub fn gorunum(dogrusal: &str) -> String {
    goster_dizi(&coz(dogrusal))
}

// ---------------------------------------------------------------- MathML (ODF formülü)

fn mathml_metin(t: &str, x: &mut String) {
    let t = t.replace('-', "−").replace('*', "·");
    let mut it = t.chars().peekable();
    while let Some(c) = it.next() {
        if c.is_ascii_digit() {
            let mut s = c.to_string();
            while let Some(&n) = it.peek() {
                if n.is_ascii_digit() || n == '.' || n == ',' {
                    s.push(n);
                    it.next();
                } else {
                    break;
                }
            }
            x.push_str("<mn>");
            kacir(&s, x);
            x.push_str("</mn>");
        } else if c.is_alphabetic() {
            x.push_str("<mi>");
            kacir(&c.to_string(), x);
            x.push_str("</mi>");
        } else if !c.is_whitespace() {
            x.push_str("<mo>");
            kacir(&c.to_string(), x);
            x.push_str("</mo>");
        }
    }
}

fn mathml_dizi(v: &[D], x: &mut String) {
    x.push_str("<mrow>");
    for d in v {
        mathml(d, x);
    }
    x.push_str("</mrow>");
}

fn mathml(d: &D, x: &mut String) {
    match d {
        D::Metin(t) => mathml_metin(t, x),
        D::Grup(v) => mathml_dizi(v, x),
        D::Parantez(v) => {
            x.push_str(r#"<mrow><mo fence="true" stretchy="true">(</mo>"#);
            mathml_dizi(v, x);
            x.push_str(r#"<mo fence="true" stretchy="true">)</mo></mrow>"#);
        }
        D::Kesir(a, b) => {
            x.push_str("<mfrac>");
            mathml_dizi(&ic(a), x);
            mathml_dizi(&ic(b), x);
            x.push_str("</mfrac>");
        }
        D::Ust(t, u) => {
            if let D::Alt(t2, a) = t.as_ref() {
                x.push_str("<msubsup>");
                mathml(t2, x);
                mathml_dizi(&ic(a), x);
                mathml_dizi(&ic(u), x);
                x.push_str("</msubsup>");
            } else {
                x.push_str("<msup>");
                mathml(t, x);
                mathml_dizi(&ic(u), x);
                x.push_str("</msup>");
            }
        }
        D::Alt(t, a) => {
            x.push_str("<msub>");
            mathml(t, x);
            mathml_dizi(&ic(a), x);
            x.push_str("</msub>");
        }
        D::Kok(k) => {
            x.push_str("<msqrt>");
            mathml_dizi(&ic(k), x);
            x.push_str("</msqrt>");
        }
    }
}

pub const MATHML_NS: &str = "http://www.w3.org/1998/Math/MathML";

/// ODF formül nesnesinin `content.xml`'i (LibreOffice Math açar).
pub fn mathml_belge(dogrusal: &str) -> String {
    let mut x = String::new();
    mathml_dizi(&coz(dogrusal), &mut x);
    let mut ann = String::new();
    kacir(dogrusal, &mut ann);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><math xmlns="{MATHML_NS}" display="block"><semantics>{x}<annotation encoding="Yazit">{ann}</annotation></semantics></math>"#
    )
}

fn mathml_dugum(n: Node) -> String {
    if !n.is_element() {
        return String::new();
    }
    let cocuklar: Vec<Node> = n.children().filter(Node::is_element).collect();
    let alt = |i: usize| cocuklar.get(i).map(|c| mathml_dugum(*c)).unwrap_or_default();
    match n.tag_name().name() {
        "mi" | "mn" | "mo" | "mtext" | "ms" => {
            let t: String = n.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect();
            t.trim().replace('−', "-")
        }
        "mfrac" => format!("{}/{}", sar(alt(0)), sar(alt(1))),
        "msup" => format!("{}^{}", alt(0), sar(alt(1))),
        "msub" => format!("{}_{}", alt(0), sar(alt(1))),
        "msubsup" => format!("{}_{}^{}", alt(0), sar(alt(1)), sar(alt(2))),
        "msqrt" => format!("√{}", sar(cocuklar.iter().map(|c| mathml_dugum(*c)).collect())),
        "mroot" => format!("√{}", sar(alt(0))),
        "mfenced" => {
            let bas = n.attribute("open").unwrap_or("(");
            let son = n.attribute("close").unwrap_or(")");
            format!("{bas}{}{son}", cocuklar.iter().map(|c| mathml_dugum(*c)).collect::<Vec<_>>().join(","))
        }
        "annotation" | "annotation-xml" => String::new(),
        _ => cocuklar.iter().map(|c| mathml_dugum(*c)).collect(),
    }
}

/// MathML'den doğrusal yazım (Yazıt'ın kendi açıklaması varsa o).
pub fn mathml_oku(math: Node) -> String {
    if let Some(a) = math.descendants().find(|d| d.tag_name().name() == "annotation" && d.attribute("encoding") == Some("Yazit")) {
        return a.text().unwrap_or("").to_string();
    }
    mathml_dugum(math).trim().to_string()
}

// ---------------------------------------------------------------- okuma

fn m(n: &Node, ad: &str) -> bool {
    n.is_element() && n.tag_name().namespace() == Some(M_NS) && n.tag_name().name() == ad
}

fn cocuk<'a, 'i>(n: Node<'a, 'i>, ad: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| m(c, ad))
}

fn ozellik(n: Node, pr: &str, ad: &str) -> Option<String> {
    let p = cocuk(n, pr)?;
    let e = cocuk(p, ad)?;
    e.attribute((M_NS, "val")).map(str::to_string)
}

fn sar(s: String) -> String {
    if s.chars().count() <= 1 || s.chars().all(|c| c.is_ascii_digit()) || s.chars().all(|c| c.is_alphabetic()) { s } else { format!("({s})") }
}

fn alt_metin(n: Node, ad: &str) -> String {
    cocuk(n, ad).map(dogrusal_dugum).unwrap_or_default()
}

fn dogrusal_dugum(n: Node) -> String {
    if !n.is_element() {
        return String::new();
    }
    if n.tag_name().namespace() != Some(M_NS) {
        // w:r içindeki metin (m:r'nin w:rPr'si) ya da bilinmeyen: içindeki m:t'ler.
        return n.children().map(dogrusal_dugum).collect();
    }
    match n.tag_name().name() {
        "t" => n.text().unwrap_or("").replace('−', "-"),
        "rPr" | "ctrlPr" | "fPr" | "sSupPr" | "sSubPr" | "sSubSupPr" | "radPr" | "dPr" | "naryPr" | "funcPr"
        | "oMathParaPr" | "deg" => String::new(),
        "f" => format!("{}/{}", sar(alt_metin(n, "num")), sar(alt_metin(n, "den"))),
        "sSup" => format!("{}^{}", alt_metin(n, "e"), sar(alt_metin(n, "sup"))),
        "sSub" => format!("{}_{}", alt_metin(n, "e"), sar(alt_metin(n, "sub"))),
        "sSubSup" => format!("{}_{}^{}", alt_metin(n, "e"), sar(alt_metin(n, "sub")), sar(alt_metin(n, "sup"))),
        "rad" => format!("√{}", sar(alt_metin(n, "e"))),
        "d" => {
            let bas = ozellik(n, "dPr", "begChr").unwrap_or_else(|| "(".into());
            let son = ozellik(n, "dPr", "endChr").unwrap_or_else(|| ")".into());
            let ara = ozellik(n, "dPr", "sepChr").unwrap_or_else(|| "|".into());
            let ic: Vec<String> = n.children().filter(|c| m(c, "e")).map(dogrusal_dugum).collect();
            format!("{bas}{}{son}", ic.join(&ara))
        }
        "nary" => {
            let simge = ozellik(n, "naryPr", "chr").unwrap_or_else(|| "∫".into());
            let mut s = simge;
            if let Some(a) = cocuk(n, "sub").map(dogrusal_dugum).filter(|a| !a.is_empty()) {
                s.push_str(&format!("_{}", sar(a)));
            }
            if let Some(u) = cocuk(n, "sup").map(dogrusal_dugum).filter(|u| !u.is_empty()) {
                s.push_str(&format!("^{}", sar(u)));
            }
            s.push(' ');
            s.push_str(&alt_metin(n, "e"));
            s
        }
        "func" => format!("{} {}", alt_metin(n, "fName"), alt_metin(n, "e")),
        _ => n.children().map(dogrusal_dugum).collect(),
    }
}

/// Paragraftaki denklem(ler)in doğrusal yazımı.
pub fn oku(p: Node) -> Option<String> {
    let parcalar: Vec<String> = p
        .descendants()
        .filter(|d| m(d, "oMath") && !d.ancestors().skip(1).any(|a| m(&a, "oMath")))
        .map(|d| dogrusal_dugum(d).trim().to_string())
        .collect();
    (!parcalar.is_empty()).then(|| parcalar.join("  "))
}

/// Ekle → Denklem menüsündeki hazır denklemler: (ad, doğrusal yazım).
// dil: tablo
pub const HAZIR: &[(&str, &str)] = &[
    ("Dairenin alanı", "A=πr^2"),
    ("Pisagor teoremi", "a^2+b^2=c^2"),
    ("İkinci derece denklemin kökleri", "x=(-b±√(b^2-4ac))/(2a)"),
    ("İki terim toplamının karesi", "(a+b)^2=a^2+2ab+b^2"),
    ("Doğrunun eğimi", "m=(y_2-y_1)/(x_2-x_1)"),
    ("Newton'un ikinci yasası", "F=m·a"),
    ("Kütle-enerji eşdeğerliği", "E=mc^2"),
    ("Ardışık sayıların toplamı", "Σ_(i=1)^n i=(n(n+1))/2"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gosterim() {
        assert_eq!(gorunum("x=(-b±√(b^2-4ac))/(2a)"), "x = (−b ± √(b² − 4ac)) / (2a)");
        assert_eq!(gorunum("a^2+b^2=c^2"), "a² + b² = c²");
        assert_eq!(gorunum("Σ_(i=1)^n i"), "Σᵢ₌₁ⁿi");
    }

    #[test]
    fn mathml_gidis_donus() {
        for (_, d) in HAZIR {
            let x = mathml_belge(d);
            let doc = roxmltree::Document::parse(&x).unwrap();
            assert_eq!(mathml_oku(doc.root_element()), *d);
            // Açıklamasız (LibreOffice'in kendi yazdığı) MathML de aynı ağacı verir.
            let yalin = x.split("<annotation").next().unwrap().to_string() + "</semantics></math>";
            let doc = roxmltree::Document::parse(&yalin).unwrap();
            let geri = mathml_oku(doc.root_element());
            assert_eq!(omml_yaz(&geri), omml_yaz(d), "{d} → {geri}");
        }
    }

    #[test]
    fn omml_gidis_donus() {
        for (_, d) in HAZIR {
            let xml = format!(r#"<w:p xmlns:w="w"><m:oMathPara xmlns:m="{M_NS}"><m:oMath>{}</m:oMath></m:oMathPara></w:p>"#, omml_yaz(d));
            let doc = roxmltree::Document::parse(&xml).unwrap();
            let geri = oku(doc.root_element()).unwrap();
            // Geri okunan yazım aynı OMML'i verir.
            assert_eq!(omml_yaz(&geri), omml_yaz(d), "{d} → {geri}");
        }
        assert!(omml_yaz("x=(-b±√(b^2-4ac))/(2a)").contains("<m:f><m:num>"));
    }
}
