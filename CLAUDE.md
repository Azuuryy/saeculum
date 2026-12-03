# Saeculum

Performance-first grand strategy game in Rust, inspired by the mechanics of Paradox's
Europa Universalis (EU5-style location map, EU4-style readable gameplay loop).
Full design rationale: `docs/design.md`. Read it before any architectural change.

## The one goal that overrides everything

**Tick time must stay flat from game start to game end.** Paradox games slow down
as campaigns progress; Saeculum exists to not do that. Any feature that makes
ms-per-game-day grow with game date or object count is a bug, not a trade-off.
Prove performance claims with `sim-bench`, never by reasoning alone.

## Hard rules

- **No Paradox content.** Reuse mechanics and ideas only. Never copy their map, history
  files, event text, localisation, art, or system names (no "Universalis", "Clausewitz", etc.).
  Geography comes from Natural Earth (public domain), settlements from Wikidata (CC0).
- **`sim-core` has no Bevy dependency.** The simulation is a plain, headless,
  deterministic Rust library. The client only reads snapshots / sends commands.
- **Determinism.** Same seed + same commands = same state, bit for bit. No HashMap
  iteration order in sim logic, no wall-clock, parallel reductions merged in fixed order.
- **Map size is data, not code.** 500 or 30,000 locations must run through the same code paths.
- **Locations are struct-of-arrays indexed by `LocId(u32)`, not ECS entities.**
  ECS-style storage only for truly dynamic objects (armies, fleets).
- **Derived values are cached and rebuilt only when dirty.** Never recompute all
  modifiers every tick.

## Workspace

```
crates/
  sim-core      data model, tick schedule, modifiers (no Bevy)
  sim-data      load + validate map/content files (RON/TOML)
  sim-bench     headless N-year run, logs tick time vs game date
  map-builder   Natural Earth + Wikidata -> location ID texture, adjacency, hierarchy
  client        Bevy: location-ID shader map, egui panels
```

`client` does not depend on Bevy yet; it is added in Milestone 3 so the pre-commit checks stay fast.

## Current milestone

Milestone 4 — see `docs/design.md#milestones`. Update this line when a milestone closes.

## Commands

```sh
git config core.hooksPath .githooks          # once per clone: enable the pre-commit checks
cargo build --workspace                       # build everything
cargo test --workspace                        # run all tests
cargo fmt --all --check                       # formatting (pre-commit enforces)
cargo clippy --workspace --all-targets -- -D warnings   # lints (pre-commit enforces)
cargo run -p sim-bench --release              # headless tick-time benchmark (Milestone 2)
cargo run -p map-builder --release            # build map data into assets/map/europe (see --help)
cargo run -p client --release                 # game client (Milestone 3)
```

`map-builder` downloads Natural Earth GeoJSON into `data/cache/` on first run
(`--offline` to forbid it) and writes `map.ron`, `locations.png` (location id in RGB)
and `preview.png`. Extent (`--bbox`) and `--locations` are parameters. Output is
deterministic and git-ignored.

`.githooks/pre-commit` runs fmt, clippy and tests with warnings as errors before each commit.
There is no CI: the hook is the gate. Use `git commit --no-verify` only in an emergency.
