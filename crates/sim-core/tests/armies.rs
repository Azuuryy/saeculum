//! Armies: marches, battles, sieges and peace, all through commands.

use sim_core::army::{EDGE_DAYS, SIEGE_COST, SIEGE_RATE};
use sim_core::{AdjacencyCsr, ArmyId, ArmyState, Command, CountryId, LocId, Setup, World};

const A: CountryId = CountryId(0);
const B: CountryId = CountryId(1);

/// A line of `n` locations. `owners[i]` gives the owner of location `i`.
fn line(owners: &[Option<CountryId>]) -> World {
    let n = owners.len();
    let edges = (0..n as u32 - 1).map(|i| (i, i + 1));
    World::new(Setup {
        n_countries: 2,
        neighbors: AdjacencyCsr::from_undirected_edges(n, edges),
        owner: owners.to_vec(),
        development: vec![1.0; n],
    })
    .unwrap()
}

fn raise(world: &mut World, owner: CountryId, loc: u32, strength: f32) -> ArmyId {
    let id = ArmyId::from_index(world.army_count());
    world
        .apply(Command::RaiseArmy {
            owner,
            loc: LocId(loc),
            strength,
        })
        .unwrap();
    id
}

fn march(world: &mut World, army: ArmyId, to: u32) {
    world
        .apply(Command::MoveArmy {
            army,
            to: LocId(to),
        })
        .unwrap();
}

fn days(world: &mut World, n: u32) {
    for _ in 0..n {
        world.advance_day();
    }
}

#[test]
fn army_marches_one_edge_per_edge_days() {
    let mut world = line(&[Some(A); 4]);
    let army = raise(&mut world, A, 0, 5.0);
    march(&mut world, army, 3);

    days(&mut world, EDGE_DAYS);
    assert_eq!(world.army(army).unwrap().loc, LocId(1));
    days(&mut world, 2 * EDGE_DAYS - 1);
    assert_eq!(world.army(army).unwrap().loc, LocId(2));
    days(&mut world, EDGE_DAYS);
    let info = world.army(army).unwrap();
    assert_eq!(info.loc, LocId(3));
    assert_eq!(info.state, ArmyState::Idle);
    assert_eq!(
        world.active_army_count(),
        0,
        "idle armies leave the active list"
    );
}

#[test]
fn stronger_attacker_wins_and_keeps_part_of_its_strength() {
    let mut world = line(&[Some(A), Some(A)]);
    let attacker = raise(&mut world, A, 0, 10.0);
    let defender = raise(&mut world, B, 1, 4.0);
    march(&mut world, attacker, 1);
    days(&mut world, EDGE_DAYS);

    assert_eq!(world.army(defender).unwrap().state, ArmyState::Dead);
    let info = world.army(attacker).unwrap();
    assert_eq!(info.state, ArmyState::Idle);
    assert!(
        (info.strength - 8.0).abs() < 1e-6,
        "10 - 4 * 0.5, got {}",
        info.strength
    );
}

#[test]
fn weaker_attacker_dies_and_the_defender_survives() {
    let mut world = line(&[Some(A), Some(A)]);
    let attacker = raise(&mut world, A, 0, 3.0);
    let defender = raise(&mut world, B, 1, 10.0);
    march(&mut world, attacker, 1);
    days(&mut world, EDGE_DAYS);

    assert_eq!(world.army(attacker).unwrap().state, ArmyState::Dead);
    assert!((world.army(defender).unwrap().strength - 8.5).abs() < 1e-6);
}

#[test]
fn empty_enemy_location_is_besieged_then_taken() {
    let mut world = line(&[Some(A), Some(B)]);
    let army = raise(&mut world, A, 0, 10.0);
    march(&mut world, army, 1);
    days(&mut world, EDGE_DAYS);
    assert_eq!(world.army(army).unwrap().state, ArmyState::Sieging);
    assert_eq!(world.owner(LocId(1)), Some(B));

    let days_needed = (SIEGE_COST / (10.0 * SIEGE_RATE)).ceil() as u32;
    days(&mut world, days_needed);
    assert_eq!(world.owner(LocId(1)), Some(A));
    assert_eq!(world.army(army).unwrap().state, ArmyState::Idle);
}

