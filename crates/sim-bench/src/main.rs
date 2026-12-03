//! Headless benchmark: runs the simulation for N game years and logs
//! milliseconds per game day against the game date.
//!
//! ```sh
//! cargo run -p sim-bench --release                      # europe map, 400 years
//! cargo run -p sim-bench --release -- --synthetic 30000 # synthetic grid
//! cargo run -p sim-bench --release -- --synthetic 1500 --armies 5000 --moves-per-year 2000
//! ```
//!
//! Commands are generated from a fixed seed, so every run does the same work.
//! Timings use the wall clock, but only here, never inside the simulation.

mod synthetic;

use std::fmt::Write as _;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::Parser;
use sim_core::{ArmyId, ArmyState, Command, CountryId, LocId, World};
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
    /// Armies raised at the start, on random locations.
    #[arg(long, default_value_t = 0)]
    armies: usize,
    /// Army march orders issued each year, to random destinations.
    #[arg(long, default_value_t = 50)]
    moves_per_year: u32,
    /// Armies recruited each year on random locations, up to `--armies` alive at once.
    #[arg(long, default_value_t = 0)]
    recruits_per_year: u32,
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
    active_armies: usize,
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
    raise_armies(&mut world, &args)?;
    println!(
        "{label}, {} armies; loaded in {:.1?}",
        world.army_count(),
        load_start.elapsed()
    );

    let campaign = run(&mut world, &args)?;
    report(&campaign.rows, &args)?;
    let alive = (0..world.army_count())
        .filter(|&i| {
            world
                .army(ArmyId::from_index(i))
                .is_some_and(|a| a.state != ArmyState::Dead)
        })
        .count();
    println!(
        "armies: {} raised, {alive} alive at the end; {} march orders rejected \
         (no route, or the army died within this year)",
        world.army_count(),
        campaign.rejected
    );
    println!(
        "commands: {:.1?} in total, route searches and yearly script included",
        campaign.command_time
    );
    println!("final checksum {:016x}", world.checksum());
    Ok(())
}

/// Raises `--armies` armies on random locations, for their current owner.
fn raise_armies(world: &mut World, args: &Args) -> Result<()> {
    let n_loc = world.len();
    let n_countries = world.n_countries();
    let mut rng = Lcg(args.seed ^ 0x5eed_0a71);
    for _ in 0..args.armies {
        let loc = LocId(rng.below(n_loc) as u32);
        let owner = world
            .owner(loc)
            .unwrap_or(CountryId(rng.below(n_countries) as u32));
        let strength = 1.0 + rng.below(100) as f32 / 10.0;
        world.apply(Command::RaiseArmy {
            owner,
            loc,
            strength,
        })?;
    }
    Ok(())
}

/// Ids of the armies that are not destroyed.
fn living_armies(world: &World) -> Vec<ArmyId> {
    (0..world.army_count())
        .map(ArmyId::from_index)
        .filter(|&id| world.army(id).is_some_and(|a| a.state != ArmyState::Dead))
        .collect()
}

/// Runs the campaign. Returns one row per bucket and the number of rejected commands.
/// Result of a campaign: one row per bucket, rejected commands, and time spent on commands.
struct Campaign {
    rows: Vec<Row>,
    rejected: u64,
    command_time: Duration,
}

/// Runs the campaign. Only `advance_day` is timed: command processing is reported
/// separately, because the tick-time claim is about the daily schedule.
fn run(world: &mut World, args: &Args) -> Result<Campaign> {
    let n_loc = world.len();
    let n_countries = world.n_countries();
    let mut rng = Lcg(args.seed);
    let days_per_bucket = args.bucket_years * sim_core::date::DAYS_PER_YEAR;
    let buckets = args.years / args.bucket_years;
    let mut rows = Vec::with_capacity(buckets as usize);
    let mut rejected = 0;
    let mut command_time = Duration::ZERO;

    for _ in 0..buckets {
        let mut tick_time = Duration::ZERO;
        for _ in 0..days_per_bucket {
            if world.date().day % sim_core::date::DAYS_PER_YEAR == 0 {
                let start = Instant::now();
                rejected += yearly_commands(world, &mut rng, args, n_loc, n_countries)?;
                command_time += start.elapsed();
            }
            let start = Instant::now();
            world.advance_day();
            tick_time += start.elapsed();
        }
        rows.push(Row {
            year: world.date().year(),
            ms_per_day: tick_time.as_secs_f64() * 1e3 / f64::from(days_per_bucket),
            active_armies: world.active_army_count(),
            checksum: world.checksum(),
        });
    }
    Ok(Campaign {
        rows,
        rejected,
        command_time,
    })
}

/// The yearly script: transfers each year, army marches, one tax change every five years.
/// Returns how many commands were rejected by the world.
fn yearly_commands(
    world: &mut World,
    rng: &mut Lcg,
    args: &Args,
    n_loc: usize,
    n_countries: usize,
) -> Result<u64> {
    let year = world.date().year();
    for _ in 0..args.transfers_per_year {
        let loc = LocId(rng.below(n_loc) as u32);
        let to = Some(CountryId(rng.below(n_countries) as u32));
        world.apply(Command::TransferLocation { loc, to })?;
    }
    // Recruit back up to `--armies` living armies, at most `--recruits-per-year` a year,
    // so the population (and therefore the active work) stays steady over the campaign.
    let recruits = args
        .recruits_per_year
        .min(args.armies.saturating_sub(living_armies(world).len()) as u32);
    for _ in 0..recruits {
        let loc = LocId(rng.below(n_loc) as u32);
        let owner = world
            .owner(loc)
            .unwrap_or(CountryId(rng.below(n_countries) as u32));
        let strength = 1.0 + rng.below(100) as f32 / 10.0;
        world.apply(Command::RaiseArmy {
            owner,
            loc,
            strength,
        })?;
    }
    let mut rejected = 0;
    // Orders go to living armies only, so a rejection means a real problem (no route).
    let living = living_armies(world);
    if !living.is_empty() {
        for _ in 0..args.moves_per_year {
            let army = living[rng.below(living.len())];
            let to = LocId(rng.below(n_loc) as u32);
            if world.apply(Command::MoveArmy { army, to }).is_err() {
                rejected += 1;
            }
        }
    }
    if (year - sim_core::date::START_YEAR) % 5 == 0 {
        let country = CountryId(rng.below(n_countries) as u32);
        let value = (rng.below(401) as f32 - 200.0) / 1000.0;
        world.apply(Command::SetCountryTaxModifier { country, value })?;
    }
    Ok(rejected)
}

fn report(rows: &[Row], args: &Args) -> Result<()> {
    let mut out = String::new();
    writeln!(
        out,
        "{:>6}  {:>12}  {:>8}  {:>16}",
        "year", "ms/game-day", "active", "checksum"
    )?;
    for r in rows {
        writeln!(
            out,
            "{:>6}  {:>12.6}  {:>8}  {:016x}",
            r.year, r.ms_per_day, r.active_armies, r.checksum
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
        let mut csv = String::from("year,ms_per_day,active_armies,checksum\n");
        for r in rows {
            writeln!(
                csv,
                "{},{:.6},{},{:016x}",
                r.year, r.ms_per_day, r.active_armies, r.checksum
            )?;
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
