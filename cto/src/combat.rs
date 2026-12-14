//! Dövüşçü durumu ve hasar kuralları.

pub const MAX_HP: f32 = 100.0;
/// İlk doğru cevaptan sonra rakibin blok yapabileceği süre.
pub const BLOCK_WINDOW: f32 = 0.5;
/// Blok hasarı bu oranda azaltır.
pub const BLOCK_REDUCTION: f32 = 0.7;
/// Yanlış cevaptan sonra düğmelerin kilitli kaldığı süre.
pub const STUN_TIME: f32 = 1.5;
/// Süper gücü dolduran üst üste doğru sayısı.
pub const COMBO_FOR_SUPER: u32 = 3;
pub const HEAVY_LIMIT: f32 = 1.5;
pub const QUICK_LIMIT: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AttackKind {
    HeavyKick,
    QuickPunch,
    LightJab,
    Special,
}

impl AttackKind {
    /// Cevaplama süresine göre saldırı türü.
    pub fn from_response(secs: f32) -> AttackKind {
        if secs < HEAVY_LIMIT {
            AttackKind::HeavyKick
        } else if secs <= QUICK_LIMIT {
            AttackKind::QuickPunch
        } else {
            AttackKind::LightJab
        }
    }

    pub fn base_damage(self) -> f32 {
        match self {
            AttackKind::HeavyKick => 18.0,
            AttackKind::QuickPunch => 12.0,
            AttackKind::LightJab => 7.0,
            AttackKind::Special => 28.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AttackKind::HeavyKick => "AĞIR TEKME",
            AttackKind::QuickPunch => "HIZLI YUMRUK",
            AttackKind::LightJab => "HAFİF VURUŞ",
            AttackKind::Special => "ENERJİ DALGASI",
        }
    }
}

