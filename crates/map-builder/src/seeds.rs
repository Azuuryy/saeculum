//! Choosing location seed points: settlements first, then evenly spaced
//! filler points where settlements are sparse.

use crate::projection::Laea;
use crate::raster::Grid;
use crate::sources::Place;

#[derive(Clone, Debug)]
pub struct Seed {
    /// Continuous pixel coordinates.
    pub px: f64,
    pub py: f64,
    pub lon: f64,
    pub lat: f64,
    /// Settlement name; `None` for filler seeds.
    pub name: Option<String>,
    pub population: f64,
}

impl Seed {
    pub fn pixel(&self, grid: &Grid) -> usize {
        let x = (self.px as usize).min(grid.width - 1);
        let y = (self.py as usize).min(grid.height - 1);
        y * grid.width + x
    }
}

fn is_land(land: &[u16], grid: &Grid, px: f64, py: f64) -> bool {
    if px < 0.0 || py < 0.0 {
        return false;
    }
    let (x, y) = (px as usize, py as usize);
    x < grid.width && y < grid.height && land[y * grid.width + x] != 0
}

/// Deterministic pseudo-random value in `[0, 1)` from two integers.
fn hash01(a: u64, b: u64) -> f64 {
    let mut h = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Accepts candidates in order, skipping any closer than `spacing` pixels to an
/// already accepted one.
struct Spacing {
    cell: f64,
    cols: usize,
    rows: usize,
    buckets: Vec<Vec<(f64, f64)>>,
}

impl Spacing {
    fn new(grid: &Grid, spacing: f64) -> Self {
        let cols = (grid.width as f64 / spacing).ceil() as usize + 1;
        let rows = (grid.height as f64 / spacing).ceil() as usize + 1;
        Self {
            cell: spacing,
            cols,
            rows,
            buckets: vec![Vec::new(); cols * rows],
        }
    }

    fn try_insert(&mut self, x: f64, y: f64) -> bool {
        let (cx, cy) = ((x / self.cell) as usize, (y / self.cell) as usize);
        let r2 = self.cell * self.cell;
        for ny in cy.saturating_sub(1)..=(cy + 1).min(self.rows - 1) {
            for nx in cx.saturating_sub(1)..=(cx + 1).min(self.cols - 1) {
                for &(ox, oy) in &self.buckets[ny * self.cols + nx] {
                    if (ox - x).powi(2) + (oy - y).powi(2) < r2 {
                        return false;
                    }
                }
            }
        }
        self.buckets[cy * self.cols + cx].push((x, y));
        true
    }
}

fn place_seeds(land: &[u16], grid: &Grid, proj: &Laea, places: &[Seed], spacing: f64) -> Vec<Seed> {
    let mut accepted = Spacing::new(grid, spacing);
    let mut out: Vec<Seed> = places
        .iter()
        .filter(|s| accepted.try_insert(s.px, s.py))
        .cloned()
        .collect();
    let cols = (grid.width as f64 / spacing).ceil() as u64;
    let rows = (grid.height as f64 / spacing).ceil() as u64;
    for j in 0..rows {
        for i in 0..cols {
            let px = (i as f64 + 0.15 + 0.7 * hash01(i, j)) * spacing;
            let py = (j as f64 + 0.15 + 0.7 * hash01(j + 7919, i)) * spacing;
            if is_land(land, grid, px, py) && accepted.try_insert(px, py) {
                let (x, y) = (
                    grid.x_min + px * grid.km_per_px,
                    grid.y_max - py * grid.km_per_px,
                );
                let (lon, lat) = proj.inverse(x, y);
                out.push(Seed {
                    px,
                    py,
                    lon,
                    lat,
                    name: None,
                    population: 0.0,
                });
            }
        }
    }
    out
}

/// Picks about `target` seeds on land: settlements in order of population,
/// then filler points, all at least one common spacing apart. The spacing is
/// found by bisection so the count lands as close to `target` as possible.
pub fn select(
    land: &[u16],
    grid: &Grid,
    proj: &Laea,
    places: &[Place],
    target: usize,
) -> Vec<Seed> {
    let mut candidates: Vec<Seed> = places
        .iter()
        .filter_map(|p| {
            let (x, y) = proj.forward(p.lon, p.lat);
            let (px, py) = grid.to_px(x, y);
            is_land(land, grid, px, py).then(|| Seed {
                px,
                py,
                lon: p.lon,
                lat: p.lat,
                name: Some(p.name.clone()),
                population: p.population,
            })
        })
        .collect();
    candidates.sort_by(|a, b| {
        b.population
            .total_cmp(&a.population)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.px.total_cmp(&b.px))
            .then_with(|| a.py.total_cmp(&b.py))
    });

    let (mut lo, mut hi) = (1.0f64, grid.width.max(grid.height) as f64);
    let mut best: Option<(usize, f64)> = None;
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        let count = place_seeds(land, grid, proj, &candidates, mid).len();
        let err = count.abs_diff(target);
        if best.is_none_or(|(e, _)| err < e) {
            best = Some((err, mid));
        }
        if count > target {
            lo = mid;
        } else {
            hi = mid;
        }
        if err == 0 {
            break;
        }
    }
    let spacing = best.map_or(hi, |(_, s)| s);
    place_seeds(land, grid, proj, &candidates, spacing)
}
