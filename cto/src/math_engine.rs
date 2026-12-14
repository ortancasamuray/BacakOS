//! Soru üretimi, çeldiriciler ve maç içi uyarlanabilir tekrar.

use std::collections::HashMap;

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

    pub fn range_text(self) -> &'static str {
        match self {
            Difficulty::Kolay => "1 – 5",
            Difficulty::Orta => "6 – 9",
            Difficulty::Usta => "2 – 10",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Difficulty::Kolay => "1'den 5'e çarpımlar",
            Difficulty::Orta => "6, 7, 8 ve 9'un çarpımları",
            Difficulty::Usta => "Karışık: tüm tablo",
        }
    }
}

/// Bir çarpım gerçeği: a × b.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Fact {
    pub a: u32,
    pub b: u32,
}

impl Fact {
    pub fn answer(self) -> u32 {
        self.a * self.b
    }

    /// 7×8 ile 8×7 aynı gerçek sayılır.
    pub fn key(self) -> (u32, u32) {
        (self.a.min(self.b), self.a.max(self.b))
    }

    pub fn text(self) -> String {
        format!("{} × {}", self.a, self.b)
    }
}

#[derive(Clone, Debug)]
pub struct Question {
    pub fact: Fact,
    pub answer: u32,
    /// Her oyuncuya aynı dört şık ayrı sırayla gösterilir (yanındakinin
    /// dokunduğu yeri kopyalamak işe yaramaz).
    pub options: [[u32; 4]; 2],
    /// Daha önce yanlış yapılmış bir sorunun tekrarı mı?
    pub is_review: bool,
}

#[derive(Clone, Copy, Debug)]
struct ReviewItem {
    fact: Fact,
    due_at: u32,
}

pub struct MathEngine {
    pub difficulty: Difficulty,
    rng: fastrand::Rng,
    asked: u32,
    review: Vec<ReviewItem>,
    last: Option<(u32, u32)>,
    /// Maç boyunca hangi gerçekte kaç kez yanlış yapıldı.
    pub mistakes: HashMap<(u32, u32), u32>,
}

impl MathEngine {
    pub fn new(difficulty: Difficulty, seed: u64) -> Self {
        Self {
            difficulty,
            rng: fastrand::Rng::with_seed(seed),
            asked: 0,
            review: Vec::new(),
            last: None,
            mistakes: HashMap::new(),
        }
    }

    pub fn next_question(&mut self) -> Question {
        self.asked += 1;
        let due = self
            .review
            .iter()
            .position(|r| r.due_at <= self.asked && Some(r.fact.key()) != self.last);
        let (fact, is_review) = match due {
            Some(i) => (self.review.remove(i).fact, true),
            None => (self.random_fact(), false),
        };
        self.last = Some(fact.key());
        let answer = fact.answer();
        let d = distractors(fact, &mut self.rng);
        let mut base = [answer, d[0], d[1], d[2]];
        let mut options = [[0; 4]; 2];
        for opt in options.iter_mut() {
            self.rng.shuffle(&mut base);
            *opt = base;
        }
        Question { fact, answer, options, is_review }
    }

    /// Soru kapandığında çağrılır. Yanlış yapıldıysa ya da süre dolduysa
    /// gerçek 2–3 soru sonra yeniden sorulmak üzere işaretlenir.
    pub fn report(&mut self, fact: Fact, ok: bool) {
        if ok {
            return;
        }
        *self.mistakes.entry(fact.key()).or_insert(0) += 1;
        let due = self.asked + self.rng.u32(3..=4);
        match self.review.iter_mut().find(|r| r.fact.key() == fact.key()) {
            Some(r) => r.due_at = due,
            None => self.review.push(ReviewItem { fact, due_at: due }),
        }
    }

    /// Cevaplanmadan geçilen soru (ör. özel saldırı araya girdi) hemen geri gelir.
    pub fn requeue(&mut self, fact: Fact) {
        if self.review.iter().any(|r| r.fact.key() == fact.key()) {
            return;
        }
        self.review.push(ReviewItem { fact, due_at: self.asked + 2 });
    }

    #[cfg(test)]
    pub fn pending_reviews(&self) -> usize {
        self.review.len()
    }

    fn random_fact(&mut self) -> Fact {
        let mut fact = Fact { a: 2, b: 2 };
        for _ in 0..30 {
            let (a, b) = match self.difficulty {
                Difficulty::Kolay => {
                    // 1 ile çarpım arada bir gelsin, çoğunlukla 2–5.
                    let a = if self.rng.u32(0..8) == 0 { 1 } else { self.rng.u32(2..=5) };
                    (a, self.rng.u32(2..=5))
                }
                Difficulty::Orta => (self.rng.u32(6..=9), self.rng.u32(2..=9)),
                Difficulty::Usta => (self.rng.u32(2..=10), self.rng.u32(2..=10)),
            };
            fact = if self.rng.bool() { Fact { a, b } } else { Fact { a: b, b: a } };
            if Some(fact.key()) != self.last {
                break;
            }
        }
        fact
    }
}

