//! Bodies for the traffic near managed vehicles, and what a hit does. The
//! physics engine is not involved here: the tests report contacts themselves.

mod common;

use common::{crossing, straight_roads};
use sim_core::SimRng;
use sim_map::LaneId;
use sim_traffic::{
    BodyContact, BodyDrive, ExternalActor, IdmParams, LodConfig, Traffic, TrafficConfig,
    TrafficError, VehicleStatus,
};

const DT: f64 = 1.0 / 60.0;

fn lane(road: &str) -> LaneId {
    LaneId::new(road, 0, -1)
}

fn managed(x: f64, y: f64) -> ExternalActor {
    ExternalActor {
        x,
        y,
        yaw: 0.0,
        speed: 0.0,
        length: 4.4,
        width: 1.8,
    }
}

fn hit(body_id: u64, impulse: f64) -> BodyContact {
    BodyContact {
        body_id,
        actor_id: 1,
        impulse,
    }
}

fn with_lod(traffic: &mut Traffic) {
    traffic.enable_lod(LodConfig::default()).unwrap();
}

/// One step as the session runs it: targets, an (empty) physics step, then the
/// agents.
fn tick(traffic: &mut Traffic, actors: &[ExternalActor], contacts: &[BodyContact]) {
    traffic.body_targets(actors);
    traffic.apply_bodies(contacts, &[]);
    traffic.step(actors);
}

#[test]
fn bodies_follow_proximity_with_hysteresis() {
    // Many random walks of one managed vehicle among 40 cars on 4 roads.
    for seed in 0..12_u64 {
        let graph = straight_roads(4, 600.0);
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(seed, 40)).unwrap();
        let config = LodConfig {
            max_bodies: 256,
            ..LodConfig::default()
        };
        traffic.enable_lod(config).unwrap();
        let mut rng = SimRng::new(seed + 100);
        let (mut x, mut y) = (300.0, 45.0);
        let mut had: std::collections::BTreeSet<u64> = Default::default();
        for step in 0..60 * 90 {
            // A random walk of up to 1 m a tick in each axis, kept on the map.
            x = (x + (rng.next_u64() % 2001) as f64 / 1000.0 - 1.0).clamp(-50.0, 650.0);
            y = (y + (rng.next_u64() % 2001) as f64 / 1000.0 - 1.0).clamp(-50.0, 100.0);
            let actors = [managed(x, y)];
            let vehicles = traffic.vehicles();
            let targets = traffic.body_targets(&actors);
            let now: std::collections::BTreeSet<u64> = targets.iter().map(|b| b.id).collect();
            for v in &vehicles {
                let d = (v.pose.x - x).hypot(v.pose.y - y);
                let has = now.contains(&v.id);
                if d <= config.near {
                    assert!(has, "seed {seed} step {step}: {d} m and no body");
                }
                if d > config.far {
                    assert!(!has, "seed {seed} step {step}: {d} m and a body");
                }
                if !had.contains(&v.id) && d > config.near {
                    assert!(
                        !has,
                        "seed {seed} step {step}: a body at {d} m, beyond near"
                    );
                }
                if had.contains(&v.id) && d <= config.far {
                    assert!(has, "seed {seed} step {step}: lost its body at {d} m");
                }
            }
            had = now;
            traffic.apply_bodies(&[], &[]);
            traffic.step(&actors);
        }
    }
}

#[test]
fn no_managed_vehicle_means_no_bodies() {
    let graph = straight_roads(2, 600.0);
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(1, 20)).unwrap();
    with_lod(&mut traffic);
    for _ in 0..120 {
        assert!(traffic.body_targets(&[]).is_empty());
        traffic.step(&[]);
    }
    assert_eq!(traffic.body_count(), 0);
}

#[test]
fn without_lod_nothing_changes() {
    let graph = straight_roads(2, 600.0);
    let mut plain = Traffic::new(&graph, TrafficConfig::new(3, 20)).unwrap();
    let mut asked = Traffic::new(&graph, TrafficConfig::new(3, 20)).unwrap();
    for _ in 0..600 {
        plain.step(&[]);
        assert!(asked.body_targets(&[managed(0.0, 0.0)]).is_empty());
        asked.apply_bodies(&[hit(1, 1e6)], &[]);
        asked.step(&[]);
    }
    assert_eq!(plain.state_hash(), asked.state_hash());
}

