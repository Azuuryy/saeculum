//! Offline map pipeline: Natural Earth data in, Saeculum map files out.
//!
//! 1. Rasterise country polygons (minus lakes) onto an equal-area grid.
//! 2. Pick seeds: settlements first, filler points where they are sparse.
//! 3. Assign each land pixel to its nearest seed (a raster Voronoi diagram
//!    that is clipped to land for free), then clean up fragments and drop
//!    slivers.
//! 4. Extract land borders, and add strait links so the map is connected.
//! 5. Group locations into provinces, areas and regions.
//!
//! Map extent and location count are parameters; the same code builds a
//! 500-location test map or a 30,000-location world.

pub mod download;
pub mod hierarchy;
pub mod output;
pub mod partition;
pub mod projection;
pub mod raster;
pub mod seeds;
pub mod sources;

use anyhow::{Result, bail, ensure};
use rayon::prelude::*;
use sim_data::map::{
    EdgeDef, EdgeKind, GeoCountry, GroupDef, LocationDef, MAP_FORMAT_VERSION, MapFile, MapMeta,
    NamedDef, Projection,
};

use crate::hierarchy::Sizes;
use crate::partition::WATER;
use crate::projection::Laea;
use crate::raster::{Grid, fill_polygon};
use crate::seeds::Seed;
use crate::sources::{Inputs, Polygon};

#[derive(Clone, Debug)]
pub struct Params {
    pub name: String,
    /// `[west, south, east, north]` in degrees.
    pub bbox: [f64; 4],
    /// Texture width in pixels; height follows from the extent.
    pub width: usize,
    /// Target number of locations.
    pub locations: usize,
    pub province: Sizes,
    pub area: Sizes,
    pub region: Sizes,
    /// Water crossings up to this length become strait links.
    pub strait_km: f64,
    /// Locations smaller than this fraction of the mean are removed.
    pub min_location_fraction: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            name: "europe".into(),
            bbox: [-11.0, 34.0, 42.0, 71.5],
            width: 4096,
            locations: 1500,
            province: Sizes {
                target: 7,
                min: 5,
                max: 10,
            },
            area: Sizes {
                target: 6,
                min: 3,
                max: 9,
            },
            region: Sizes {
                target: 6,
                min: 3,
                max: 9,
            },
            strait_km: 40.0,
            min_location_fraction: 0.15,
        }
    }
}

/// Result of a build: the map file plus the per-pixel location ids.
pub struct BuiltMap {
    pub map: MapFile,
    pub grid: Grid,
    /// Location id per pixel, `WATER` for water.
    pub labels: Vec<u32>,
}

fn intersects(poly: &Polygon, bbox: [f64; 4], margin: f64) -> bool {
    let [w, s, e, n] = bbox;
    poly.first().is_some_and(|outer| {
        outer.iter().any(|p| {
            p[0] >= w - margin && p[0] <= e + margin && p[1] >= s - margin && p[1] <= n + margin
        })
    }) || poly.first().is_some_and(|outer| {
        // Polygons larger than the box with no vertex inside it.
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
        for p in outer {
            x0 = x0.min(p[0]);
            x1 = x1.max(p[0]);
            y0 = y0.min(p[1]);
            y1 = y1.max(p[1]);
        }
        x0 <= w && x1 >= e && y0 <= s && y1 >= n
    })
}

fn rasterize(poly: &Polygon, proj: &Laea, grid: &Grid, mut f: impl FnMut(usize)) {
    let rings: Vec<Vec<(f64, f64)>> = poly
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| {
                    let (x, y) = proj.forward(p[0], p[1]);
                    grid.to_px(x, y)
                })
                .collect()
        })
        .collect();
    fill_polygon(&rings, grid.width, grid.height, |row, a, b| {
        for x in a..b {
            f(row * grid.width + x);
        }
    });
}

/// Country index + 1 per pixel, 0 for water and outside the extent.
fn land_mask(inputs: &Inputs, proj: &Laea, grid: &Grid, bbox: [f64; 4]) -> Result<Vec<u16>> {
    ensure!(
        inputs.countries.len() < u16::MAX as usize,
        "too many countries"
    );
    let mut land = vec![0u16; grid.len()];
    for (i, c) in inputs.countries.iter().enumerate() {
        for poly in c.polygons.iter().filter(|p| intersects(p, bbox, 2.0)) {
            rasterize(poly, proj, grid, |p| land[p] = i as u16 + 1);
        }
    }
    for poly in inputs.lakes.iter().filter(|p| intersects(p, bbox, 2.0)) {
        rasterize(poly, proj, grid, |p| land[p] = 0);
    }
    let [w, s, e, n] = bbox;
    land.par_chunks_mut(grid.width)
        .enumerate()
        .for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                if *v != 0 {
                    let (px, py) = grid.center_km(x, y);
                    let (lon, lat) = proj.inverse(px, py);
                    if lon < w || lon > e || lat < s || lat > n {
                        *v = 0;
                    }
                }
            }
        });
    Ok(land)
}

