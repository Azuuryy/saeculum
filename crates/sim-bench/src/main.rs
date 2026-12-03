//! Headless benchmark: runs the simulation for N game years and logs
//! milliseconds per game day against the game date.
//!
//! ```sh
//! cargo run -p sim-bench --release                      # europe map, 400 years
//! cargo run -p sim-bench --release -- --synthetic 30000 # synthetic grid
//! ```
//!
//! Commands are generated from a fixed seed, so every run does the same work.
//! Timings use the wall clock, but only here, never inside the simulation.

mod synthetic;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::Parser;
use sim_core::{Command, CountryId, LocId, World};
use sim_data::{load_map, setup_from_map};

#[derive(Parser, Debug)]
#[command(about = "Headless tick-time benchmark: ms per game day against date")]
struct Args {
    /// Map file to load.
    #[arg(long, default_value = "assets/map/europe/map.ron")]
    map: PathBuf,
    /// Use a synthetic grid of this many locations instead of a map file.
    #[arg(long)]
    synthetic: Option<usize>,
    /// Campaign length in game years.
    #[arg(long, default_value_t = 400)]
    years: u32,
    /// Length of one reported bucket, in game years.
    #[arg(long, default_value_t = 10)]
    bucket_years: u32,
    /// Location transfers applied at the start of each year.
    #[arg(long, default_value_t = 50)]
    transfers_per_year: u32,
    /// Seed of the command script.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Also write the table as CSV to this file.
    #[arg(long)]
    csv: Option<PathBuf>,
}

/// Deterministic generator for the command script (64-bit LCG, Knuth constants).
struct Lcg(u64);

impl Lcg {
    fn next_u32(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 32) as u32
    }

    fn below(&mut self, n: usize) -> usize {
        self.next_u32() as usize % n
    }
}

struct Row {
    year: i32,
    ms_per_day: f64,
    checksum: u64,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.bucket_years == 0 || args.years % args.bucket_years != 0 {
        bail!("--years must be a multiple of --bucket-years (and bucket-years > 0)");
    }

    let load_start = Instant::now();
    let (setup, label) = match args.synthetic {
        Some(n) => (
            synthetic::grid_setup(n),
            format!("synthetic grid, {n} locations"),
        ),
        None => {
            let map =
                load_map(&args.map).with_context(|| format!("loading {}", args.map.display()))?;
            let n = map.file.locations.len();
            (
                setup_from_map(&map),
                format!("{}, {n} locations", args.map.display()),
            )
        }
    };
    let mut world = World::new(setup).context("building world")?;
    println!("{label}; loaded in {:.1?}", load_start.elapsed());

    let rows = run(&mut world, &args)?;
    report(&rows, &args)?;
    println!("final checksum {:016x}", world.checksum());
    Ok(())
}

fn run(world: &mut World, args: &Args) -> Result<Vec<Row>> {
    let n_loc = world.len();
    let n_countries = world.n_countries();
    let mut rng = Lcg(args.seed);
    let days_per_bucket = args.bucket_years * sim_core::date::DAYS_PER_YEAR;
    let buckets = args.years / args.bucket_years;
    let mut rows = Vec::with_capacity(buckets as usize);

    for _ in 0..buckets {
        let start = Instant::now();
        for _ in 0..days_per_bucket {
            if world.date().day % sim_core::date::DAYS_PER_YEAR == 0 {
                yearly_commands(world, &mut rng, args, n_loc, n_countries)?;
            }
            world.advance_day();
        }
        let elapsed = start.elapsed();
        rows.push(Row {
            year: world.date().year(),
            ms_per_day: elapsed.as_secs_f64() * 1e3 / f64::from(days_per_bucket),
            checksum: world.checksum(),
        });
    }
    Ok(rows)
}

/// The yearly script: some transfers each year, one tax change every five years.
fn yearly_commands(
    world: &mut World,
    rng: &mut Lcg,
    args: &Args,
    n_loc: usize,
    n_countries: usize,
) -> Result<()> {
    let year = world.date().year();
    for _ in 0..args.transfers_per_year {
        let loc = LocId(rng.below(n_loc) as u32);
        let to = Some(CountryId(rng.below(n_countries) as u32));
        world.apply(Command::TransferLocation { loc, to })?;
    }
    if (year - sim_core::date::START_YEAR) % 5 == 0 {
        let country = CountryId(rng.below(n_countries) as u32);
        let value = (rng.below(401) as f32 - 200.0) / 1000.0;
        world.apply(Command::SetCountryTaxModifier { country, value })?;
    }
    Ok(())
}

fn report(rows: &[Row], args: &Args) -> Result<()> {
    let mut out = String::new();
    writeln!(
        out,
        "{:>6}  {:>12}  {:>16}",
        "year", "ms/game-day", "checksum"
    )?;
    for r in rows {
        writeln!(
            out,
            "{:>6}  {:>12.6}  {:016x}",
            r.year, r.ms_per_day, r.checksum
        )?;
    }
    print!("{out}");

    let (slope, mean) = linear_fit(rows);
    // Positive slope = tick time grows with date. Expressed per century, relative to the mean.
    let per_century = 100.0 * slope * 100.0 / mean;
    let first = rows.first().map_or(0.0, |r| r.ms_per_day);
    let last = rows.last().map_or(0.0, |r| r.ms_per_day);
    println!(
        "mean {mean:.6} ms/day; first bucket {first:.6}, last {last:.6} (ratio {:.3}); \
         trend {per_century:+.2}% per century",
        last / first.max(f64::MIN_POSITIVE)
    );

    if let Some(path) = &args.csv {
        let mut csv = String::from("year,ms_per_day,checksum\n");
        for r in rows {
            writeln!(csv, "{},{:.6},{:016x}", r.year, r.ms_per_day, r.checksum)?;
        }
        std::fs::write(path, csv).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// Least-squares slope of ms/day against year, and the mean ms/day.
fn linear_fit(rows: &[Row]) -> (f64, f64) {
    let n = rows.len() as f64;
    if rows.len() < 2 {
        return (0.0, rows.first().map_or(0.0, |r| r.ms_per_day));
    }
    let mean_x = rows.iter().map(|r| f64::from(r.year)).sum::<f64>() / n;
    let mean_y = rows.iter().map(|r| r.ms_per_day).sum::<f64>() / n;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for r in rows {
        let dx = f64::from(r.year) - mean_x;
        sxy += dx * (r.ms_per_day - mean_y);
        sxx += dx * dx;
    }
    (sxy / sxx, mean_y)
}
