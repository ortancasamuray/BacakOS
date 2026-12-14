//! Görev üretici ve şekil denetimi.
//!
//! Her görevin bir **örnek çözümü** de üretilir; böylece her görevin 12 × 8
//! ızgarada çözülebildiği garanti olur, süre dolunca örnek çözüm gösterilir.

use crate::geometry_eval::{analyze, Analysis};
use crate::grid::{Grid, GH, GW};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Kolay,
    Orta,
    Usta,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Kolay, Difficulty::Orta, Difficulty::Usta];

    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Kolay => "KOLAY",
            Difficulty::Orta => "ORTA",
            Difficulty::Usta => "USTA",
        }
    }
    pub fn subtitle(self) -> &'static str {
        match self {
            Difficulty::Kolay => "Temel alan",
            Difficulty::Orta => "Alan ve çevre ilişkisi",
            Difficulty::Usta => "Birleşik şekil, dik üçgen",
        }
    }
    pub fn description(self) -> [&'static str; 2] {
        match self {
            Difficulty::Kolay => ["Alanı verilen kare", "ve dikdörtgenler"],
            Difficulty::Orta => ["Aynı alan, farklı çevre;", "en kısa çevre, en büyük alan"],
            Difficulty::Usta => ["L, T gibi tek parça şekiller", "ve köşeden dik üçgen"],
        }
    }
    /// Bir görev için süre (sn).
    pub fn task_time(self) -> f32 {
        match self {
            Difficulty::Kolay => 60.0,
            Difficulty::Orta => 75.0,
            Difficulty::Usta => 90.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Alanı verilen dikdörtgen (kare de olur).
    Rect { area: u32 },
    Square { area: u32 },
    /// Alanı ve çevresi verilen dikdörtgen.
    RectAP { area: u32, perim: u32 },
    /// Alanı verilen, çevresi en kısa dikdörtgen.
    MinPerim { area: u32 },
    /// Çevresi verilen, alanı en büyük dikdörtgen.
    MaxArea { perim: u32 },
    /// Alanı ve çevresi verilen tek parça, boşluksuz şekil.
    Shape { area: u32, perim: u32 },
    /// Alanı verilen dik üçgen (alanın iki katı tutulur).
    Triangle { area2: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Rect,
    Free,
    Triangle,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Rect => "DİKDÖRTGEN",
            Tool::Free => "SERBEST",
            Tool::Triangle => "DİK ÜÇGEN",
        }
    }
}

#[derive(Clone, Debug)]
pub enum Example {
    Rect(u32, u32),
    Cells(Grid),
    Tri(u32, u32),
}

#[derive(Clone, Debug)]
pub struct Task {
    pub kind: Kind,
    pub example: Example,
}

