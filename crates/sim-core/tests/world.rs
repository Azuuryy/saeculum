//! Behaviour of the headless world: caching, commands, determinism.

use sim_core::{AdjacencyCsr, Command, CountryId, LocId, Setup, World};

/// A line of `n` locations, each neighbour to the next. Owners alternate between
/// two countries and development grows along the line.
fn line_setup(n: usize) -> Setup {
    let edges = (0..n as u32 - 1).map(|i| (i, i + 1));
    Setup {
        n_countries: 2,
        neighbors: AdjacencyCsr::from_undirected_edges(n, edges),
        owner: (0..n).map(|i| Some(CountryId((i % 2) as u32))).collect(),
        development: (0..n).map(|i| 1.0 + i as f32 * 0.5).collect(),
    }
}

#[test]
fn rejects_mismatched_arrays() {
    let mut setup = line_setup(4);
    setup.development.pop();
    assert!(World::new(setup).is_err());
}

#[test]
fn rejects_out_of_range_owner() {
    let mut setup = line_setup(4);
    setup.owner[0] = Some(CountryId(5));
    assert!(World::new(setup).is_err());
}

#[test]
fn starts_with_every_location_dirty_then_clean() {
    let mut world = World::new(line_setup(10)).unwrap();
    assert_eq!(world.dirty_count(), 0, "constructor rebuilds the caches");
    world
        .apply(Command::SetCountryTaxModifier {
            country: CountryId(0),
            value: 0.25,
        })
        .unwrap();
    assert_eq!(world.dirty_count(), 5, "only country 0's five locations");
    world.advance_day();
    assert_eq!(world.dirty_count(), 0);
}

#[test]
fn tax_modifier_reaches_owned_locations_only() {
    let mut world = World::new(line_setup(6)).unwrap();
    world
        .apply(Command::SetCountryTaxModifier {
            country: CountryId(1),
            value: 0.5,
        })
        .unwrap();
    world.advance_day();
    assert_eq!(world.tax_multiplier(LocId(1)), 1.5);
    assert_eq!(world.tax_multiplier(LocId(0)), 1.0);
}

#[test]
fn transfer_changes_owner_and_marks_dirty() {
    let mut world = World::new(line_setup(4)).unwrap();
    world
        .apply(Command::TransferLocation {
            loc: LocId(0),
            to: Some(CountryId(1)),
        })
        .unwrap();
    assert_eq!(world.owner(LocId(0)), Some(CountryId(1)));
    assert_eq!(world.dirty_count(), 1);
}

#[test]
fn invalid_commands_are_rejected() {
    let mut world = World::new(line_setup(4)).unwrap();
    let before = world.checksum();
    assert!(
        world
            .apply(Command::TransferLocation {
                loc: LocId(99),
                to: None
            })
            .is_err()
    );
    assert!(
        world
            .apply(Command::TransferLocation {
                loc: LocId(0),
                to: Some(CountryId(7))
            })
            .is_err()
    );
    assert!(
        world
            .apply(Command::SetCountryTaxModifier {
                country: CountryId(0),
                value: f32::NAN
            })
            .is_err()
    );
    assert_eq!(world.checksum(), before, "rejected commands change nothing");
}

#[test]
fn economy_grows_pops_and_pays_owners() {
    let mut world = World::new(line_setup(4)).unwrap();
    let pop_before: f32 = world.pops(LocId(3)).iter().sum();
    for _ in 0..7 {
        world.advance_day();
    }
    assert_eq!(world.date().day, 7);
    let pop_after: f32 = world.pops(LocId(3)).iter().sum();
    assert!(pop_after > pop_before, "logistic growth towards capacity");
    assert!(world.income(LocId(3)) > 0.0);
    assert!(world.treasury(CountryId(1)) > 0.0);
}

#[test]
fn same_setup_and_commands_give_same_checksum() {
    let script = [
        Command::SetCountryTaxModifier {
            country: CountryId(0),
            value: 0.1,
        },
        Command::TransferLocation {
            loc: LocId(2),
            to: Some(CountryId(0)),
        },
        Command::TransferLocation {
            loc: LocId(5),
            to: None,
        },
    ];
    let run = || {
        let mut world = World::new(line_setup(40)).unwrap();
        for day in 0..3000 {
            if day % 500 == 0 {
                for cmd in script {
                    world.apply(cmd).unwrap();
                }
            }
            world.advance_day();
        }
        world.checksum()
    };
    assert_eq!(run(), run());
}

#[test]
fn different_commands_change_checksum() {
    let run = |value: f32| {
        let mut world = World::new(line_setup(10)).unwrap();
        world
            .apply(Command::SetCountryTaxModifier {
                country: CountryId(0),
                value,
            })
            .unwrap();
        for _ in 0..70 {
            world.advance_day();
        }
        world.checksum()
    };
    assert_ne!(run(0.1), run(0.2));
}
