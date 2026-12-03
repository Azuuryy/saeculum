//! Splitting land into locations: nearest-seed (Voronoi) assignment on the
//! raster, fragment cleanup, and adjacency extraction.

use std::collections::{BTreeMap, VecDeque};

use rayon::prelude::*;

use crate::raster::Grid;
use crate::seeds::Seed;

/// Label of water and out-of-map pixels.
pub const WATER: u32 = u32::MAX;

/// Labels every land pixel with the index of its nearest seed (ties go to the
/// lower index, so the result is deterministic).
pub fn assign(land: &[u16], grid: &Grid, seeds: &[Seed]) -> Vec<u32> {
    let land_px = land.iter().filter(|&&c| c != 0).count().max(1);
    let cell = (land_px as f64 / seeds.len().max(1) as f64).sqrt().max(1.0);
    let cols = (grid.width as f64 / cell).ceil() as usize + 1;
    let rows = (grid.height as f64 / cell).ceil() as usize + 1;
    let mut buckets: Vec<Vec<u32>> = vec![Vec::new(); cols * rows];
    for (i, s) in seeds.iter().enumerate() {
        let cx = ((s.px / cell) as usize).min(cols - 1);
        let cy = ((s.py / cell) as usize).min(rows - 1);
        buckets[cy * cols + cx].push(i as u32);
    }
    let max_ring = cols.max(rows);

    let mut labels = vec![WATER; grid.len()];
    labels
        .par_chunks_mut(grid.width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, out) in row.iter_mut().enumerate() {
                if land[y * grid.width + x] == 0 {
                    continue;
                }
                let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
                let (cx, cy) = ((fx / cell) as isize, (fy / cell) as isize);
                let mut best = (f64::MAX, WATER);
                for k in 0..=max_ring as isize {
                    for dy in -k..=k {
                        for dx in -k..=k {
                            if dx.abs() != k && dy.abs() != k {
                                continue;
                            }
                            let (nx, ny) = (cx + dx, cy + dy);
                            if nx < 0 || ny < 0 || nx as usize >= cols || ny as usize >= rows {
                                continue;
                            }
                            for &i in &buckets[ny as usize * cols + nx as usize] {
                                let s = &seeds[i as usize];
                                let d = (s.px - fx).powi(2) + (s.py - fy).powi(2);
                                if d < best.0 || (d == best.0 && i < best.1) {
                                    best = (d, i);
                                }
                            }
                        }
                    }
                    let reach = k as f64 * cell;
                    if best.1 != WATER && best.0 <= reach * reach {
                        break;
                    }
                }
                *out = best.1;
            }
        });
    labels
}

