//! The simulated world: struct-of-arrays storage indexed by `LocId`.
//!
//! Fields are private so that every change goes through methods that keep the
//! derived caches (`tax_multiplier`, dirty flags) consistent.

use std::collections::{BTreeMap, BTreeSet};

use crate::adjacency::AdjacencyCsr;
use crate::army::Army;
use crate::command::Command;
use crate::date::Date;
use crate::ids::{CountryId, LocId};
use crate::pop::{N_POP_TYPES, PopType};

/// Static and initial data needed to build a `World`.
#[derive(Clone, Debug)]
pub struct Setup {
    pub n_countries: usize,
    pub neighbors: AdjacencyCsr,
    /// Initial owner of each location, indexed by `LocId`.
    pub owner: Vec<Option<CountryId>>,
    /// Development of each location, indexed by `LocId`.
    pub development: Vec<f32>,
}

/// A rejected setup or command. Carries a human-readable message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldError(pub String);

impl std::fmt::Display for WorldError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for WorldError {}

#[derive(Clone, Debug)]
pub struct World {
    pub(crate) date: Date,
    // Static after construction.
    neighbors: AdjacencyCsr,
    n_countries: usize,
    // Dynamic.
    pub(crate) owner: Vec<Option<CountryId>>,
    pub(crate) development: Vec<f32>,
    /// Flat `[location][pop type]` table of pop sizes.
    pub(crate) pops: Vec<f32>,
    /// Cash per country, accumulated in location order.
    pub(crate) treasury: Vec<f64>,
    country_tax_modifier: Vec<f32>,
    // Derived, cached. Rebuilt only for dirty locations.
    pub(crate) tax_multiplier: Vec<f32>,
    pub(crate) income: Vec<f32>,
    pub(crate) dirty: Vec<bool>,
    // Armies. `armies` is indexed by `ArmyId` and never shrinks.
    pub(crate) armies: Vec<Army>,
    /// Sorted ids of armies that may move or besiege. A superset of the real set:
    /// stale entries are dropped the next day they are visited.
    pub(crate) army_active: Vec<u32>,
    /// Living armies present at each location, indexed by `LocId`.
    pub(crate) army_at: Vec<Vec<u32>>,
    /// Siege progress per location, indexed by `LocId`. Reset when a siege starts.
    pub(crate) siege_progress: Vec<f32>,
    /// Peace pairs `(low, high)`, kept ordered so iteration is deterministic.
    pub(crate) peace: BTreeSet<(u32, u32)>,
    /// Shortest routes by `(from, to)`. Derived from the static adjacency, so it
    /// never needs invalidation. Not part of the checksum.
    pub(crate) route_cache: BTreeMap<(u32, u32), Vec<LocId>>,
}

impl World {
    /// Builds a world from `setup`. Initial pops are set from development.
    pub fn new(setup: Setup) -> Result<Self, WorldError> {
        let n = setup.neighbors.len();
        if setup.owner.len() != n || setup.development.len() != n {
            return Err(WorldError(format!(
                "setup arrays disagree: {} neighbour lists, {} owners, {} development values",
                n,
                setup.owner.len(),
                setup.development.len()
            )));
        }
        if let Some(bad) = setup
            .owner
            .iter()
            .flatten()
            .find(|c| c.index() >= setup.n_countries)
        {
            return Err(WorldError(format!("owner {} out of range", bad.0)));
        }
        if setup.development.iter().any(|d| !d.is_finite() || *d < 0.0) {
            return Err(WorldError("development must be finite and >= 0".into()));
        }

        let mut pops = Vec::with_capacity(n * N_POP_TYPES);
        for &dev in &setup.development {
            for t in PopType::ALL {
                pops.push(
                    dev * crate::economy::CAP_PER_DEV[t.index()] * crate::economy::START_FRACTION,
                );
            }
        }

        let mut world = Self {
            date: Date::default(),
            neighbors: setup.neighbors,
            n_countries: setup.n_countries,
            owner: setup.owner,
            development: setup.development,
            pops,
            treasury: vec![0.0; setup.n_countries],
            country_tax_modifier: vec![0.0; setup.n_countries],
            tax_multiplier: vec![1.0; n],
            income: vec![0.0; n],
            dirty: vec![true; n],
            armies: Vec::new(),
            army_active: Vec::new(),
            army_at: vec![Vec::new(); n],
            siege_progress: vec![0.0; n],
            peace: BTreeSet::new(),
            route_cache: BTreeMap::new(),
        };
        world.rebuild_derived();
        Ok(world)
    }

