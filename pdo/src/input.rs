//! Çoklu dokunma: parmakları oyunculara dağıtma, kiriş kartını seçme/sürükleme.
//!
//! Wayland `wl_touch` her parmağa ayrı bir kimlik (`touch_id`) verir; winit
//! bunları `WindowEvent::Touch` olarak iletir.
//!
//! * [`TouchRouter`]: parmak **indiği anda** ekranın sol/sağ yarısına göre
//!   oyuncuya bağlanır ve kalkana kadar onun kalır (orta çizgiyi geçse de).
//! * [`Drags`]: oyuncunun kendi kartına inen parmak o kartı "tutar". Parmak az
//!   kıpırdayıp kalkarsa bu bir **dokunuştur** (seçim); kartı kendi sahnesine
//!   sürükleyip bırakırsa da seçimdir; başka yere bırakırsa vazgeçilir.
//!   Kayıtlar parmak kimliğine bağlıdır, ortak kilit yoktur; iki öğrenci aynı
//!   anda kendi kartlarını sürükleyebilir.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::physics::V2;

pub const W: f32 = 1920.0;

/// Fare bu kimlikle tek bir parmak gibi işlenir.
pub const MOUSE_ID: u64 = u64::MAX;

const MOUSE_SUPPRESS: Duration = Duration::from_millis(800);

/// Bu kadar kıpırdayan parmak artık "sürüklüyor" sayılır.
pub const DRAG_SLOP: f32 = 28.0;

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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drag {
    pub id: u64,
    pub player: usize,
    pub card: usize,
    pub start: V2,
    pub pos: V2,
    pub moved: bool,
}

/// Bırakılan kartın sonucu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// Seçildi (dokunuş ya da sahneye bırakma).
    Choose { player: usize, card: usize },
    Cancel,
}

#[derive(Default)]
pub struct Drags {
    list: Vec<Drag>,
}

impl Drags {
    /// Oyuncunun kartına inen parmak; oyuncu başına aynı anda tek kart tutulur.
    pub fn grab(&mut self, id: u64, player: usize, card: usize, pos: V2) -> bool {
        if self.list.iter().any(|d| d.player == player) {
            return false;
        }
        self.list.push(Drag { id, player, card, start: pos, pos, moved: false });
        true
    }

    pub fn moved(&mut self, id: u64, pos: V2) {
        if let Some(d) = self.list.iter_mut().find(|d| d.id == id) {
            d.pos = pos;
            if d.start.dist(pos) > DRAG_SLOP {
                d.moved = true;
            }
        }
    }

    /// Parmak kalktı. `in_scene`: bırakılan nokta oyuncunun sahnesinde mi.
    pub fn release(&mut self, id: u64, in_scene: impl Fn(usize, V2) -> bool) -> Option<Release> {
        let i = self.list.iter().position(|d| d.id == id)?;
        let d = self.list.remove(i);
        if !d.moved || in_scene(d.player, d.pos) {
            Some(Release::Choose { player: d.player, card: d.card })
        } else {
            Some(Release::Cancel)
        }
    }

    pub fn of(&self, player: usize) -> Option<&Drag> {
        self.list.iter().find(|d| d.player == player)
    }

    pub fn drop_player(&mut self, player: usize) {
        self.list.retain(|d| d.player != player);
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::v2;

    fn scene(p: usize, pos: V2) -> bool {
        pos.y < 756.0 && (pos.x < 960.0) == (p == 0)
    }

    #[test]
    fn parmak_yarisina_gore_oyuncuya_baglanir() {
        let mut r = TouchRouter::new();
        assert!(matches!(r.handle(1, Phase::Down, v2(100.0, 900.0)), Some(TouchEvent::Down { player: 0, .. })));
        assert!(matches!(r.handle(2, Phase::Down, v2(1500.0, 900.0)), Some(TouchEvent::Down { player: 1, .. })));
        assert_eq!(r.handle(1, Phase::Move, v2(1500.0, 900.0)), Some(TouchEvent::Move { id: 1, pos: v2(1500.0, 900.0) }));
        assert_eq!(r.handle(1, Phase::Up, v2(0.0, 0.0)), Some(TouchEvent::Up { id: 1 }));
    }

    #[test]
    fn dokunus_ve_surukleme() {
        let mut d = Drags::default();
        // dokunuş: kıpırdamadan kalkar → seçim
        assert!(d.grab(1, 0, 2, v2(200.0, 900.0)));
        d.moved(1, v2(210.0, 905.0));
        assert_eq!(d.release(1, scene), Some(Release::Choose { player: 0, card: 2 }));
        // sahneye sürükleyip bırakma → seçim
        d.grab(2, 0, 1, v2(200.0, 900.0));
        d.moved(2, v2(400.0, 500.0));
        assert_eq!(d.release(2, scene), Some(Release::Choose { player: 0, card: 1 }));
        // panele geri bırakma → vazgeç
        d.grab(3, 0, 1, v2(200.0, 900.0));
        d.moved(3, v2(500.0, 980.0));
        assert_eq!(d.release(3, scene), Some(Release::Cancel));
    }

    #[test]
    fn iki_oyuncu_ayni_anda_surukler() {
        let mut d = Drags::default();
        assert!(d.grab(1, 0, 0, v2(200.0, 900.0)));
        assert!(d.grab(2, 1, 3, v2(1700.0, 900.0)));
        assert!(!d.grab(3, 0, 1, v2(300.0, 900.0)), "oyuncu başına tek kart");
        d.moved(1, v2(300.0, 400.0));
        d.moved(2, v2(1400.0, 400.0));
        assert_eq!(d.release(2, scene), Some(Release::Choose { player: 1, card: 3 }));
        assert_eq!(d.release(1, scene), Some(Release::Choose { player: 0, card: 0 }));
    }
}