/// Builds the map. Deterministic: same inputs and parameters give the same output.
pub fn build(inputs: &Inputs, params: &Params) -> Result<BuiltMap> {
    let [w, s, e, n] = params.bbox;
    ensure!(w < e && s < n, "bbox must be west,south,east,north");
    ensure!(params.locations >= 2, "need at least 2 locations");
    let proj = Laea::new(0.5 * (w + e), 0.5 * (s + n));
    let grid = Grid::covering(&proj, params.bbox, params.width);
    let land = land_mask(inputs, &proj, &grid, params.bbox)?;
    let land_px = land.iter().filter(|&&c| c != 0).count();
    ensure!(
        land_px >= params.locations * 20,
        "only {land_px} land pixels for {} locations; raise --width",
        params.locations
    );

    let mut seeds = seeds::select(&land, &grid, &proj, &inputs.places, params.locations);
    let mut labels;
    loop {
        labels = partition::assign(&land, &grid, &seeds);
        partition::merge_fragments(&mut labels, &grid, &seeds);
        let areas = partition::areas(&labels, seeds.len());
        let min_px = params.min_location_fraction * land_px as f64 / seeds.len() as f64;
        let keep: Vec<bool> = areas.iter().map(|&a| a as f64 >= min_px).collect();
        if keep.iter().all(|&k| k) {
            break;
        }
        let mut k = keep.iter();
        seeds.retain(|_| *k.next().unwrap());
    }
    let n_loc = seeds.len();

    // Location facts.
    let km2 = grid.km2_per_px();
    let mut area_px = vec![0usize; n_loc];
    let mut sum = vec![[0f64; 2]; n_loc];
    let mut country_px: Vec<Vec<(u16, usize)>> = vec![Vec::new(); n_loc];
    for (p, &l) in labels.iter().enumerate() {
        if l == WATER {
            continue;
        }
        let l = l as usize;
        area_px[l] += 1;
        sum[l][0] += (p % grid.width) as f64 + 0.5;
        sum[l][1] += (p / grid.width) as f64 + 0.5;
        let c = land[p];
        match country_px[l].iter_mut().find(|(k, _)| *k == c) {
            Some((_, count)) => *count += 1,
            None => country_px[l].push((c, 1)),
        }
    }
    let centroid: Vec<[f64; 2]> = (0..n_loc)
        .map(|l| [sum[l][0] / area_px[l] as f64, sum[l][1] / area_px[l] as f64])
        .collect();
    let source_country: Vec<usize> = country_px
        .iter()
        .map(|cs| {
            let (c, _) = cs
                .iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .expect("location without pixels");
            *c as usize - 1
        })
        .collect();

    // Adjacency.
    let borders = partition::land_borders(&labels, &grid);
    let max_px = (params.strait_km / grid.km_per_px).round() as u32;
    let straits = partition::straits(&labels, &grid, n_loc, &borders, max_px);
    let mut adj = vec![Vec::new(); n_loc];
    for (a, b) in borders
        .keys()
        .copied()
        .chain(straits.iter().map(|&(a, b, _)| (a, b)))
    {
        adj[a as usize].push(b);
        adj[b as usize].push(a);
    }

    // Geo countries and subcontinents actually present, in name order.
    let mut used: Vec<usize> = source_country.clone();
    used.sort_unstable();
    used.dedup();
    used.sort_by(|&a, &b| inputs.countries[a].code.cmp(&inputs.countries[b].code));
    let mut sub_names: Vec<&str> = used
        .iter()
        .map(|&c| inputs.countries[c].subcontinent.as_str())
        .collect();
    sub_names.sort_unstable();
    sub_names.dedup();
    let mut country_id = vec![u32::MAX; inputs.countries.len()];
    for (i, &c) in used.iter().enumerate() {
        country_id[c] = i as u32;
    }
    let geo_countries: Vec<GeoCountry> = used
        .iter()
        .enumerate()
        .map(|(i, &c)| GeoCountry {
            id: i as u32,
            code: inputs.countries[c].code.clone(),
            name: inputs.countries[c].name.clone(),
            subcontinent: sub_names
                .binary_search(&inputs.countries[c].subcontinent.as_str())
                .unwrap() as u32,
        })
        .collect();
    let loc_country: Vec<u32> = source_country.iter().map(|&c| country_id[c]).collect();

    // Hierarchy.
    let province = hierarchy::cluster(&adj, &loc_country, &centroid, params.province);
    let n_prov = province.iter().max().map_or(0, |&m| m as usize + 1);
    let prov_country = parent_of(&province, &loc_country, n_prov);
    let (prov_adj, prov_pos) = coarsen(&adj, &province, n_prov, &centroid, &area_px);
    let area = hierarchy::cluster(&prov_adj, &prov_country, &prov_pos, params.area);
    let n_area = area.iter().max().map_or(0, |&m| m as usize + 1);
    let area_country = parent_of(&area, &prov_country, n_area);
    let area_sub: Vec<u32> = area_country
        .iter()
        .map(|&c| geo_countries[c as usize].subcontinent)
        .collect();
    let prov_area_px = sum_by(&province, &area_px, n_prov);
    let (area_adj, area_pos) = coarsen(&prov_adj, &area, n_area, &prov_pos, &prov_area_px);
    let region = hierarchy::cluster(&area_adj, &area_sub, &area_pos, params.region);
    let n_region = region.iter().max().map_or(0, |&m| m as usize + 1);
    let region_sub = parent_of(&region, &area_sub, n_region);

    // Renumber locations so each province's locations are contiguous ids.
    let mut order: Vec<u32> = (0..n_loc as u32).collect();
    order.sort_by_key(|&l| (province[l as usize], l));
    let mut new_id = vec![0u32; n_loc];
    for (new, &old) in order.iter().enumerate() {
        new_id[old as usize] = new as u32;
    }
    for l in labels.iter_mut().filter(|l| **l != WATER) {
        *l = new_id[*l as usize];
    }

    let locations: Vec<LocationDef> = order
        .iter()
        .enumerate()
        .map(|(new, &old)| {
            let o = old as usize;
            LocationDef {
                id: new as u32,
                name: seeds[o].name.clone(),
                province: province[o],
                geo_country: loc_country[o],
                seed: [round6(seeds[o].lon), round6(seeds[o].lat)],
                centroid_px: [centroid[o][0] as f32, centroid[o][1] as f32],
                area_km2: (area_px[o] as f64 * km2) as f32,
            }
        })
        .collect();

    let mut adjacency: Vec<EdgeDef> = borders
        .iter()
        .map(|(&(a, b), &len)| (a, b, EdgeKind::Land, len as f64 * grid.km_per_px))
        .chain(
            straits
                .iter()
                .map(|&(a, b, d)| (a, b, EdgeKind::Strait, d as f64 * grid.km_per_px)),
        )
        .map(|(a, b, kind, km)| {
            let (a, b) = (new_id[a as usize], new_id[b as usize]);
            EdgeDef {
                a: a.min(b),
                b: a.max(b),
                kind,
                length_km: km as f32,
            }
        })
        .collect();
    adjacency.sort_by_key(|e| (e.a, e.b));

    // Names: each group is named after its most populous settlement.
    let prov_names = group_names(&province, n_prov, &seeds, |p| {
        format!("{} {}", geo_countries[prov_country[p] as usize].code, p)
    });
    let pop_by_prov = best_pop(&province, n_prov, &seeds);
    let area_names = child_names(&area, n_area, &prov_names, &pop_by_prov);
    let pop_by_area = max_by_group(&area, n_area, &pop_by_prov);
    let region_names = child_names(&region, n_region, &area_names, &pop_by_area);

    let map = MapFile {
        format_version: MAP_FORMAT_VERSION,
        meta: MapMeta {
            name: params.name.clone(),
            bbox: params.bbox,
            projection: Projection {
                lon0: 0.5 * (w + e),
                lat0: 0.5 * (s + n),
                radius_km: projection::EARTH_RADIUS_KM,
            },
            id_texture: output::ID_TEXTURE.into(),
            width: grid.width as u32,
            height: grid.height as u32,
            x_min_km: grid.x_min,
            y_max_km: grid.y_max,
            km_per_px: grid.km_per_px,
        },
        geo_countries,
        locations,
        provinces: groups(&prov_names, &area),
        areas: groups(&area_names, &region),
        regions: groups(&region_names, &region_sub),
        subcontinents: sub_names
            .iter()
            .enumerate()
            .map(|(i, s)| NamedDef {
                id: i as u32,
                name: (*s).to_owned(),
            })
            .collect(),
        adjacency,
    };
    let problems = map.validate();
    if !problems.is_empty() {
        bail!("built map is invalid:\n  {}", problems.join("\n  "));
    }
    Ok(BuiltMap { map, grid, labels })
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

/// Value of `of` for each cluster (all members share it).
fn parent_of(cluster: &[u32], of: &[u32], n: usize) -> Vec<u32> {
    let mut out = vec![0; n];
    for (u, &c) in cluster.iter().enumerate() {
        out[c as usize] = of[u];
    }
    out
}

fn sum_by(cluster: &[u32], values: &[usize], n: usize) -> Vec<usize> {
    let mut out = vec![0; n];
    for (u, &c) in cluster.iter().enumerate() {
        out[c as usize] += values[u];
    }
    out
}

/// Cluster-level adjacency and area-weighted centroids.
fn coarsen(
    adj: &[Vec<u32>],
    cluster: &[u32],
    n: usize,
    pos: &[[f64; 2]],
    weight: &[usize],
) -> (Vec<Vec<u32>>, Vec<[f64; 2]>) {
    let mut out = vec![Vec::new(); n];
    let mut acc = vec![[0f64; 3]; n];
    for (u, neighbors) in adj.iter().enumerate() {
        let cu = cluster[u];
        let wgt = weight[u] as f64;
        acc[cu as usize][0] += pos[u][0] * wgt;
        acc[cu as usize][1] += pos[u][1] * wgt;
        acc[cu as usize][2] += wgt;
        for &v in neighbors {
            let cv = cluster[v as usize];
            if cv != cu {
                out[cu as usize].push(cv);
            }
        }
    }
    for list in &mut out {
        list.sort_unstable();
        list.dedup();
    }
    let pos = acc.iter().map(|a| [a[0] / a[2], a[1] / a[2]]).collect();
    (out, pos)
}

fn best_pop(cluster: &[u32], n: usize, seeds: &[Seed]) -> Vec<f64> {
    let mut out = vec![-1.0; n];
    for (u, &c) in cluster.iter().enumerate() {
        if seeds[u].name.is_some() {
            out[c as usize] = f64::max(out[c as usize], seeds[u].population);
        }
    }
    out
}

fn max_by_group(cluster: &[u32], n: usize, values: &[f64]) -> Vec<f64> {
    let mut out = vec![f64::MIN; n];
    for (u, &c) in cluster.iter().enumerate() {
        out[c as usize] = f64::max(out[c as usize], values[u]);
    }
    out
}

fn group_names(
    cluster: &[u32],
    n: usize,
    seeds: &[Seed],
    fallback: impl Fn(usize) -> String,
) -> Vec<String> {
    let mut best: Vec<Option<(f64, usize)>> = vec![None; n];
    for (u, &c) in cluster.iter().enumerate() {
        if seeds[u].name.is_none() {
            continue;
        }
        let b = &mut best[c as usize];
        if b.is_none_or(|(p, _)| seeds[u].population > p) {
            *b = Some((seeds[u].population, u));
        }
    }
    best.iter()
        .enumerate()
        .map(|(c, b)| match b {
            Some((_, u)) => seeds[*u].name.clone().unwrap_or_default(),
            None => fallback(c),
        })
        .collect()
}

fn child_names(cluster: &[u32], n: usize, child_names: &[String], pop: &[f64]) -> Vec<String> {
    let mut best: Vec<Option<(f64, usize)>> = vec![None; n];
    for (u, &c) in cluster.iter().enumerate() {
        let b = &mut best[c as usize];
        if b.is_none_or(|(p, _)| pop[u] > p) {
            *b = Some((pop[u], u));
        }
    }
    best.iter()
        .map(|b| child_names[b.expect("empty cluster").1].clone())
        .collect()
}

fn groups(names: &[String], parent: &[u32]) -> Vec<GroupDef> {
    names
        .iter()
        .zip(parent)
        .enumerate()
        .map(|(i, (name, &parent))| GroupDef {
            id: i as u32,
            name: name.clone(),
            parent,
        })
        .collect()
}