    /// Number of locations.
    pub fn len(&self) -> usize {
        self.owner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn n_countries(&self) -> usize {
        self.n_countries
    }

    pub fn date(&self) -> Date {
        self.date
    }

    pub fn neighbors(&self, loc: LocId) -> &[u32] {
        self.neighbors.neighbors(loc.index())
    }

    pub fn owner(&self, loc: LocId) -> Option<CountryId> {
        self.owner[loc.index()]
    }

    pub fn development(&self, loc: LocId) -> f32 {
        self.development[loc.index()]
    }

    /// Pop sizes of one location, indexed by `PopType::index`.
    pub fn pops(&self, loc: LocId) -> &[f32] {
        let base = loc.index() * N_POP_TYPES;
        &self.pops[base..base + N_POP_TYPES]
    }

    /// Income of one location in the last weekly tick.
    pub fn income(&self, loc: LocId) -> f32 {
        self.income[loc.index()]
    }

    pub fn tax_multiplier(&self, loc: LocId) -> f32 {
        self.tax_multiplier[loc.index()]
    }

    pub fn treasury(&self, country: CountryId) -> f64 {
        self.treasury[country.index()]
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty.iter().filter(|&&d| d).count()
    }

    /// Applies one command. Invalid ids are rejected, not ignored.
    pub fn apply(&mut self, cmd: Command) -> Result<(), WorldError> {
        match cmd {
            Command::TransferLocation { loc, to } => {
                let i = loc.index();
                if i >= self.len() {
                    return Err(WorldError(format!("location {} out of range", loc.0)));
                }
                if let Some(c) = to {
                    self.check_country(c)?;
                }
                self.owner[i] = to;
                self.dirty[i] = true;
            }
            Command::SetCountryTaxModifier { country, value } => {
                self.check_country(country)?;
                if !value.is_finite() {
                    return Err(WorldError("tax modifier must be finite".into()));
                }
                self.country_tax_modifier[country.index()] = value;
                // Scan once per change, not once per tick. Owner lists would make
                // this O(owned locations); a scan keeps the state simple for now.
                for (i, owner) in self.owner.iter().enumerate() {
                    if *owner == Some(country) {
                        self.dirty[i] = true;
                    }
                }
            }
            Command::RaiseArmy {
                owner,
                loc,
                strength,
            } => self.raise_army(owner, loc, strength)?,
            Command::MoveArmy { army, to } => self.move_army(army, to)?,
            Command::MakePeace { a, b } => self.make_peace(a, b)?,
        }
        Ok(())
    }

    /// Rebuilds cached values of dirty locations, in index order.
    pub(crate) fn rebuild_derived(&mut self) {
        for i in 0..self.len() {
            if !self.dirty[i] {
                continue;
            }
            self.tax_multiplier[i] = match self.owner[i] {
                Some(c) => 1.0 + self.country_tax_modifier[c.index()],
                None => 1.0,
            };
            self.dirty[i] = false;
        }
    }

    /// Hash of the whole mutable state. Equal checksums mean equal states, to
    /// the bit. Used by the determinism tests and printed by `sim-bench`.
    pub fn checksum(&self) -> u64 {
        let mut h = Fnv1a::new();
        h.write(&u64::from(self.date.day).to_le_bytes());
        for owner in &self.owner {
            h.write(&owner.map_or(u32::MAX, |c| c.0).to_le_bytes());
        }
        for dev in &self.development {
            h.write(&dev.to_bits().to_le_bytes());
        }
        for pop in &self.pops {
            h.write(&pop.to_bits().to_le_bytes());
        }
        for cash in &self.treasury {
            h.write(&cash.to_bits().to_le_bytes());
        }
        for army in &self.armies {
            h.write(&army.owner.0.to_le_bytes());
            h.write(&army.loc.0.to_le_bytes());
            h.write(&army.strength.to_bits().to_le_bytes());
            h.write(&[army.state as u8]);
            h.write(&army.days_on_edge.to_le_bytes());
            h.write(&(army.next as u64).to_le_bytes());
            h.write(&(army.route.len() as u64).to_le_bytes());
            for stop in &army.route {
                h.write(&stop.0.to_le_bytes());
            }
        }
        for progress in &self.siege_progress {
            h.write(&progress.to_bits().to_le_bytes());
        }
        for (a, b) in &self.peace {
            h.write(&a.to_le_bytes());
            h.write(&b.to_le_bytes());
        }
        h.finish()
    }

    pub(crate) fn check_country(&self, c: CountryId) -> Result<(), WorldError> {
        if c.index() < self.n_countries {
            Ok(())
        } else {
            Err(WorldError(format!("country {} out of range", c.0)))
        }
    }
}

/// 64-bit FNV-1a. Small, dependency-free and stable across platforms.
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}