#[test]
fn unowned_location_is_taken_without_siege() {
    let mut world = line(&[Some(A), None]);
    let army = raise(&mut world, A, 0, 2.0);
    march(&mut world, army, 1);
    days(&mut world, EDGE_DAYS);
    assert_eq!(world.owner(LocId(1)), Some(A));
    assert_eq!(world.army(army).unwrap().state, ArmyState::Idle);
}

#[test]
fn peace_stops_the_siege_and_lets_armies_pass() {
    let mut world = line(&[Some(A), Some(B), Some(B)]);
    let army = raise(&mut world, A, 0, 10.0);
    march(&mut world, army, 1);
    days(&mut world, EDGE_DAYS);
    assert_eq!(world.army(army).unwrap().state, ArmyState::Sieging);

    world.apply(Command::MakePeace { a: A, b: B }).unwrap();
    assert_eq!(world.army(army).unwrap().state, ArmyState::Idle);
    assert!(world.at_peace(B, A));

    // At peace, B's location is no longer a siege target: the army walks through.
    march(&mut world, army, 2);
    days(&mut world, 2 * EDGE_DAYS);
    assert_eq!(world.army(army).unwrap().loc, LocId(2));
    assert_eq!(world.owner(LocId(2)), Some(B), "no capture at peace");
}

#[test]
fn route_through_enemy_ground_stops_at_first_enemy_location() {
    let mut world = line(&[Some(A), Some(B), Some(B), Some(B)]);
    let army = raise(&mut world, A, 0, 10.0);
    march(&mut world, army, 3);
    days(&mut world, EDGE_DAYS);
    let info = world.army(army).unwrap();
    assert_eq!(info.state, ArmyState::Sieging);
    assert_eq!(info.loc, LocId(1));
    assert_eq!(info.destination, None);
}

#[test]
fn march_to_unconnected_location_is_rejected() {
    let edges = [(0u32, 1u32)];
    let mut world = World::new(Setup {
        n_countries: 1,
        neighbors: AdjacencyCsr::from_undirected_edges(3, edges),
        owner: vec![Some(A); 3],
        development: vec![1.0; 3],
    })
    .unwrap();
    let army = raise(&mut world, A, 0, 1.0);
    assert!(
        world
            .apply(Command::MoveArmy { army, to: LocId(2) })
            .is_err()
    );
}

#[test]
fn invalid_army_commands_are_rejected() {
    let mut world = line(&[Some(A), Some(A)]);
    assert!(
        world
            .apply(Command::RaiseArmy {
                owner: A,
                loc: LocId(0),
                strength: 0.0
            })
            .is_err()
    );
    assert!(
        world
            .apply(Command::MoveArmy {
                army: ArmyId(7),
                to: LocId(1)
            })
            .is_err()
    );
    assert!(world.apply(Command::MakePeace { a: A, b: A }).is_err());
}

#[test]
fn moving_to_current_location_stops_the_army() {
    let mut world = line(&[Some(A); 4]);
    let army = raise(&mut world, A, 0, 5.0);
    march(&mut world, army, 3);
    days(&mut world, 3);
    march(&mut world, army, 0);
    assert_eq!(world.army(army).unwrap().state, ArmyState::Idle);
    days(&mut world, 5 * EDGE_DAYS);
    assert_eq!(world.army(army).unwrap().loc, LocId(0));
}

/// Same commands, same state, bit for bit. Different commands, different state.
#[test]
fn armies_are_deterministic() {
    let run = |target: u32| {
        let mut world = line(&[Some(A); 6]);
        let a = raise(&mut world, A, 0, 6.0);
        let b = raise(&mut world, B, 5, 6.0);
        march(&mut world, a, target);
        march(&mut world, b, 0);
        days(&mut world, 400);
        world.checksum()
    };
    assert_eq!(run(4), run(4));
    assert_ne!(run(4), run(3));
}
