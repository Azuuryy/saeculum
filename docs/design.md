# Saeculum — Design

## 1. Why this project exists

Paradox grand strategy games (EU4, EU5, HOI4) are great until mid/late game, when
the simulation slows to a crawl. The slowdown is not rendering; it is the simulation:

- every daily tick touches a growing number of objects (locations, pops, armies, trade);
- scripted triggers/conditions are interpreted repeatedly, per country, per check;
- modifier stacks are recomputed far more often than they change;
- AI for 100+ countries (pathfinding, war/diplomacy evaluation) runs on the same ticks;
- much of the game logic is serialized on one main thread;
- history accumulates and is never compacted.

EU5 makes this worse by design: roughly 7 locations per former EU4 province, plus pops
and markets, and players report a performance wall in the 1600s even on strong CPUs.

Saeculum's bet: same family of mechanics, an architecture built so tick time stays flat.
Graphics are deliberately simple; fun = smooth speed + readable decisions.

Prior project with the same approach: `ante` (a Rust/Bevy take on Balatro, `ante-core`
kept separate from the Bevy app). Saeculum follows the same core/client split.

## 2. Design direction

- **Map:** EU5-style granular locations, grouped in a hierarchy.
- **Gameplay loop:** EU4-style readability. Add EU5 granularity only where it creates
  player decisions, not just more numbers to tick.
- **Two separate goals:**
  1. *Engineering:* flat tick time over a full 400-year campaign.
  2. *Design:* late game still has decisions (instability scaling with size, coalitions,
     automation of tedium). No engine choice fixes this one.
- **Future-proofing:** a deterministic headless core lets an LLM layer (diplomacy,
  narration, AI personalities) sit on top later without rewriting the simulation.

## 3. Map hierarchy

```
Location   smallest unit; the simulation runs here
 └ Province   ~5–10 locations; admin / UI level
    └ Area -> Region -> Subcontinent
```

Rule: simulate at location level, aggregate upward, AI and UI reason at
province/area level through precomputed summaries. The AI never iterates 30k locations.

## 4. Data layout (`sim-core`)

Locations are fixed and dense: struct-of-arrays indexed by ID.

```rust
#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct LocId(u32); // u32: must fit 30k+ locations

pub struct Locations {
    // static (loaded once)
    pub province: Vec<ProvId>,
    pub terrain: Vec<Terrain>,
    pub neighbors: AdjacencyCsr,   // compressed sparse rows, cache-friendly

    // dynamic
    pub owner: Vec<CountryId>,
    pub controller: Vec<CountryId>,
    pub development: Vec<f32>,
    pub pops: PopTable,

    // derived (cached, rebuilt when dirty)
    pub income: Vec<f32>,
    pub dirty: BitVec,
}
```

### Pops

Not individual objects. A fixed-size block per location:

```rust
pub struct PopTable {
    // flat [location][pop_type], stride = N_POP_TYPES
    pub size: Vec<f32>,
    pub culture: Vec<CultureId>, // dominant culture per (location, type) — later
}
```

v1 decision (proposed): pop **types only** (peasants, burghers, nobles, clergy).
Culture/religion added later; the layout allows it without a rewrite.

## 5. Modifier system

- A modifier has a **source** (country, location, ruler, building, event) and a list of
  `(stat, value)` entries.
- When a source changes, it marks dependent locations dirty.
- Each tick, derived stats are rebuilt only for dirty locations.
- Country-level changes dirty that country's locations once, not every day.

## 6. Tick schedule

```
daily    movement, combat, sieges            (active objects only)
weekly   pop growth, production, trade flow  (parallel by region chunk, rayon)
monthly  country budgets, aggregates up the hierarchy
AI       each country thinks every N days, staggered by CountryId % N
```

Parallel results are merged in a fixed order to preserve determinism.
History is bounded: old data compacted into summaries or dropped.
Pathfinding uses precomputed adjacency and per-tick route caches.

## 7. Content and scripting

- Content files (RON/TOML) parsed once and validated by `sim-data`.
- Conditions/effects are compiled at load time (bytecode or closures), never
  interpreted from a syntax tree each tick.

## 8. Map data pipeline (`map-builder`)

- Coastlines/borders: Natural Earth (public domain).
- Historical settlements + coordinates: Wikidata (CC0).
- Locations: Voronoi partition around settlements, clipped to land.
- Output: location-ID texture, adjacency graph, hierarchy files. The game loads only the output.
- Region extent and target location count are build parameters (Europe first at ~1,500 locations, denser and world later).
- v0 (implemented): seeds are Natural Earth populated places (largest first) plus
  evenly spaced filler points, all one common spacing apart, which is bisected to hit the
  target count. Voronoi is computed on an equal-area raster (LAEA), so clipping to land is
  free. Cut-off fragments join their longest-border neighbour, slivers are dropped,
  islands link to the mainland via strait edges (crossings under 40 km, plus the shortest
  crossings needed to connect the graph). Provinces, areas and regions are grown by
  contiguous clustering that never crosses a modern country (provinces, areas) or
  Natural Earth subregion (regions). Wikidata seeds are a follow-up.

## 9. Client

- Bevy, map drawn by one shader: location-ID texture + per-location color lookup table
  (owner, terrain, development map modes).
- UI: `bevy_egui` (Bevy UI is still weak for panel/tooltip-heavy strategy UI).
- Tooltips should explain numbers (breakdown of where a value comes from).

## 10. Legal

Mechanics and ideas are reused; content is not. Own map, own data, own names and text.
(Not legal advice — check before any public release.)

## Milestones

1. `map-builder` produces Europe (Ireland/Portugal to Moscow, full Scandinavia, North
   African coast and western Anatolia), ~1,500 locations for the MVP, clean adjacency +
   hierarchy. Density is scaled up later through the location-count parameter.
2. `sim-core`: locations, owners, pop types, weekly economy; `sim-bench` runs 400 years
   headless and logs ms/day vs date.
3. Client renders the map by owner colour; click a location to inspect it.
4. Armies: movement, combat, sieges, simple peace deal.
5. Basic AI that expands and makes peace.
6. Scale to the whole world; tick-time curve must stay flat (target ±10% from start to end).

Success for the first vertical slice: 400-year headless run with flat tick time,
and the game is still worth playing past 1600.

## Open questions

- Pop cultures/religions in v1, or types only? (proposed: types only)
- Trade model: EU4 node flow vs EU5 markets? (proposed: simple flow first)
- Content format: RON vs TOML vs a small custom DSL for conditions.
- Time unit: daily tick with sparse daily systems, or event queue for movement/combat.
