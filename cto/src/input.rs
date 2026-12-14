//! Çoklu dokunma yönlendirmesi.
//!
//! Wayland `wl_touch` her parmak için ayrı bir kimlik (`id`) gönderir; winit
//! bunları `WindowEvent::Touch` olarak sırayla iletir. Burada her parmak
//! **ilk dokunduğu anda** ekranın sol ya da sağ yarısına sahiplenilir ve o
//! parmak kalkana kadar o oyuncuya ait kalır. Böylece:
//!
//! * iki öğrencinin aynı anda dokunması birbirini engellemez (her olay ayrı
//!   bir `id` ile ayrı bir kayıt açar, ortak kilit yoktur);
//! * orta çizgiyi geçen bir parmak rakibin düğmesine basamaz;
//! * yalnızca "parmak indi" anı düğmeye basma sayılır (adil hız ölçümü).

use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Fare tıklaması bu kimlikle dokunuş gibi işlenir.
pub const MOUSE_ID: u64 = u64::MAX;

/// Dokunmadan hemen sonra gelen fare olayları (X11 öykünmesi) yok sayılır.
const MOUSE_SUPPRESS: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn from_x(x: f32, width: f32) -> Side {
        if x < width * 0.5 {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// Sol yarı 0. oyuncu (1. Oyuncu), sağ yarı 1. oyuncu (2. Oyuncu).
    pub fn player(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// Bir parmağın inişi: oyun mantığına giden tek olay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Press {
    pub id: u64,
    pub side: Side,
    pub x: f32,
    pub y: f32,
}

pub struct TouchRouter {
    owners: HashMap<u64, Side>,
    width: f32,
    last_touch: Option<Instant>,
}

impl TouchRouter {
    pub fn new(width: f32) -> Self {
        Self { owners: HashMap::new(), width, last_touch: None }
    }

    pub fn set_width(&mut self, width: f32) {
        self.width = width;
    }

    /// Ham dokunma olayını işler; yalnızca iniş anında `Press` döner.
    pub fn handle(&mut self, id: u64, phase: Phase, x: f32, y: f32) -> Option<Press> {
        if id != MOUSE_ID {
            self.last_touch = Some(Instant::now());
        }
        match phase {
            Phase::Down => {
                // Kalkış olayı kaybolmuş bir kimlik yeniden gelirse yeni sahiplik yazılır.
                let side = Side::from_x(x, self.width);
                self.owners.insert(id, side);
                Some(Press { id, side, x, y })
            }
            // Parmak sürüklenirse sahibi değişmez; düğmeye basma da sayılmaz.
            Phase::Move => None,
            Phase::Up | Phase::Cancel => {
                self.owners.remove(&id);
                None
            }
        }
    }

    /// Parmağın hangi oyuncuya ait olduğu (basılı tutulduğu sürece).
    #[allow(dead_code)]
    pub fn owner_of(&self, id: u64) -> Option<Side> {
        self.owners.get(&id).copied()
    }

    /// Bir tarafta şu an basılı parmak sayısı.
    #[allow(dead_code)]
    pub fn active(&self, side: Side) -> usize {
        self.owners.values().filter(|&&o| o == side).count()
    }

    /// Dokunuştan hemen sonra gelen fare olayı öykünme olabilir; yok sayılır.
    pub fn mouse_allowed(&self) -> bool {
        self.last_touch.map_or(true, |t| t.elapsed() > MOUSE_SUPPRESS)
    }

    pub fn clear(&mut self) {
        self.owners.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eszamanli_dokunuslar_bagimsiz() {
        let mut r = TouchRouter::new(1920.0);
        let a = r.handle(7, Phase::Down, 300.0, 900.0).unwrap();
        let b = r.handle(8, Phase::Down, 1500.0, 900.0).unwrap();
        assert_eq!(a.side, Side::Left);
        assert_eq!(b.side, Side::Right);
        assert_eq!(r.active(Side::Left), 1);
        assert_eq!(r.active(Side::Right), 1);
        // Biri kalkınca diğeri etkilenmez.
        r.handle(7, Phase::Up, 300.0, 900.0);
        assert_eq!(r.owner_of(8), Some(Side::Right));
        assert_eq!(r.active(Side::Left), 0);
    }

    #[test]
    fn orta_cizgiyi_gecen_parmak_sahibini_korur() {
        let mut r = TouchRouter::new(1920.0);
        r.handle(1, Phase::Down, 900.0, 800.0);
        assert!(r.handle(1, Phase::Move, 1400.0, 800.0).is_none());
        assert_eq!(r.owner_of(1), Some(Side::Left));
    }

    #[test]
    fn ayni_tarafta_birden_fazla_parmak() {
        let mut r = TouchRouter::new(1920.0);
        r.handle(1, Phase::Down, 100.0, 800.0);
        r.handle(2, Phase::Down, 200.0, 800.0);
        assert_eq!(r.active(Side::Left), 2);
        r.handle(1, Phase::Cancel, 0.0, 0.0);
        assert_eq!(r.active(Side::Left), 1);
    }
}
