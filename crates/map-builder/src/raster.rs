//! Raster grid in projected space and scanline polygon filling.

use crate::projection::Laea;

/// Maps projected km to texture pixels. Row 0 is the northern edge.
#[derive(Copy, Clone, Debug)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    pub x_min: f64,
    pub y_max: f64,
    pub km_per_px: f64,
}

impl Grid {
    /// Smallest grid of `width` pixels covering the projected `bbox`
    /// (`[west, south, east, north]` in degrees).
    pub fn covering(proj: &Laea, bbox: [f64; 4], width: usize) -> Self {
        let [w, s, e, n] = bbox;
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        let steps = 200;
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let lon = w + (e - w) * t;
            let lat = s + (n - s) * t;
            for (lo, la) in [(lon, s), (lon, n), (w, lat), (e, lat)] {
                let (x, y) = proj.forward(lo, la);
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
            }
        }
        let km_per_px = (x1 - x0) / width as f64;
        let height = ((y1 - y0) / km_per_px).ceil() as usize;
        Self {
            width,
            height,
            x_min: x0,
            y_max: y1,
            km_per_px,
        }
    }

    pub fn len(&self) -> usize {
        self.width * self.height
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Projected km to continuous pixel coordinates.
    pub fn to_px(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.x_min) / self.km_per_px,
            (self.y_max - y) / self.km_per_px,
        )
    }

    /// Projected km of a pixel centre.
    pub fn center_km(&self, px: usize, py: usize) -> (f64, f64) {
        (
            self.x_min + (px as f64 + 0.5) * self.km_per_px,
            self.y_max - (py as f64 + 0.5) * self.km_per_px,
        )
    }

    pub fn km2_per_px(&self) -> f64 {
        self.km_per_px * self.km_per_px
    }
}

/// Calls `fill(row, x_start, x_end)` for each run of pixels whose centre is
/// inside the polygon (even-odd rule, so holes work). `rings` are in pixel
/// coordinates.
pub fn fill_polygon(
    rings: &[Vec<(f64, f64)>],
    width: usize,
    height: usize,
    mut fill: impl FnMut(usize, usize, usize),
) {
    struct Edge {
        x0: f64,
        y0: f64,
        slope: f64,
        row_end: usize,
    }
    let mut buckets: Vec<Vec<Edge>> = Vec::new();
    let mut first_row = usize::MAX;
    let mut last_row = 0usize;
    let mut pending: Vec<(usize, Edge)> = Vec::new();
    for ring in rings {
        if ring.len() < 3 {
            continue;
        }
        for i in 0..ring.len() {
            let (ax, ay) = ring[i];
            let (bx, by) = ring[(i + 1) % ring.len()];
            if ay == by {
                continue;
            }
            let (ymin, ymax) = if ay < by { (ay, by) } else { (by, ay) };
            // Rows whose centre r + 0.5 lies in [ymin, ymax).
            let r0 = (ymin - 0.5).ceil().max(0.0);
            let r1 = (ymax - 0.5).ceil().min(height as f64);
            if r0 >= r1 {
                continue;
            }
            let (r0, r1) = (r0 as usize, r1 as usize);
            first_row = first_row.min(r0);
            last_row = last_row.max(r1);
            pending.push((
                r0,
                Edge {
                    x0: ax,
                    y0: ay,
                    slope: (bx - ax) / (by - ay),
                    row_end: r1,
                },
            ));
        }
    }
    if pending.is_empty() {
        return;
    }
    buckets.resize_with(last_row - first_row, Vec::new);
    for (r0, e) in pending {
        buckets[r0 - first_row].push(e);
    }
    let mut active: Vec<Edge> = Vec::new();
    let mut xs: Vec<f64> = Vec::new();
    for row in first_row..last_row {
        active.retain(|e| e.row_end > row);
        active.append(&mut buckets[row - first_row]);
        let yc = row as f64 + 0.5;
        xs.clear();
        xs.extend(active.iter().map(|e| e.x0 + (yc - e.y0) * e.slope));
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks_exact(2) {
            let start = (pair[0] - 0.5).ceil().max(0.0);
            let end = (pair[1] - 0.5).ceil().min(width as f64);
            if start < end {
                fill(row, start as usize, end as usize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_square_with_hole() {
        let outer = vec![(1.0, 1.0), (9.0, 1.0), (9.0, 9.0), (1.0, 9.0)];
        let hole = vec![(3.0, 3.0), (7.0, 3.0), (7.0, 7.0), (3.0, 7.0)];
        let mut grid = [0u8; 100];
        fill_polygon(&[outer, hole], 10, 10, |row, a, b| {
            for x in a..b {
                grid[row * 10 + x] = 1;
            }
        });
        let filled: usize = grid.iter().map(|&v| v as usize).sum();
        assert_eq!(filled, 64 - 16);
        assert_eq!(grid[5 * 10 + 5], 0);
        assert_eq!(grid[10 + 1], 1);
    }
}