pub fn damage(kind: AttackKind, blocked: bool) -> f32 {
    let d = kind.base_damage();
    if blocked {
        (d * (1.0 - BLOCK_REDUCTION)).round()
    } else {
        d
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pose {
    Idle,
    /// Doğru cevap verildi, blok penceresi boyunca güç toplanıyor.
    WindUp(AttackKind),
    Attack(AttackKind),
    Block,
    Hit,
    Stunned,
    Special,
    Victory,
    Ko,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub correct: u32,
    pub wrong: u32,
    pub best_streak: u32,
    pub specials: u32,
    pub fastest: Option<f32>,
    /// Bu oyuncunun yanlış yaptığı gerçekler (a, b), tekrarsız.
    pub missed: Vec<(u32, u32)>,
}

#[derive(Clone, Debug)]
pub struct Fighter {
    pub hp: f32,
    /// Can çubuğunda geriden gelen beyaz iz.
    pub shown_hp: f32,
    pub super_meter: u32,
    pub streak: u32,
    pub stun: f32,
    pub pose: Pose,
    pub pose_t: f32,
    pose_dur: f32,
    pub round_wins: u32,
    pub flash: f32,
    pub stats: Stats,
}

impl Default for Fighter {
    fn default() -> Self {
        Self::new()
    }
}

impl Fighter {
    pub fn new() -> Self {
        Self {
            hp: MAX_HP,
            shown_hp: MAX_HP,
            super_meter: 0,
            streak: 0,
            stun: 0.0,
            pose: Pose::Idle,
            pose_t: 0.0,
            pose_dur: 0.0,
            round_wins: 0,
            flash: 0.0,
            stats: Stats::default(),
        }
    }

    pub fn reset_match(&mut self) {
        *self = Self::new();
    }

    pub fn reset_round(&mut self) {
        self.hp = MAX_HP;
        self.shown_hp = MAX_HP;
        self.super_meter = 0;
        self.streak = 0;
        self.stun = 0.0;
        self.flash = 0.0;
        self.set_pose(Pose::Idle, 0.0);
    }

    /// `dur` 0 ise poz bir sonraki değişikliğe kadar kalır.
    pub fn set_pose(&mut self, pose: Pose, dur: f32) {
        self.pose = pose;
        self.pose_t = 0.0;
        self.pose_dur = dur;
    }

    pub fn update(&mut self, dt: f32) {
        self.pose_t += dt;
        if self.stun > 0.0 {
            self.stun = (self.stun - dt).max(0.0);
        }
        if self.pose_dur > 0.0 && self.pose_t >= self.pose_dur {
            let next = if self.stun > 0.0 { Pose::Stunned } else { Pose::Idle };
            self.set_pose(next, 0.0);
        }
        if self.pose == Pose::Stunned && self.stun <= 0.0 {
            self.set_pose(Pose::Idle, 0.0);
        }
        self.flash = (self.flash - dt * 3.0).max(0.0);
        if self.shown_hp > self.hp {
            self.shown_hp = (self.shown_hp - 35.0 * dt).max(self.hp);
        } else {
            self.shown_hp = self.hp;
        }
    }

    pub fn is_stunned(&self) -> bool {
        self.stun > 0.0
    }

    pub fn super_ready(&self) -> bool {
        self.super_meter >= COMBO_FOR_SUPER
    }

    pub fn register_correct(&mut self, secs: f32) {
        self.streak += 1;
        self.super_meter = (self.super_meter + 1).min(COMBO_FOR_SUPER);
        self.stats.correct += 1;
        self.stats.best_streak = self.stats.best_streak.max(self.streak);
        self.stats.fastest = Some(self.stats.fastest.map_or(secs, |f| f.min(secs)));
    }

    pub fn register_wrong(&mut self, fact_key: (u32, u32)) {
        self.streak = 0;
        // Dolmuş süper güç kaybolmaz; dolmamışsa seri bozulur.
        if !self.super_ready() {
            self.super_meter = 0;
        }
        self.stun = STUN_TIME;
        self.stats.wrong += 1;
        if !self.stats.missed.contains(&fact_key) {
            self.stats.missed.push(fact_key);
        }
        self.set_pose(Pose::Stunned, 0.0);
    }

    /// Hasar uygular; can bittiyse `true`.
    pub fn take_damage(&mut self, amount: f32) -> bool {
        self.hp = (self.hp - amount).max(0.0);
        self.flash = 1.0;
        self.hp <= 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saldiri_turu_hiza_gore() {
        assert_eq!(AttackKind::from_response(0.9), AttackKind::HeavyKick);
        assert_eq!(AttackKind::from_response(1.5), AttackKind::QuickPunch);
        assert_eq!(AttackKind::from_response(3.0), AttackKind::QuickPunch);
        assert_eq!(AttackKind::from_response(4.2), AttackKind::LightJab);
    }

    #[test]
    fn blok_yuzde_yetmis_azaltir() {
        assert_eq!(damage(AttackKind::HeavyKick, false), 18.0);
        assert_eq!(damage(AttackKind::HeavyKick, true), 5.0);
        assert_eq!(damage(AttackKind::QuickPunch, true), 4.0);
    }

    #[test]
    fn uc_dogru_super_doldurur_yanlis_sifirlar() {
        let mut f = Fighter::new();
        f.register_correct(1.0);
        f.register_correct(1.0);
        f.register_wrong((7, 8));
        assert_eq!(f.super_meter, 0);
        assert!(f.is_stunned());
        for _ in 0..3 {
            f.register_correct(1.0);
        }
        assert!(f.super_ready());
        f.register_wrong((7, 8));
        assert!(f.super_ready(), "dolu süper güç yanlışla gitmemeli");
        assert_eq!(f.stats.missed, vec![(7, 8)]);
    }

    #[test]
    fn sersemleme_bitince_bekleme_pozu() {
        let mut f = Fighter::new();
        f.register_wrong((2, 3));
        for _ in 0..16 {
            f.update(0.1);
        }
        assert!(!f.is_stunned());
        assert_eq!(f.pose, Pose::Idle);
    }
}