/// Oyuncunun çizimi: hücreler ya da dik üçgen (dik kenarları `w`, `h` birim).
#[derive(Clone, Copy, Debug)]
pub enum Drawn<'a> {
    Cells(&'a Grid),
    Tri { w: u32, h: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    Empty,
    Wrong(String),
}

pub fn fits(w: u32, h: u32) -> bool {
    (w <= GW as u32 && h <= GH as u32) || (w <= GH as u32 && h <= GW as u32)
}

/// Alanı `area` olan, ızgaraya sığan dikdörtgenlerin kenarları.
pub fn rects_with_area(area: u32) -> Vec<(u32, u32)> {
    (1..=area).filter(|w| area % w == 0).map(|w| (w, area / w)).filter(|&(w, h)| w <= h && fits(w, h)).collect()
}

pub fn min_rect_perim(area: u32) -> Option<(u32, u32)> {
    rects_with_area(area).into_iter().min_by_key(|&(w, h)| w + h)
}

pub fn max_area_rect(perim: u32) -> (u32, u32) {
    let s = perim / 2;
    let w = s / 2;
    (w, s - w)
}

fn br2(n: u32) -> String {
    format!("{n} br²")
}

impl Task {
    /// Görev kartındaki iki satır.
    pub fn lines(&self) -> (String, String) {
        match self.kind {
            Kind::Rect { area } => (format!("Alanı {}", br2(area)), "olan bir dikdörtgen çiz".into()),
            Kind::Square { area } => (format!("Alanı {}", br2(area)), "olan bir kare çiz".into()),
            Kind::RectAP { area, perim } => (format!("Alanı {}, çevresi {perim} br", br2(area)), "olan dikdörtgen çiz".into()),
            Kind::MinPerim { area } => (format!("Alanı {} olan,", br2(area)), "çevresi EN KISA dikdörtgen".into()),
            Kind::MaxArea { perim } => (format!("Çevresi {perim} br olan,"), "alanı EN BÜYÜK dikdörtgen".into()),
            Kind::Shape { area, perim } => (format!("Alanı {}, çevresi {perim} br", br2(area)), "olan tek parça şekil".into()),
            Kind::Triangle { area2 } => (format!("Alanı {} olan", half(area2)), "bir dik üçgen çiz".into()),
        }
    }

    /// Sonuç ekranındaki kısa özet.
    pub fn short(&self) -> String {
        let (a, b) = self.lines();
        format!("{a} {b} → {}", self.example_text())
    }

    pub fn example_text(&self) -> String {
        match &self.example {
            Example::Rect(w, h) => format!("{w} × {h}"),
            Example::Tri(w, h) => format!("{w} × {h} ÷ 2"),
            Example::Cells(_) => "örnek şekil".into(),
        }
    }

    /// Eniyileme görevi mi (doğru çözüm kritik vuruş sayılır)?
    pub fn optimize(&self) -> bool {
        matches!(self.kind, Kind::MinPerim { .. } | Kind::MaxArea { .. })
    }

    pub fn tools(&self) -> &'static [Tool] {
        match self.kind {
            Kind::Triangle { .. } => &[Tool::Triangle],
            Kind::Shape { .. } => &[Tool::Free, Tool::Rect],
            _ => &[Tool::Rect, Tool::Free],
        }
    }

    /// Örnek çözümün hücreleri (dikdörtgen sol üste, şekil olduğu gibi).
    pub fn example_grid(&self) -> Option<Grid> {
        match &self.example {
            Example::Rect(w, h) => {
                let (w, h) = if *w as usize <= GW && *h as usize <= GH { (*w, *h) } else { (*h, *w) };
                let mut g = Grid::default();
                let x0 = (GW as i32 - w as i32) / 2;
                let y0 = (GH as i32 - h as i32) / 2;
                g.set_rect((x0, y0), (x0 + w as i32 - 1, y0 + h as i32 - 1));
                Some(g)
            }
            Example::Cells(g) => Some(g.clone()),
            Example::Tri(..) => None,
        }
    }

    pub fn judge(&self, d: Drawn) -> Verdict {
        match (self.kind, d) {
            (Kind::Triangle { area2 }, Drawn::Tri { w, h }) => {
                if w * h == area2 {
                    Verdict::Ok
                } else {
                    Verdict::Wrong(format!("Alan {w} × {h} ÷ 2 = {}, istenen {}", half(w * h), half(area2)))
                }
            }
            (Kind::Triangle { .. }, Drawn::Cells(g)) => {
                if g.count() == 0 {
                    Verdict::Empty
                } else {
                    Verdict::Wrong("Köşeden köşeye dik üçgen çizmelisin".into())
                }
            }
            (_, Drawn::Tri { .. }) => Verdict::Wrong("Birim karelerle şekil çizmelisin".into()),
            (kind, Drawn::Cells(g)) => {
                let a = analyze(g);
                if a.area == 0 {
                    return Verdict::Empty;
                }
                judge_cells(kind, &a)
            }
        }
    }
}

fn half(area2: u32) -> String {
    if area2 % 2 == 0 {
        br2(area2 / 2)
    } else {
        format!("{},5 br²", area2 / 2)
    }
}

