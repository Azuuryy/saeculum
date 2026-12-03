//! Armies: the truly dynamic objects. They are stored densely by `ArmyId` (ids are
//! never reused), and an active list holds only the armies that march or besiege.
//! Daily work therefore scales with active armies, not with all armies or locations.
//!
//! Rules (every number below is a guess to tune, not a measured value):
//! - Everyone is at war with everyone unless a peace exists between them.
//! - A march moves one location every `EDGE_DAYS` days along a shortest path.
//!   Routes ignore ownership, so they are static and can be cached forever.
//! - An army stays on its location until it arrives at the next one.
//! - On arrival, the army fights the hostile armies present, lowest id first.
//!   The stronger side wins, keeps its strength minus `LOSS_FRACTION` of the
//!   loser's, and the loser is destroyed. A tie goes to the defender.
//! - An arriving army at an empty location owned by a hostile country besieges it
//!   and stops marching. Siege progress grows by `SIEGE_RATE` per unit of strength
//!   per day, and the location changes hands at `SIEGE_COST`.
//! - An unowned location is taken without a fight. Own or peaceful locations are
//!   passed through, and the march ends there if the route ends.

use std::collections::VecDeque;

use crate::ids::{ArmyId, CountryId, LocId};
use crate::world::{World, WorldError};

/// Days an army needs to cross one adjacency edge.
pub const EDGE_DAYS: u32 = 10;
/// Share of the loser's strength that the winner loses in a battle.
pub const LOSS_FRACTION: f32 = 0.5;
/// Siege progress per day, per unit of besieger strength.
pub const SIEGE_RATE: f32 = 1.0;
/// Siege progress needed to take a location.
pub const SIEGE_COST: f32 = 300.0;
/// The route cache is cleared when it reaches this many pairs, which bounds its memory.
pub const ROUTE_CACHE_CAP: usize = 65_536;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ArmyState {
    Idle,
    Moving,
    Sieging,
    Dead,
}

/// Internal army record. Read it through [`World::army`].
#[derive(Clone, Debug)]
pub(crate) struct Army {
    pub(crate) owner: CountryId,
    pub(crate) loc: LocId,
    pub(crate) strength: f32,
    pub(crate) state: ArmyState,
    /// Stops of the current march, not counting the start. Empty when not marching.
    pub(crate) route: Vec<LocId>,
    /// Index into `route` of the next stop.
    pub(crate) next: usize,
    pub(crate) days_on_edge: u32,
}

/// Read-only view of one army.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ArmyInfo {
    pub id: ArmyId,
    pub owner: CountryId,
    pub loc: LocId,
    pub strength: f32,
    pub state: ArmyState,
    /// Final stop of the current march, if the army is marching.
    pub destination: Option<LocId>,
}

fn ordered(a: CountryId, b: CountryId) -> (u32, u32) {
    if a.0 <= b.0 { (a.0, b.0) } else { (b.0, a.0) }
}

impl World {
    /// Number of armies ever raised, dead ones included.
    pub fn army_count(&self) -> usize {
        self.armies.len()
    }

    /// Length of the active list. Upper bound of the work done by one daily army step.
    pub fn active_army_count(&self) -> usize {
        self.army_active.len()
    }

    /// Snapshot of one army, or `None` if the id was never issued.
    pub fn army(&self, id: ArmyId) -> Option<ArmyInfo> {
        let a = self.armies.get(id.index())?;
        Some(ArmyInfo {
            id,
            owner: a.owner,
            loc: a.loc,
            strength: a.strength,
            state: a.state,
            destination: match a.state {
                ArmyState::Moving => a.route.last().copied(),
                _ => None,
            },
        })
    }