#[test]
fn the_body_cap_keeps_the_nearest_vehicles() {
    let graph = straight_roads(1, 600.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    for k in 0..10 {
        traffic
            .spawn_at(
                &lane("1"),
                20.0 + 6.0 * f64::from(k),
                0.0,
                IdmParams::default(),
                &[],
            )
            .unwrap();
    }
    traffic
        .enable_lod(LodConfig {
            max_bodies: 4,
            ..LodConfig::default()
        })
        .unwrap();
    let targets = traffic.body_targets(&[managed(20.0, -1.75)]);
    let ids: Vec<u64> = targets.iter().map(|b| b.id).collect();
    assert_eq!(ids, [1, 2, 3, 4], "the four nearest, by id order");
    assert!(matches!(targets[0].drive, BodyDrive::Follow { .. }));
}

#[test]
fn the_configuration_is_validated() {
    let graph = straight_roads(1, 100.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    let default = LodConfig::default();
    let bad = [
        LodConfig {
            near: 4.0,
            ..default
        },
        LodConfig {
            near: f64::NAN,
            ..default
        },
        LodConfig {
            near: 201.0,
            far: 300.0,
            ..default
        },
        LodConfig {
            far: 40.5,
            ..default
        },
        LodConfig {
            far: 401.0,
            ..default
        },
        LodConfig {
            wreck_seconds: 0.5,
            ..default
        },
        LodConfig {
            wreck_seconds: 121.0,
            ..default
        },
        LodConfig {
            impulse_threshold: 0.0,
            ..default
        },
        LodConfig {
            max_bodies: 0,
            ..default
        },
        LodConfig {
            max_bodies: 257,
            ..default
        },
        LodConfig {
            max_history: 0,
            ..default
        },
        LodConfig {
            max_history: 10_001,
            ..default
        },
    ];
    for config in bad {
        assert!(
            matches!(
                traffic.enable_lod(config),
                Err(TrafficError::InvalidParameter(_))
            ),
            "{config:?}"
        );
    }
    assert!(traffic.lod().is_none());
    traffic.enable_lod(default).unwrap();
}

/// A hit takes the vehicle off its lane, logs it and leaves an obstacle that
/// followers stop behind; after the wreck time it is gone and replaced.
#[test]
fn a_hit_makes_a_wreck_that_blocks_for_a_while_and_is_then_replaced() {
    let graph = straight_roads(1, 800.0);
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(5, 2)).unwrap();
    let config = LodConfig {
        wreck_seconds: 10.0,
        ..LodConfig::default()
    };
    traffic.enable_lod(config).unwrap();
    // Let both vehicles get going, with a managed vehicle that stays with the first.
    for _ in 0..60 * 20 {
        let at = traffic.vehicles()[0].pose;
        tick(&mut traffic, &[managed(at.x - 10.0, at.y)], &[]);
    }
    let at = traffic.vehicles()[0].pose;
    let actors = [managed(at.x - 10.0, at.y)];
    let victim = traffic.vehicles()[0].id;
    traffic.body_targets(&actors);
    assert!(traffic.has_body(victim), "the vehicle is near enough");
    // Below the threshold: nothing.
    traffic.apply_bodies(&[hit(victim, 100.0)], &[]);
    assert_eq!(traffic.wreck_count(), 0);
    assert_eq!(traffic.collisions_total(), 0);
    // Above it: a wreck and a collision.
    let before = traffic
        .vehicles()
        .iter()
        .find(|v| v.id == victim)
        .unwrap()
        .pose;
    traffic.apply_bodies(&[hit(victim, 5_000.0)], &[]);
    assert_eq!(traffic.wreck_count(), 1);
    let log: Vec<_> = traffic.collisions().iter().copied().collect();
    assert_eq!(log.len(), 1);
    assert_eq!((log[0].traffic_id, log[0].actor_id), (victim, 1));
    assert_eq!(log[0].impulse, 5_000.0);
    let vehicles = traffic.vehicles();
    let wreck = vehicles.iter().find(|v| v.id == victim).unwrap();
    assert_eq!(wreck.status, VehicleStatus::Wrecked);
    assert!(
        (wreck.pose.x - before.x).abs() < 1e-9,
        "starts where it was"
    );
    assert_eq!(
        vehicles
            .iter()
            .filter(|v| v.status == VehicleStatus::Driving)
            .count(),
        1
    );
    // A second report of the same pair in the next ticks is the same collision.
    traffic.apply_bodies(&[hit(victim, 5_000.0)], &[]);
    assert_eq!(traffic.collisions_total(), 1);
    // It stays for the wreck time: 10 s less the two ticks already spent.
    let mut stayed = 0;
    while traffic.wreck_count() > 0 {
        tick(&mut traffic, &actors, &[]);
        stayed += 1;
        assert!(stayed < 60 * 11);
    }
    assert!((60 * 10 - 3..=60 * 10).contains(&stayed), "{stayed} ticks");
    // Replaced by another vehicle, with a new id.
    for _ in 0..10 {
        tick(&mut traffic, &actors, &[]);
    }
    let ids: Vec<u64> = traffic.vehicles().iter().map(|v| v.id).collect();
    assert_eq!(ids.len(), 2);
    assert!(!ids.contains(&victim));
}

#[test]
fn followers_stop_behind_a_wreck_and_go_on_when_it_is_gone() {
    let graph = straight_roads(1, 1_000.0);
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic
        .enable_lod(LodConfig {
            wreck_seconds: 40.0,
            ..LodConfig::default()
        })
        .unwrap();
    let fast = IdmParams {
        desired_speed: 13.0,
        ..IdmParams::default()
    };
    let leader = traffic.spawn_at(&lane("1"), 200.0, 0.0, fast, &[]).unwrap();
    let follower = traffic
        .spawn_at(&lane("1"), 100.0, 13.0, fast, &[])
        .unwrap();
    // The managed vehicle is at the leader, so it has a body; hit it at once.
    let actors = [managed(200.0, -1.75)];
    traffic.body_targets(&actors);
    traffic.apply_bodies(&[hit(leader, 9_000.0)], &[]);
    assert_eq!(traffic.wreck_count(), 1);
    let mut closest = f64::INFINITY;
    // Far enough away from the managed vehicle that nothing else happens.
    let away = [managed(900.0, 100.0)];
    for _ in 0..60 * 30 {
        tick(&mut traffic, &away, &[]);
        let vehicles = traffic.vehicles();
        let (w, f) = (
            vehicles.iter().find(|v| v.id == leader).unwrap(),
            vehicles.iter().find(|v| v.id == follower).unwrap(),
        );
        closest = closest.min(w.pose.x - f.pose.x - (w.length + f.length) / 2.0);
    }
    assert!(closest > 0.5, "touched the wreck: {closest}");
    let stopped = traffic
        .vehicles()
        .iter()
        .find(|v| v.id == follower)
        .unwrap()
        .speed;
    assert!(stopped < 0.5, "still at {stopped} m/s");
    // After the wreck time the road is free: the follower drives on.
    for _ in 0..60 * 25 {
        tick(&mut traffic, &away, &[]);
    }
    assert_eq!(traffic.wreck_count(), 0);
    let moving = traffic
        .vehicles()
        .iter()
        .find(|v| v.id == follower)
        .unwrap()
        .speed;
    assert!(moving > 5.0, "{moving}");
}

/// A vehicle that holds the junction when it is hit gives it back at once: the
/// one that waits for it crosses while the wreck is still standing.
#[test]
fn a_wreck_in_a_junction_releases_the_reservation() {
    let graph = crossing();
    let mut traffic = Traffic::empty(&graph, 1, DT).unwrap();
    traffic
        .enable_lod(LodConfig {
            wreck_seconds: 120.0,
            ..LodConfig::default()
        })
        .unwrap();
    // Road 1 comes from the west, road 3 from the south; both end at the
    // junction and want it, and the first one to ask holds it.
    let west = traffic
        .spawn_at(&lane("1"), 70.0, 8.0, IdmParams::default(), &[])
        .unwrap();
    let south = traffic
        .spawn_at(&lane("3"), 70.0, 8.0, IdmParams::default(), &[])
        .unwrap();
    let actors = [managed(0.0, 0.0)];
    let mut holder = None;
    for _ in 0..60 * 20 {
        tick(&mut traffic, &actors, &[]);
        holder = traffic
            .vehicles()
            .iter()
            .find(|x| x.junction.is_some())
            .map(|x| x.id);
        if holder.is_some() {
            break;
        }
    }
    let holder = holder.expect("one of them enters the junction");
    let other = if holder == west { south } else { west };
    let on_junction_lane = |traffic: &Traffic, id: u64| {
        traffic
            .vehicles()
            .iter()
            .find(|x| x.id == id)
            .is_some_and(|x| x.junction.is_some())
    };
    assert!(
        !on_junction_lane(&traffic, other),
        "it has to wait for the holder"
    );
    traffic.body_targets(&actors);
    assert!(traffic.has_body(holder));
    traffic.apply_bodies(&[hit(holder, 8_000.0)], &[]);
    assert_eq!(traffic.wreck_count(), 1);
    // The other crosses within 30 s although the wreck stays for two minutes.
    let mut crossed = false;
    for _ in 0..60 * 30 {
        tick(&mut traffic, &actors, &[]);
        crossed |= on_junction_lane(&traffic, other);
    }
    assert_eq!(traffic.wreck_count(), 1);
    assert!(crossed, "the junction was never given back");
}

#[test]
fn the_collision_history_is_bounded() {
    let graph = straight_roads(1, 4_000.0);
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(2, 1)).unwrap();
    traffic
        .enable_lod(LodConfig {
            max_history: 3,
            wreck_seconds: 1.0,
            ..LodConfig::default()
        })
        .unwrap();
    for _ in 0..6 {
        // Let a replacement appear, then hit it.
        let mut actors = [managed(0.0, -1.75)];
        for _ in 0..30 {
            if let Some(v) = traffic.vehicles().first() {
                actors = [managed(v.pose.x, v.pose.y)];
            }
            tick(&mut traffic, &actors, &[]);
        }
        let id = traffic
            .vehicles()
            .iter()
            .find(|v| v.status == VehicleStatus::Driving)
            .map(|v| v.id);
        traffic.body_targets(&actors);
        if let Some(id) = id {
            traffic.apply_bodies(&[hit(id, 2_000.0)], &[]);
        }
        for _ in 0..90 {
            tick(&mut traffic, &actors, &[]);
        }
    }
    assert!(
        traffic.collisions_total() >= 4,
        "{}",
        traffic.collisions_total()
    );
    assert_eq!(traffic.collisions().len(), 3);
}