fn judge_cells(kind: Kind, a: &Analysis) -> Verdict {
    let wrong = |s: String| Verdict::Wrong(s);
    if a.components > 1 {
        return wrong(format!("Şekil kopuk: {} parça", a.components));
    }
    let need_rect = !matches!(kind, Kind::Shape { .. });
    if need_rect && !a.is_rect {
        return wrong("Bu şekil dikdörtgen değil".into());
    }
    let (w, h) = a.dims().unwrap_or((0, 0));
    match kind {
        Kind::Rect { area } => {
            if a.area != area {
                return wrong(format!("Alan {w} × {h} = {}, istenen {}", a.area, area));
            }
        }
        Kind::Square { area } => {
            if w != h {
                return wrong(format!("{w} × {h} kare değil, kenarlar eşit olmalı"));
            }
            if a.area != area {
                return wrong(format!("Alan {w} × {h} = {}, istenen {}", a.area, area));
            }
        }
        Kind::RectAP { area, perim } => {
            if a.area != area {
                return wrong(format!("Alan {}, istenen {}", a.area, area));
            }
            if a.perimeter != perim {
                return wrong(format!("Çevre {} br, istenen {perim} br", a.perimeter));
            }
        }
        Kind::MinPerim { area } => {
            if a.area != area {
                return wrong(format!("Alan {}, istenen {}", a.area, area));
            }
            let (bw, bh) = min_rect_perim(area).unwrap_or((w, h));
            if a.perimeter != 2 * (bw + bh) {
                return wrong(format!("Çevre {} br; daha kısası var", a.perimeter));
            }
        }
        Kind::MaxArea { perim } => {
            if a.perimeter != perim {
                return wrong(format!("Çevre {} br, istenen {perim} br", a.perimeter));
            }
            let (bw, bh) = max_area_rect(perim);
            if a.area != bw * bh {
                return wrong(format!("Alan {}; daha büyüğü var", a.area));
            }
        }
        Kind::Shape { area, perim } => {
            if a.hole_cells > 0 {
                return wrong("Şeklin içinde boşluk var".into());
            }
            if a.area != area {
                return wrong(format!("Alan {}, istenen {}", a.area, area));
            }
            if a.perimeter != perim {
                return wrong(format!("Çevre {} br, istenen {perim} br", a.perimeter));
            }
        }
        Kind::Triangle { .. } => unreachable!(),
    }
    Verdict::Ok
}

/// Rastgele büyütülmüş tek parça, boşluksuz, dikdörtgen olmayan şekil.
fn grow_shape(area: u32, rng: &mut fastrand::Rng) -> Option<Grid> {
    let mut g = Grid::default();
    let (sx, sy) = (rng.i32(3..9), rng.i32(2..6));
    g.set(sx, sy, true);
    let mut cells = vec![(sx, sy)];
    // eğilim: düşük olursa uzun kollu (çevresi büyük), yüksek olursa toplu şekil
    let compact = rng.f32();
    while (cells.len() as u32) < area {
        let mut frontier: Vec<((i32, i32), u32)> = Vec::new();
        for &(x, y) in &cells {
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx >= 0 && ny >= 0 && nx < GW as i32 && ny < GH as i32 && !g.get(nx, ny) {
                    let n = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().filter(|(ex, ey)| g.get(nx + ex, ny + ey)).count() as u32;
                    frontier.push(((nx, ny), n));
                }
            }
        }
        if frontier.is_empty() {
            return None;
        }
        let pick = if rng.f32() < compact {
            let best = frontier.iter().map(|f| f.1).max().unwrap_or(1);
            let b: Vec<_> = frontier.iter().filter(|f| f.1 == best).collect();
            b[rng.usize(0..b.len())].0
        } else {
            frontier[rng.usize(0..frontier.len())].0
        };
        g.set(pick.0, pick.1, true);
        cells.push(pick);
    }
    let a = analyze(&g);
    (a.hole_cells == 0 && !a.is_rect).then_some(g)
}

fn rect_dims(rng: &mut fastrand::Rng, square_ok: bool) -> (u32, u32) {
    loop {
        let w = rng.u32(2..11);
        let h = rng.u32(2..8);
        if (square_ok || w != h) && (8..=40).contains(&(w * h)) {
            return (w, h);
        }
    }
}

pub fn task(d: Difficulty, rng: &mut fastrand::Rng) -> Task {
    match d {
        Difficulty::Kolay => {
            if rng.u8(0..100) < 30 {
                let s = rng.u32(2..8);
                Task { kind: Kind::Square { area: s * s }, example: Example::Rect(s, s) }
            } else {
                let (w, h) = rect_dims(rng, false);
                Task { kind: Kind::Rect { area: w * h }, example: Example::Rect(w, h) }
            }
        }
        Difficulty::Orta => match rng.u8(0..100) {
            0..=39 => {
                let (w, h) = rect_dims(rng, false);
                Task { kind: Kind::RectAP { area: w * h, perim: 2 * (w + h) }, example: Example::Rect(w, h) }
            }
            40..=69 => {
                const AREAS: [u32; 9] = [12, 16, 18, 20, 24, 30, 32, 36, 40];
                let area = AREAS[rng.usize(0..AREAS.len())];
                let (w, h) = min_rect_perim(area).unwrap_or((4, area / 4));
                Task { kind: Kind::MinPerim { area }, example: Example::Rect(w, h) }
            }
            _ => {
                let perim = 2 * rng.u32(5..15);
                let (w, h) = max_area_rect(perim);
                Task { kind: Kind::MaxArea { perim }, example: Example::Rect(w, h) }
            }
        },
        Difficulty::Usta => {
            if rng.u8(0..100) < 35 {
                loop {
                    let w = rng.u32(2..11);
                    let h = rng.u32(2..8);
                    if (w * h) % 2 == 0 && (6..=48).contains(&(w * h)) {
                        return Task { kind: Kind::Triangle { area2: w * h }, example: Example::Tri(w, h) };
                    }
                }
            }
            let mut fallback = None;
            for _ in 0..200 {
                let area = rng.u32(7..15);
                if let Some(g) = grow_shape(area, rng) {
                    let a = analyze(&g);
                    let rect_p = rects_with_area(area).iter().any(|&(w, h)| 2 * (w + h) == a.perimeter);
                    let t = Task { kind: Kind::Shape { area, perim: a.perimeter }, example: Example::Cells(g) };
                    if !rect_p {
                        return t;
                    }
                    fallback.get_or_insert(t);
                }
            }
            fallback.expect("şekil üretilemedi")
        }
    }
}

