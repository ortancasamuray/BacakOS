//! Çoklu dokunma: parmakları oyunculara (tezgahlara) dağıtma.
//!
//! Wayland `wl_touch` her parmağa ayrı bir kimlik (`touch_id`) verir; winit
//! bunları `WindowEvent::Touch` olarak iletir. [`TouchRouter`] parmağı
//! **indiği anda** ekranın sol/sağ yarısına göre oyuncuya bağlar; parmak
//! kalkana kadar o oyuncunundur (orta çizgiyi geçse de). Dilim boyama
//! vuruşları (`game::Stroke`) parmak kimliğine bağlıdır, ortak kilit yoktur:
//! iki öğrenci aynı anda kendi pizzasını dilimleyip doldurabilir; bir oyuncu
//! birden çok parmak da kullanabilir.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::canvas::V2;

pub const W: f32 = 1920.0;

/// Fare bu kimlikle tek bir parmak gibi işlenir.
pub const MOUSE_ID: u64 = u64::MAX;

const MOUSE_SUPPRESS: Duration = Duration::from_millis(800);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TouchEvent {
    Down { id: u64, player: usize, pos: V2 },
    Move { id: u64, pos: V2 },
    Up { id: u64 },
}

pub struct TouchRouter {
    owners: HashMap<u64, usize>,
    last_touch: Option<Instant>,
}

impl TouchRouter {
    pub fn new() -> Self {
        Self { owners: HashMap::new(), last_touch: None }
    }

    /// Sanal düzlemdeki (1920×1080) ham olayı oyun olayına çevirir.
    pub fn handle(&mut self, id: u64, phase: Phase, pos: V2) -> Option<TouchEvent> {
        if id != MOUSE_ID {
            self.last_touch = Some(Instant::now());
        }
        match phase {
            Phase::Down => {
                let player = if pos.x < W / 2.0 { 0 } else { 1 };
                self.owners.insert(id, player);
                Some(TouchEvent::Down { id, player, pos })
            }
            Phase::Move => self.owners.contains_key(&id).then_some(TouchEvent::Move { id, pos }),
            Phase::Up | Phase::Cancel => self.owners.remove(&id).map(|_| TouchEvent::Up { id }),
        }
    }

    pub fn mouse_allowed(&self) -> bool {
        self.last_touch.is_none_or(|t| t.elapsed() > MOUSE_SUPPRESS)
    }

    pub fn clear(&mut self) {
        self.owners.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::v2;

    #[test]
    fn parmak_yarisina_gore_oyuncuya_baglanir() {
        let mut r = TouchRouter::new();
        assert!(matches!(r.handle(1, Phase::Down, v2(100.0, 900.0)), Some(TouchEvent::Down { player: 0, .. })));
        assert!(matches!(r.handle(2, Phase::Down, v2(1500.0, 900.0)), Some(TouchEvent::Down { player: 1, .. })));
        assert_eq!(r.handle(1, Phase::Move, v2(1500.0, 900.0)), Some(TouchEvent::Move { id: 1, pos: v2(1500.0, 900.0) }));
        assert_eq!(r.handle(1, Phase::Up, v2(0.0, 0.0)), Some(TouchEvent::Up { id: 1 }));
        assert_eq!(r.handle(1, Phase::Move, v2(0.0, 0.0)), None);
    }
}