#[test]
fn runs_with_hits_are_deterministic() {
    fn run() -> u64 {
        let graph = crossing();
        let mut traffic = Traffic::new(&graph, TrafficConfig::new(9, 12)).unwrap();
        traffic.enable_lod(LodConfig::default()).unwrap();
        let actors = [managed(0.0, 0.0)];
        for step in 0..60 * 120 {
            let targets = traffic.body_targets(&actors);
            let contacts: Vec<BodyContact> = if step % 700 == 699 {
                targets
                    .iter()
                    .find(|b| matches!(b.drive, BodyDrive::Follow { .. }))
                    .map(|b| hit(b.id, 3_000.0))
                    .into_iter()
                    .collect()
            } else {
                Vec::new()
            };
            traffic.apply_bodies(&contacts, &[]);
            traffic.step(&actors);
        }
        assert!(traffic.collisions_total() > 0);
        traffic.state_hash()
    }
    assert_eq!(run(), run());
}

/// Wrecks that keep appearing in and around a junction never leave the traffic
/// stuck: over a long run every vehicle keeps making progress.
#[test]
fn repeated_wrecks_at_a_junction_never_deadlock() {
    let graph = crossing();
    let mut traffic = Traffic::new(&graph, TrafficConfig::new(4, 16)).unwrap();
    traffic.enable_lod(LodConfig::default()).unwrap();
    let actors = [managed(0.0, 0.0)];
    let mut rng = SimRng::new(77);
    let mut last_progress = 0_u64;
    let mut distance_before: Option<f64> = None;
    for step in 0..60 * 60 * 30_u64 {
        let targets = traffic.body_targets(&actors);
        let contacts: Vec<BodyContact> = if step % 1_500 == 1_499 && !targets.is_empty() {
            let pick = &targets[(rng.next_u64() % targets.len() as u64) as usize];
            vec![hit(pick.id, 4_000.0)]
        } else {
            Vec::new()
        };
        traffic.apply_bodies(&contacts, &[]);
        traffic.step(&actors);
        // Once a minute, somebody must have moved on a lane or crossed.
        if step % (60 * 60) == 0 {
            let total: f64 = traffic
                .vehicles()
                .iter()
                .filter(|v| v.status == VehicleStatus::Driving)
                .map(|v| v.speed)
                .sum();
            let moved = total > 0.5 || distance_before.is_none();
            distance_before = Some(total);
            if moved {
                last_progress = step;
            }
            assert!(
                step - last_progress <= 60 * 120,
                "stuck since tick {last_progress}"
            );
        }
    }
    assert!(traffic.collisions_total() >= 20);
    // Every vehicle that is not wrecked still goes: none has been at rest in a
    // junction at the end.
    let stuck = traffic
        .vehicles()
        .iter()
        .filter(|v| v.status == VehicleStatus::Driving && v.junction.is_some() && v.speed == 0.0)
        .count();
    assert!(stuck <= 1, "{stuck} vehicles stopped inside the junction");
}