/// Art arda aynı görev gelmesin.
pub fn next_task(d: Difficulty, prev: Option<&Task>, rng: &mut fastrand::Rng) -> Task {
    for _ in 0..20 {
        let t = task(d, rng);
        if prev.is_none_or(|p| p.kind != t.kind) {
            return t;
        }
    }
    task(d, rng)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn her_gorevin_ornegi_dogru_cikar() {
        let mut rng = fastrand::Rng::with_seed(5);
        for d in Difficulty::ALL {
            for _ in 0..300 {
                let t = task(d, &mut rng);
                let v = match &t.example {
                    Example::Tri(w, h) => {
                        assert!(*w as usize <= GW && *h as usize <= GH);
                        t.judge(Drawn::Tri { w: *w, h: *h })
                    }
                    _ => {
                        let g = t.example_grid().unwrap();
                        t.judge(Drawn::Cells(&g))
                    }
                };
                assert_eq!(v, Verdict::Ok, "{:?} {:?}", t.kind, t.example);
            }
        }
    }

    #[test]
    fn yanlis_sekiller_nedeniyle_reddedilir() {
        let t = Task { kind: Kind::Rect { area: 24 }, example: Example::Rect(6, 4) };
        let mut g = Grid::default();
        assert_eq!(t.judge(Drawn::Cells(&g)), Verdict::Empty);
        g.set_rect((0, 0), (4, 3)); // 5 × 4 = 20
        assert!(matches!(t.judge(Drawn::Cells(&g)), Verdict::Wrong(m) if m.contains("20")));
        g.set_rect((0, 0), (2, 7)); // 3 × 8 = 24 da doğru
        assert_eq!(t.judge(Drawn::Cells(&g)), Verdict::Ok);
        g.set(9, 0, true);
        assert!(matches!(t.judge(Drawn::Cells(&g)), Verdict::Wrong(m) if m.contains("kopuk")));

        let t = Task { kind: Kind::MinPerim { area: 16 }, example: Example::Rect(4, 4) };
        g.set_rect((0, 0), (7, 1)); // 8 × 2
        assert!(matches!(t.judge(Drawn::Cells(&g)), Verdict::Wrong(m) if m.contains("kısası")));

        let t = Task { kind: Kind::Square { area: 16 }, example: Example::Rect(4, 4) };
        assert!(matches!(t.judge(Drawn::Cells(&g)), Verdict::Wrong(m) if m.contains("kare değil")));
    }

    #[test]
    fn usta_sekilleri_dikdortgen_degil() {
        let mut rng = fastrand::Rng::with_seed(9);
        let mut shapes = 0;
        for _ in 0..200 {
            let t = task(Difficulty::Usta, &mut rng);
            if let Kind::Shape { area, perim } = t.kind {
                shapes += 1;
                assert!((7..15).contains(&area));
                assert!(perim % 2 == 0 && perim <= 2 * area + 2);
            }
        }
        assert!(shapes > 80);
    }

    #[test]
    fn eniyileme_degerleri() {
        assert_eq!(min_rect_perim(16), Some((4, 4)));
        assert_eq!(min_rect_perim(18), Some((3, 6)));
        assert_eq!(max_area_rect(18), (4, 5));
        assert!(!fits(13, 2) && fits(8, 12) && !fits(9, 9));
    }
}
