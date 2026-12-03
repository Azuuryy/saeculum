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

On Linux (including WSL Ubuntu), Bevy needs these system packages:

```sh
sudo apt-get install -y libwayland-dev libxkbcommon-dev libudev-dev libasound2-dev pkg-config
```

## Pre-commit checks

There is no CI. Enable the versioned hook once per clone:

```sh
git config core.hooksPath .githooks
```

Each commit then runs `cargo fmt --check`, `cargo clippy -D warnings` and
`cargo test --workspace` (see [`.githooks/pre-commit`](.githooks/pre-commit)).

Map data is derived from Natural Earth (public domain) and Wikidata (CC0).
