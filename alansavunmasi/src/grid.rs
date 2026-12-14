//! Birim kareli inşa ızgarası (12 × 8).

pub const GW: usize = 12;
pub const GH: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    cells: [bool; GW * GH],
}

impl Default for Grid {
    fn default() -> Self {
        Self { cells: [false; GW * GH] }
    }
}

impl Grid {
    pub fn get(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < GW && (y as usize) < GH && self.cells[y as usize * GW + x as usize]
    }

    pub fn set(&mut self, x: i32, y: i32, v: bool) {
        if x >= 0 && y >= 0 && (x as usize) < GW && (y as usize) < GH {
            self.cells[y as usize * GW + x as usize] = v;
        }
    }

    pub fn clear(&mut self) {
        self.cells = [false; GW * GH];
    }

    pub fn count(&self) -> u32 {
        self.cells.iter().filter(|&&c| c).count() as u32
    }

    /// İki köşe hücre arasındaki dikdörtgeni doldurur (önce temizler).
    pub fn set_rect(&mut self, a: (i32, i32), b: (i32, i32)) {
        self.clear();
        for y in a.1.min(b.1)..=a.1.max(b.1) {
            for x in a.0.min(b.0)..=a.0.max(b.0) {
                self.set(x, y, true);
            }
        }
    }

    /// Parmak hızlı gidince atlanan hücreler de boyansın: a'dan b'ye düz çizgi.
    pub fn paint_line(&mut self, a: (i32, i32), b: (i32, i32), v: bool) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let x = (a.0 as f32 + (b.0 - a.0) as f32 * t).round() as i32;
            let y = (a.1 as f32 + (b.1 - a.1) as f32 * t).round() as i32;
            self.set(x, y, v);
        }
    }

    pub fn filled(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..GH as i32).flat_map(move |y| (0..GW as i32).filter(move |&x| self.get(x, y)).map(move |x| (x, y)))
    }
}
