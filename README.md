# Saeculum

A performance-first grand strategy game in Rust. The map is made of granular
locations, the gameplay loop aims to stay readable, and the simulation is built
so that tick time stays flat from the first day of a campaign to the last.

- Design and rationale: [`docs/design.md`](docs/design.md)
- Working rules and commands: [`CLAUDE.md`](CLAUDE.md)

## Layout

| Crate | Role |
| --- | --- |
| `sim-core` | Headless, deterministic simulation (no Bevy) |
| `sim-data` | Load and validate map/content files |
| `sim-bench` | Headless multi-year run, logs ms per game day |
| `map-builder` | Natural Earth + Wikidata to location map data |
| `client` | Bevy client |

## Build

```sh
cargo test --workspace
```

Map data is derived from Natural Earth (public domain) and Wikidata (CC0).