    /// Living armies on a location, in arrival order.
    pub fn armies_at(&self, loc: LocId) -> impl Iterator<Item = ArmyId> + '_ {
        self.army_at[loc.index()].iter().map(|&i| ArmyId(i))
    }

    /// True if the two countries are at peace.
    pub fn at_peace(&self, a: CountryId, b: CountryId) -> bool {
        self.peace.contains(&ordered(a, b))
    }

    /// Two different countries are hostile unless they are at peace.
    fn is_hostile(&self, a: CountryId, b: CountryId) -> bool {
        a != b && !self.peace.contains(&ordered(a, b))
    }

    fn hostile_to_owner(&self, army_owner: CountryId, loc_owner: Option<CountryId>) -> bool {
        loc_owner.is_some_and(|o| self.is_hostile(army_owner, o))
    }

    pub(crate) fn raise_army(
        &mut self,
        owner: CountryId,
        loc: LocId,
        strength: f32,
    ) -> Result<(), WorldError> {
        self.check_country(owner)?;
        self.check_loc(loc)?;
        if !(strength.is_finite() && strength > 0.0) {
            return Err(WorldError("army strength must be finite and > 0".into()));
        }
        let id = ArmyId::from_index(self.armies.len());
        self.armies.push(Army {
            owner,
            loc,
            strength,
            state: ArmyState::Idle,
            route: Vec::new(),
            next: 0,
            days_on_edge: 0,
        });
        self.army_at[loc.index()].push(id.0);
        Ok(())
    }

    pub(crate) fn move_army(&mut self, army: ArmyId, to: LocId) -> Result<(), WorldError> {
        let i = self.living_army_index(army)?;
        self.check_loc(to)?;
        let from = self.armies[i].loc;
        if from == to {
            let a = &mut self.armies[i];
            a.route.clear();
            a.next = 0;
            if matches!(a.state, ArmyState::Moving | ArmyState::Sieging) {
                a.state = ArmyState::Idle;
            }
            return Ok(());
        }
        let path = self
            .route(from, to)
            .ok_or_else(|| WorldError(format!("no route from location {} to {}", from.0, to.0)))?;
        let a = &mut self.armies[i];
        a.route = path;
        a.next = 0;
        a.days_on_edge = 0;
        a.state = ArmyState::Moving;
        self.activate(i as u32);
        Ok(())
    }

    pub(crate) fn make_peace(&mut self, a: CountryId, b: CountryId) -> Result<(), WorldError> {
        self.check_country(a)?;
        self.check_country(b)?;
        if a == b {
            return Err(WorldError("a country cannot make peace with itself".into()));
        }
        self.peace.insert(ordered(a, b));
        // Sieges that are no longer hostile stop. Only active armies can be sieging.
        for idx in self.army_active.clone() {
            let i = idx as usize;
            let army = &self.armies[i];
            if army.state == ArmyState::Sieging
                && !self.hostile_to_owner(army.owner, self.owner[army.loc.index()])
            {
                self.armies[i].state = ArmyState::Idle;
            }
        }
        Ok(())
    }

    /// Advances every active army by one day. Idle and dead armies are not visited.
    pub(crate) fn advance_armies(&mut self) {
        if self.army_active.is_empty() {
            return;
        }
        // Taken out so the loop can mutate the world. Visited in ascending id order.
        let active = std::mem::take(&mut self.army_active);
        let mut still_active = Vec::with_capacity(active.len());
        for idx in active {
            let i = idx as usize;
            match self.armies[i].state {
                ArmyState::Moving => {
                    self.armies[i].days_on_edge += 1;
                    if self.armies[i].days_on_edge >= EDGE_DAYS {
                        self.arrive(i);
                    }
                }
                ArmyState::Sieging => self.siege_day(i),
                ArmyState::Idle | ArmyState::Dead => continue,
            }
            if matches!(self.armies[i].state, ArmyState::Moving | ArmyState::Sieging) {
                still_active.push(idx);
            }
        }
        self.army_active = still_active;
    }

    /// Army `i` reaches the next stop of its route.
    fn arrive(&mut self, i: usize) {
        let origin = self.armies[i].loc;
        let dest = self.armies[i].route[self.armies[i].next];
        self.army_at[origin.index()].retain(|&x| x != i as u32);
        self.army_at[dest.index()].push(i as u32);
        {
            let a = &mut self.armies[i];
            a.loc = dest;
            a.next += 1;
            a.days_on_edge = 0;
        }
        if !self.fight_at(i) {
            return;
        }

        let owner = self.armies[i].owner;
        let loc_owner = self.owner[dest.index()];
        match loc_owner {
            Some(loc_owner) if self.is_hostile(owner, loc_owner) => {
                // Enemy ground with no defender left: lay siege and stop marching.
                let someone_sieging = self.army_at[dest.index()].iter().any(|&j| {
                    j as usize != i && self.armies[j as usize].state == ArmyState::Sieging
                });
                if !someone_sieging {
                    self.siege_progress[dest.index()] = 0.0;
                }
                let a = &mut self.armies[i];
                a.route.clear();
                a.next = 0;
                a.state = ArmyState::Sieging;
            }
            Some(_) => self.continue_or_halt(i),
            None => {
                self.capture(dest, owner);
                self.continue_or_halt(i);
            }
        }
    }

    /// Keeps marching if the route has more stops, otherwise becomes idle.
    fn continue_or_halt(&mut self, i: usize) {
        let a = &mut self.armies[i];
        if a.next < a.route.len() {
            a.state = ArmyState::Moving;
        } else {
            a.route.clear();
            a.next = 0;
            a.state = ArmyState::Idle;
        }
    }

    /// Fights every hostile army on the same location, lowest id first.
    /// Returns `false` if army `i` was destroyed.
    fn fight_at(&mut self, i: usize) -> bool {
        let owner = self.armies[i].owner;
        let loc = self.armies[i].loc.index();
        let mut rivals: Vec<u32> = self.army_at[loc]
            .iter()
            .copied()
            .filter(|&j| j as usize != i && self.is_hostile(owner, self.armies[j as usize].owner))
            .collect();
        rivals.sort_unstable();
        for j in rivals {
            let j = j as usize;
            let a = self.armies[i].strength;
            let d = self.armies[j].strength;
            if a > d {
                self.armies[i].strength = a - d * LOSS_FRACTION;
                self.destroy(j);
            } else {
                self.armies[j].strength = d - a * LOSS_FRACTION;
                self.destroy(i);
                return false;
            }
        }
        true
    }

    /// One day of siege for army `i`.
    fn siege_day(&mut self, i: usize) {
        let owner = self.armies[i].owner;
        let loc = self.armies[i].loc;
        if !self.hostile_to_owner(owner, self.owner[loc.index()]) {
            self.armies[i].state = ArmyState::Idle;
            return;
        }
        let progress = &mut self.siege_progress[loc.index()];
        *progress += self.armies[i].strength * SIEGE_RATE;
        if *progress >= SIEGE_COST {
            self.capture(loc, owner);
        }
    }

    /// Gives a location to `owner`, ends every siege on it and marks its caches dirty.
    fn capture(&mut self, loc: LocId, owner: CountryId) {
        self.owner[loc.index()] = Some(owner);
        self.dirty[loc.index()] = true;
        self.siege_progress[loc.index()] = 0.0;
        for j in self.army_at[loc.index()].clone() {
            let a = &mut self.armies[j as usize];
            if a.state == ArmyState::Sieging {
                a.state = ArmyState::Idle;
            }
        }
    }

    fn destroy(&mut self, j: usize) {
        let loc = self.armies[j].loc.index();
        self.army_at[loc].retain(|&x| x != j as u32);
        let a = &mut self.armies[j];
        a.state = ArmyState::Dead;
        a.strength = 0.0;
        a.route.clear();
        a.next = 0;
    }

    /// Adds an army to the active list, keeping it sorted and free of duplicates.
    fn activate(&mut self, idx: u32) {
        if let Err(pos) = self.army_active.binary_search(&idx) {
            self.army_active.insert(pos, idx);
        }
    }

    fn living_army_index(&self, id: ArmyId) -> Result<usize, WorldError> {
        match self.armies.get(id.index()) {
            Some(a) if a.state != ArmyState::Dead => Ok(id.index()),
            Some(_) => Err(WorldError(format!("army {} is destroyed", id.0))),
            None => Err(WorldError(format!("army {} out of range", id.0))),
        }
    }

    fn check_loc(&self, loc: LocId) -> Result<(), WorldError> {
        if loc.index() < self.len() {
            Ok(())
        } else {
            Err(WorldError(format!("location {} out of range", loc.0)))
        }
    }

    /// Shortest path from `from` to `to`, excluding `from`. Cached per pair.
    /// Returns `None` if the locations are not connected.
    fn route(&mut self, from: LocId, to: LocId) -> Option<Vec<LocId>> {
        let key = (from.0, to.0);
        if let Some(path) = self.route_cache.get(&key) {
            return Some(path.clone());
        }
        let mut parent = vec![u32::MAX; self.len()];
        let mut queue = VecDeque::new();
        parent[from.index()] = from.0;
        queue.push_back(from.0);
        let mut found = false;
        while let Some(v) = queue.pop_front() {
            if v == to.0 {
                found = true;
                break;
            }
            for &w in self.neighbors(LocId(v)) {
                if parent[w as usize] == u32::MAX {
                    parent[w as usize] = v;
                    queue.push_back(w);
                }
            }
        }
        if !found {
            return None;
        }
        let mut path = Vec::new();
        let mut cur = to.0;
        while cur != from.0 {
            path.push(LocId(cur));
            cur = parent[cur as usize];
        }
        path.reverse();
        if self.route_cache.len() >= ROUTE_CACHE_CAP {
            self.route_cache.clear();
        }
        self.route_cache.insert(key, path.clone());
        Some(path)
    }
}
