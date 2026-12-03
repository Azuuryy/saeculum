//! `map-builder`: builds Saeculum map data from Natural Earth.
//!
//! ```sh
//! cargo run -p map-builder --release -- --locations 1500
//! ```

use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::Parser;
use map_builder::{Params, build, download, output, sources};

#[derive(Parser, Debug)]
#[command(about = "Build Saeculum map data from Natural Earth")]
struct Args {
    /// Output directory.
    #[arg(long, default_value = "assets/map/europe")]
    out: PathBuf,
    /// Where downloaded source data is cached.
    #[arg(long, default_value = "data/cache")]
    cache: PathBuf,
    /// Fail instead of downloading missing source files.
    #[arg(long)]
    offline: bool,
    /// Map name stored in map.ron.
    #[arg(long, default_value = "europe")]
    name: String,
    /// Extent in degrees: west,south,east,north.
    #[arg(long, value_delimiter = ',', num_args = 4, allow_hyphen_values = true,
          default_values_t = [-11.0, 34.0, 42.0, 71.5])]
    bbox: Vec<f64>,
    /// Target number of locations.
    #[arg(long, default_value_t = 1500)]
    locations: usize,
    /// Texture width in pixels.
    #[arg(long, default_value_t = 4096)]
    width: usize,
    /// Target locations per province.
    #[arg(long, default_value_t = 7)]
    province_size: usize,
    /// Longest water crossing (km) that becomes a strait link.
    #[arg(long, default_value_t = 40.0)]
    strait_km: f64,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let start = Instant::now();
    let read = |file: &str| -> Result<String> {
        let path = download::natural_earth(&args.cache, file, args.offline)?;
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
    };
    let inputs = sources::Inputs {
        countries: sources::parse_countries(&read(download::COUNTRIES)?)?,
        lakes: sources::parse_lakes(&read(download::LAKES)?)?,
        places: sources::parse_places(&read(download::PLACES)?)?,
    };

    let mut params = Params {
        name: args.name,
        bbox: [args.bbox[0], args.bbox[1], args.bbox[2], args.bbox[3]],
        width: args.width,
        locations: args.locations,
        strait_km: args.strait_km,
        ..Params::default()
    };
    let t = args.province_size.max(2);
    params.province.target = t;
    params.province.min = (t * 5).div_ceil(7).max(1);
    params.province.max = (t * 10).div_ceil(7).max(t);

    let built = build(&inputs, &params)?;
    output::write(&built, &args.out)?;

    let m = &built.map;
    let straits = m
        .adjacency
        .iter()
        .filter(|e| e.kind == sim_data::map::EdgeKind::Strait)
        .count();
    let mut sizes = vec![0usize; m.provinces.len()];
    for l in &m.locations {
        sizes[l.province as usize] += 1;
    }
    let in_range = sizes
        .iter()
        .filter(|&&s| s >= params.province.min && s <= params.province.max)
        .count();
    let km2: f32 = m.locations.iter().map(|l| l.area_km2).sum();
    println!(
        "{} locations (mean {:.0} km²), {} provinces ({} with {}-{} locations), {} areas, {} regions, {} subcontinents",
        m.locations.len(),
        km2 / m.locations.len() as f32,
        m.provinces.len(),
        in_range,
        params.province.min,
        params.province.max,
        m.areas.len(),
        m.regions.len(),
        m.subcontinents.len(),
    );
    println!(
        "{} adjacency edges ({} straits), {}x{} px at {:.2} km/px",
        m.adjacency.len(),
        straits,
        m.meta.width,
        m.meta.height,
        m.meta.km_per_px
    );
    println!(
        "written to {} in {:.1?}",
        args.out.display(),
        start.elapsed()
    );
    Ok(())
}