fn add_cand(cands: &mut Vec<(i64, u32)>, ans: i64, v: i64, w: u32) {
    if v <= 0 || v == ans {
        return;
    }
    match cands.iter_mut().find(|c| c.0 == v) {
        Some(c) => c.1 = c.1.max(w),
        None => cands.push((v, w)),
    }
}

/// Öğrencilerin sık yaptığı hatalardan üç çeldirici üretir.
///
/// Ağırlıklar: komşu çarpımlar (bir satır/sütun kayma) en olası hatadır;
/// ardından çapraz komşu (7×8 yerine 6×9 = 54), birler basamağı kayması,
/// ±10, basamak yer değiştirme (56 → 65) ve toplama karışıklığı (7+8).
pub fn distractors(f: Fact, rng: &mut fastrand::Rng) -> [u32; 3] {
    let (a, b) = (f.a as i64, f.b as i64);
    let ans = a * b;
    let mut c = Vec::new();
    add_cand(&mut c, ans, (a - 1) * b, 6);
    add_cand(&mut c, ans, (a + 1) * b, 6);
    add_cand(&mut c, ans, a * (b - 1), 6);
    add_cand(&mut c, ans, a * (b + 1), 6);
    add_cand(&mut c, ans, (a - 1) * (b + 1), 4);
    add_cand(&mut c, ans, (a + 1) * (b - 1), 4);
    add_cand(&mut c, ans, ans + 2, 2);
    add_cand(&mut c, ans, ans - 2, 2);
    add_cand(&mut c, ans, ans + 1, 1);
    add_cand(&mut c, ans, ans - 1, 1);
    add_cand(&mut c, ans, ans + 10, 2);
    add_cand(&mut c, ans, ans - 10, 2);
    if ans >= 10 {
        let rev: String = ans.to_string().chars().rev().collect();
        if let Ok(v) = rev.parse::<i64>() {
            add_cand(&mut c, ans, v, 3);
        }
    }
    if a > 1 && b > 1 {
        add_cand(&mut c, ans, a + b, 1);
    }
    add_cand(&mut c, ans, (a - 2) * b, 1);
    add_cand(&mut c, ans, a * (b + 2), 1);

    let mut out: Vec<i64> = Vec::with_capacity(3);
    while out.len() < 3 && !c.is_empty() {
        let total: u32 = c.iter().map(|x| x.1).sum();
        let mut r = rng.u32(0..total);
        let mut idx = 0;
        for (i, x) in c.iter().enumerate() {
            if r < x.1 {
                idx = i;
                break;
            }
            r -= x.1;
        }
        out.push(c.swap_remove(idx).0);
    }
    let mut k = 3;
    while out.len() < 3 {
        let v = ans + k;
        if !out.contains(&v) {
            out.push(v);
        }
        k += 1;
    }
    [out[0] as u32, out[1] as u32, out[2] as u32]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn celdiriciler_gecerli() {
        let mut rng = fastrand::Rng::with_seed(1);
        for a in 1..=10 {
            for b in 1..=10 {
                let f = Fact { a, b };
                for _ in 0..20 {
                    let d = distractors(f, &mut rng);
                    assert!(d.iter().all(|&x| x > 0 && x != a * b), "{a}×{b}: {d:?}");
                    assert!(d[0] != d[1] && d[1] != d[2] && d[0] != d[2], "{a}×{b}: {d:?}");
                }
            }
        }
    }

    #[test]
    fn yedi_sekiz_komsu_carpimlar() {
        let mut rng = fastrand::Rng::with_seed(7);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..300 {
            seen.extend(distractors(Fact { a: 7, b: 8 }, &mut rng));
        }
        for v in [48, 63, 49, 64, 54] {
            assert!(seen.contains(&v), "{v} hiç çıkmadı");
        }
    }

    #[test]
    fn secenekler_dogruyu_icerir_ve_aralikta() {
        for d in Difficulty::ALL {
            let mut e = MathEngine::new(d, 3);
            for _ in 0..200 {
                let q = e.next_question();
                for p in 0..2 {
                    assert_eq!(q.options[p].iter().filter(|&&x| x == q.answer).count(), 1);
                }
                let (lo, hi) = q.fact.key();
                match d {
                    Difficulty::Kolay => assert!(lo >= 1 && hi <= 5),
                    Difficulty::Orta => assert!(hi >= 6 && hi <= 9 && lo >= 2),
                    Difficulty::Usta => assert!(lo >= 2 && hi <= 10),
                }
            }
        }
    }

    #[test]
    fn yanlis_yapilan_soru_geri_gelir() {
        let mut e = MathEngine::new(Difficulty::Usta, 11);
        let q = e.next_question();
        e.report(q.fact, false);
        let mut back = None;
        for i in 1..=6 {
            let n = e.next_question();
            if n.is_review {
                assert_eq!(n.fact.key(), q.fact.key());
                back = Some(i);
                break;
            }
        }
        let i = back.expect("tekrar sorusu gelmedi");
        assert!(i >= 2, "çok erken geldi: {i}");
        assert_eq!(e.mistakes[&q.fact.key()], 1);
        assert_eq!(e.pending_reviews(), 0);
    }
}
