//! Çoklu dokunma: parmakları oyunculara dağıtma, aynayı tutup döndürme.
//!
//! Wayland `wl_touch` her parmağa ayrı bir kimlik (`touch_id`) verir; winit
//! bunları `WindowEvent::Touch` olarak iletir. İki katman vardır:
//!
//! * [`TouchRouter`]: parmak **indiği anda** ekranın sol/sağ yarısına göre bir
//!   oyuncuya bağlanır ve kalkana kadar onun kalır (orta çizgiyi geçse de).
//! * [`Grabs`]: o parmak, sahibinin bir aynasının tutma halkasına inmişse aynayı
//!   tutar. Tutma kaydı parmak kimliğine bağlıdır; her parmak yalnızca kendi
//!   aynasını döndürür, ortak kilit yoktur. Bu yüzden iki öğrenci (hatta bir
//!   öğrencinin iki eli) aynı anda farklı aynaları döndürebilir.
//!
//! Döndürme göreli yapılır: aynanın açısı, parmağın ayna merkezine göre
//! açısındaki değişim kadar döner ve zorluğun açı adımına kilitlenir.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::level::{snap, Mirror, HANDLE_R, W};
use crate::optics::V2;

/// Fare bu kimlikle tek bir parmak gibi işlenir.
pub const MOUSE_ID: u64 = u64::MAX;

/// Dokunmadan hemen sonra gelen öykünülmüş fare olayları yok sayılır.
const MOUSE_SUPPRESS: Duration = Duration::from_millis(800);

/// Parmak merkeze bu kadar yakınken açı kararsızdır; döndürme beklenir.
const DEAD_R: f32 = 26.0;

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

#[derive(Clone, Copy, Debug)]
pub struct Grab {
    pub id: u64,
    pub mirror: usize,
    /// Parmağın ilk kararlı açısı (derece) ve o andaki ayna açısı.
    start: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct Grabs {
    list: Vec<Grab>,
}

impl Grabs {
    /// Parmak `player`in boştaki bir aynasının halkasına indiyse aynayı tutar.
    pub fn try_grab(&mut self, id: u64, player: usize, pos: V2, mirrors: &[Mirror]) -> Option<usize> {
        self.release(id);
        let best = mirrors
            .iter()
            .enumerate()
            .filter(|(i, m)| m.owner == player && !self.is_held(*i))
            .map(|(i, m)| (i, m.center.dist(pos)))
            .filter(|&(_, d)| d <= HANDLE_R + 20.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let m = &mirrors[best.0];
        let start = (best.1 >= DEAD_R).then(|| ((pos - m.center).deg(), m.angle));
        self.list.push(Grab { id, mirror: best.0, start });
        Some(best.0)
    }

    /// Tutan parmak kaydıysa aynayı döndürür; açı değiştiyse aynanın indisini döner.
    pub fn drag(&mut self, id: u64, pos: V2, mirrors: &mut [Mirror], step: f32) -> Option<usize> {
        let g = self.list.iter_mut().find(|g| g.id == id)?;
        let m = mirrors.get_mut(g.mirror)?;
        let rel = pos - m.center;
        if rel.len() < DEAD_R {
            return None;
        }
        let finger = rel.deg();
        let Some((f0, a0)) = g.start else {
            g.start = Some((finger, m.angle));
            return None;
        };
        let new = snap(a0 + (finger - f0), step);
        if new != m.angle {
            m.angle = new;
            Some(g.mirror)
        } else {
            None
        }
    }

    pub fn release(&mut self, id: u64) -> Option<usize> {
        let i = self.list.iter().position(|g| g.id == id)?;
        Some(self.list.remove(i).mirror)
    }

    pub fn is_held(&self, mirror: usize) -> bool {
        self.list.iter().any(|g| g.mirror == mirror)
    }

    pub fn clear(&mut self) {
        self.list.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::optics::v2;

    fn mirrors() -> Vec<Mirror> {
        vec![
            Mirror { owner: 0, center: v2(500.0, 500.0), angle: 0.0, solution: 45.0 },
            Mirror { owner: 1, center: v2(1400.0, 500.0), angle: 90.0, solution: 45.0 },
        ]
    }

    #[test]
    fn parmak_yarisina_gore_oyuncuya_baglanir() {
        let mut r = TouchRouter::new();
        assert_eq!(r.handle(1, Phase::Down, v2(100.0, 500.0)), Some(TouchEvent::Down { id: 1, player: 0, pos: v2(100.0, 500.0) }));
        assert!(matches!(r.handle(2, Phase::Down, v2(1500.0, 500.0)), Some(TouchEvent::Down { player: 1, .. })));
        // orta çizgiyi geçse de sahibi değişmez
        assert_eq!(r.handle(1, Phase::Move, v2(1500.0, 500.0)), Some(TouchEvent::Move { id: 1, pos: v2(1500.0, 500.0) }));
        assert_eq!(r.handle(1, Phase::Up, v2(0.0, 0.0)), Some(TouchEvent::Up { id: 1 }));
        assert_eq!(r.handle(1, Phase::Move, v2(0.0, 0.0)), None);
    }

    #[test]
    fn yalniz_kendi_aynasini_tutar() {
        let ms = mirrors();
        let mut g = Grabs::default();
        assert_eq!(g.try_grab(1, 1, v2(520.0, 520.0), &ms), None); // 2. oyuncu 1.'nin aynası
        assert_eq!(g.try_grab(1, 0, v2(520.0, 560.0), &ms), Some(0));
        assert_eq!(g.try_grab(2, 0, v2(510.0, 560.0), &ms), None); // zaten tutuluyor
        assert_eq!(g.try_grab(3, 0, v2(800.0, 500.0), &ms), None); // halkanın dışı
    }

    #[test]
    fn iki_parmak_ayni_anda_dondurur() {
        let mut ms = mirrors();
        let mut g = Grabs::default();
        g.try_grab(10, 0, v2(580.0, 500.0), &ms); // 0°'de
        g.try_grab(20, 1, v2(1480.0, 500.0), &ms);
        // 1. oyuncu parmağını 30° (ekranda) döndürür, 2. oyuncu −45°
        let a = V2::from_deg(30.0) * 80.0;
        let b = V2::from_deg(-45.0) * 80.0;
        assert_eq!(g.drag(10, ms[0].center + a, &mut ms, 15.0), Some(0));
        assert_eq!(g.drag(20, ms[1].center + b, &mut ms, 5.0), Some(1));
        assert_eq!(ms[0].angle, 30.0);
        assert_eq!(ms[1].angle, 45.0);
        g.release(10);
        assert!(!g.is_held(0) && g.is_held(1));
    }

    #[test]
    fn aci_adima_kilitlenir() {
        let mut ms = mirrors();
        let mut g = Grabs::default();
        g.try_grab(1, 0, v2(580.0, 500.0), &ms);
        let p = ms[0].center + V2::from_deg(6.0) * 80.0;
        assert_eq!(g.drag(1, p, &mut ms, 15.0), None); // 6° → 0°
        let p = ms[0].center + V2::from_deg(8.0) * 80.0;
        assert_eq!(g.drag(1, p, &mut ms, 15.0), Some(0)); // 8° → 15°
        assert_eq!(ms[0].angle, 15.0);
    }
}
