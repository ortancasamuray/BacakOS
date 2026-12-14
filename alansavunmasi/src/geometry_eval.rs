//! Geometri değerlendirme motoru: alan, dış çevre, parça sayısı, boşluk ve
//! dikdörtgenlik. Hepsi O(W × H).
//!
//! * **Parçalar:** dolu hücrelerde 4-komşulu BFS (flood-fill).
//! * **Dış çevre:** ızgara bir hücre payla genişletilir; dışarıdan ulaşılabilen
//!   boş hücreler BFS ile bulunur. Dolu hücrenin bu "dış" hücrelere komşu olan
//!   kenarları dış çevreyi verir. Dışarıdan ulaşılamayan boş hücreler
//!   **boşluk** (delik) sayılır.

use std::collections::VecDeque;

use crate::grid::{Grid, GH, GW};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub area: u32,
    /// Dış çevre (boşlukların kenarları sayılmaz).
    pub perimeter: u32,
    pub components: u32,
    /// İçeride kalan boş hücre sayısı.
    pub hole_cells: u32,
    /// (x0, y0, x1, y1) dahil
    pub bbox: Option<(i32, i32, i32, i32)>,
    pub is_rect: bool,
}

impl Analysis {
    pub fn dims(&self) -> Option<(u32, u32)> {
        self.bbox.map(|(x0, y0, x1, y1)| ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32))
    }
}

const DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

pub fn analyze(g: &Grid) -> Analysis {
    let (w, h) = (GW as i32, GH as i32);
    let mut area = 0;
    let mut bbox: Option<(i32, i32, i32, i32)> = None;
    for (x, y) in g.filled() {
        area += 1;
        bbox = Some(match bbox {
            None => (x, y, x, y),
            Some((a, b, c, d)) => (a.min(x), b.min(y), c.max(x), d.max(y)),
        });
    }

    // parçalar
    let mut seen = vec![false; GW * GH];
    let mut components = 0;
    let mut q = VecDeque::new();
    for (x, y) in g.filled() {
        let i = y as usize * GW + x as usize;
        if seen[i] {
            continue;
        }
        components += 1;
        seen[i] = true;
        q.push_back((x, y));
        while let Some((cx, cy)) = q.pop_front() {
            for (dx, dy) in DIRS {
                let (nx, ny) = (cx + dx, cy + dy);
                if g.get(nx, ny) {
                    let j = ny as usize * GW + nx as usize;
                    if !seen[j] {
                        seen[j] = true;
                        q.push_back((nx, ny));
                    }
                }
            }
        }
    }

    // dış boşluk: (W+2)×(H+2) genişletilmiş ızgarada köşeden flood-fill
    let pw = (w + 2) as usize;
    let mut outside = vec![false; pw * (h + 2) as usize];
    outside[0] = true;
    q.push_back((-1, -1));
    while let Some((cx, cy)) = q.pop_front() {
        for (dx, dy) in DIRS {
            let (nx, ny) = (cx + dx, cy + dy);
            if nx < -1 || ny < -1 || nx > w || ny > h || g.get(nx, ny) {
                continue;
            }
            let j = (ny + 1) as usize * pw + (nx + 1) as usize;
            if !outside[j] {
                outside[j] = true;
                q.push_back((nx, ny));
            }
        }
    }
    let is_out = |x: i32, y: i32| outside[(y + 1) as usize * pw + (x + 1) as usize];
    let mut perimeter = 0;
    for (x, y) in g.filled() {
        for (dx, dy) in DIRS {
            if is_out(x + dx, y + dy) {
                perimeter += 1;
            }
        }
    }
    let mut hole_cells = 0;
    for y in 0..h {
        for x in 0..w {
            if !g.get(x, y) && !is_out(x, y) {
                hole_cells += 1;
            }
        }
    }
    let is_rect = bbox.is_some_and(|(x0, y0, x1, y1)| ((x1 - x0 + 1) * (y1 - y0 + 1)) as u32 == area);
    Analysis { area, perimeter, components, hole_cells, bbox, is_rect }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: &[&str]) -> Grid {
        let mut g = Grid::default();
        for (y, r) in rows.iter().enumerate() {
            for (x, ch) in r.chars().enumerate() {
                g.set(x as i32, y as i32, ch == '#');
            }
        }
        g
    }

    #[test]
    fn dikdortgen() {
        let mut g = Grid::default();
        g.set_rect((2, 1), (7, 4)); // 6 × 4
        let a = analyze(&g);
        assert_eq!((a.area, a.perimeter, a.components, a.hole_cells), (24, 20, 1, 0));
        assert!(a.is_rect);
        assert_eq!(a.dims(), Some((6, 4)));
    }

    #[test]
    fn l_sekli() {
        // alan 10, çevre 16 (Usta örneği)
        let g = grid(&["#...", "#...", "#...", "#...", "######"]);
        let a = analyze(&g);
        assert_eq!((a.area, a.perimeter, a.components), (10, 22, 1));
        let g = grid(&["##..", "##..", "##..", "####"]);
        let a = analyze(&g);
        assert_eq!((a.area, a.perimeter, a.is_rect), (10, 16, false));
    }

    #[test]
    fn kopuk_ve_bosluklu() {
        let a = analyze(&grid(&["##.##"]));
        assert_eq!(a.components, 2);
        let a = analyze(&grid(&["###", "#.#", "###"]));
        assert_eq!((a.area, a.perimeter, a.hole_cells), (8, 12, 1));
    }

    #[test]
    fn kenara_degen_sekil() {
        let mut g = Grid::default();
        g.set_rect((0, 0), (GW as i32 - 1, GH as i32 - 1));
        let a = analyze(&g);
        assert_eq!((a.area, a.perimeter), (96, 40));
    }
}