/// Connected components (4-neighbour) of equal labels. Returns the component
/// id per pixel (`WATER` for water) and the number of components.
fn components(labels: &[u32], grid: &Grid) -> (Vec<u32>, usize) {
    let (w, h) = (grid.width, grid.height);
    let mut comp = vec![WATER; labels.len()];
    let mut n = 0u32;
    let mut stack = Vec::new();
    for start in 0..labels.len() {
        if labels[start] == WATER || comp[start] != WATER {
            continue;
        }
        let label = labels[start];
        comp[start] = n;
        stack.push(start);
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            let mut visit = |q: usize| {
                if labels[q] == label && comp[q] == WATER {
                    comp[q] = n;
                    stack.push(q);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x + 1 < w {
                visit(p + 1);
            }
            if y > 0 {
                visit(p - w);
            }
            if y + 1 < h {
                visit(p + w);
            }
        }
        n += 1;
    }
    (comp, n as usize)
}

/// Calls `f(p, q)` for every horizontally or vertically adjacent pixel pair.
fn for_each_neighbor_pair(grid: &Grid, mut f: impl FnMut(usize, usize)) {
    let (w, h) = (grid.width, grid.height);
    for y in 0..h {
        for x in 0..w {
            let p = y * w + x;
            if x + 1 < w {
                f(p, p + 1);
            }
            if y + 1 < h {
                f(p, p + w);
            }
        }
    }
}

/// Makes every location one connected piece of land, except for islands.
/// A piece cut off from its seed that touches other locations joins the
/// neighbour it shares the longest border with; a piece surrounded by water
/// (an island) stays with its nearest seed.
pub fn merge_fragments(labels: &mut [u32], grid: &Grid, seeds: &[Seed]) {
    for _ in 0..8 {
        let (comp, n_comp) = components(labels, grid);
        let mut comp_label = vec![WATER; n_comp];
        let mut comp_size = vec![0usize; n_comp];
        for (p, &c) in comp.iter().enumerate() {
            if c != WATER {
                comp_label[c as usize] = labels[p];
                comp_size[c as usize] += 1;
            }
        }
        // Main piece of each location: the one holding its seed, else the largest.
        let mut main = vec![WATER; seeds.len()];
        let mut has_seed = vec![false; seeds.len()];
        for (i, s) in seeds.iter().enumerate() {
            let p = s.pixel(grid);
            if labels[p] == i as u32 {
                main[i] = comp[p];
                has_seed[i] = true;
            }
        }
        for c in 0..n_comp {
            let l = comp_label[c] as usize;
            if !has_seed[l] && (main[l] == WATER || comp_size[c] > comp_size[main[l] as usize]) {
                main[l] = c as u32;
            }
        }

        let mut contacts: Vec<(u32, u32)> = Vec::new();
        for_each_neighbor_pair(grid, |p, q| {
            let (lp, lq) = (labels[p], labels[q]);
            if lp != WATER && lq != WATER && lp != lq {
                contacts.push((comp[p], lq));
                contacts.push((comp[q], lp));
            }
        });
        contacts.sort_unstable();
        let mut target = vec![WATER; n_comp];
        let mut best_count = vec![0usize; n_comp];
        for run in contacts.chunk_by(|a, b| a == b) {
            let (c, l) = run[0];
            let c = c as usize;
            if main[comp_label[c] as usize] == c as u32 {
                continue;
            }
            if run.len() > best_count[c] {
                best_count[c] = run.len();
                target[c] = l;
            }
        }
        let mut changed = false;
        for (p, label) in labels.iter_mut().enumerate() {
            let c = comp[p];
            if c != WATER && target[c as usize] != WATER {
                *label = target[c as usize];
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// Pixel count per location.
pub fn areas(labels: &[u32], n: usize) -> Vec<usize> {
    let mut a = vec![0usize; n];
    for &l in labels {
        if l != WATER {
            a[l as usize] += 1;
        }
    }
    a
}

/// Shared border length in pixel edges for every pair of touching locations.
pub fn land_borders(labels: &[u32], grid: &Grid) -> BTreeMap<(u32, u32), u32> {
    let mut borders = BTreeMap::new();
    for_each_neighbor_pair(grid, |p, q| {
        let (a, b) = (labels[p], labels[q]);
        if a != WATER && b != WATER && a != b {
            *borders.entry((a.min(b), a.max(b))).or_insert(0) += 1;
        }
    });
    borders
}

fn find(parent: &mut [u32], mut x: u32) -> u32 {
    while parent[x as usize] != x {
        parent[x as usize] = parent[parent[x as usize] as usize];
        x = parent[x as usize];
    }
    x
}

fn union(parent: &mut [u32], a: u32, b: u32) -> bool {
    let (ra, rb) = (find(parent, a), find(parent, b));
    if ra == rb {
        return false;
    }
    let (lo, hi) = (ra.min(rb), ra.max(rb));
    parent[hi as usize] = lo;
    true
}

/// Water crossings between land masses that do not touch: every pair of
/// locations facing each other across at most `max_px` pixels of water, plus
/// the shortest crossings needed to connect whatever is still isolated.
/// Returns `(a, b, crossing_px)` with `a < b`, sorted.
pub fn straits(
    labels: &[u32],
    grid: &Grid,
    n: usize,
    borders: &BTreeMap<(u32, u32), u32>,
    max_px: u32,
) -> Vec<(u32, u32, u32)> {
    let mut parent: Vec<u32> = (0..n as u32).collect();
    for &(a, b) in borders.keys() {
        union(&mut parent, a, b);
    }
    let comp: Vec<u32> = (0..n as u32).map(|i| find(&mut parent, i)).collect();
    if comp.iter().all(|&c| c == comp[0]) {
        return Vec::new();
    }

    // Breadth-first search outward over water from every coast at once.
    let (w, h) = (grid.width, grid.height);
    let mut dist = vec![u32::MAX; labels.len()];
    let mut origin = vec![WATER; labels.len()];
    let mut queue = VecDeque::new();
    for p in 0..labels.len() {
        if labels[p] != WATER {
            dist[p] = 0;
            origin[p] = labels[p];
            let (x, y) = (p % w, p / w);
            let coastal = (x > 0 && labels[p - 1] == WATER)
                || (x + 1 < w && labels[p + 1] == WATER)
                || (y > 0 && labels[p - w] == WATER)
                || (y + 1 < h && labels[p + w] == WATER);
            if coastal {
                queue.push_back(p);
            }
        }
    }
    while let Some(p) = queue.pop_front() {
        let (x, y) = (p % w, p / w);
        let d = dist[p] + 1;
        for (ok, q) in [
            (x > 0, p.wrapping_sub(1)),
            (x + 1 < w, p + 1),
            (y > 0, p.wrapping_sub(w)),
            (y + 1 < h, p + w),
        ] {
            if ok && dist[q] == u32::MAX {
                dist[q] = d;
                origin[q] = origin[p];
                queue.push_back(q);
            }
        }
    }

    let mut candidates: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    for_each_neighbor_pair(grid, |p, q| {
        let (a, b) = (origin[p], origin[q]);
        if a == WATER || b == WATER || a == b || comp[a as usize] == comp[b as usize] {
            return;
        }
        let d = dist[p] + dist[q] + 1;
        let e = candidates.entry((a.min(b), a.max(b))).or_insert(u32::MAX);
        *e = (*e).min(d);
    });

    let mut chosen: BTreeMap<(u32, u32), u32> = BTreeMap::new();
    let mut parent = comp.clone();
    for (&(a, b), &d) in &candidates {
        if d <= max_px {
            chosen.insert((a, b), d);
            union(&mut parent, a, b);
        }
    }
    let mut by_length: Vec<(u32, u32, u32)> =
        candidates.iter().map(|(&(a, b), &d)| (d, a, b)).collect();
    by_length.sort_unstable();
    for (d, a, b) in by_length {
        if union(&mut parent, a, b) {
            chosen.insert((a, b), d);
        }
    }
    chosen.into_iter().map(|((a, b), d)| (a, b, d)).collect()
}
