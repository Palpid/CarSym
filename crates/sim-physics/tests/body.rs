//! A vehicle built from measured body data keeps those numbers and still stands,
//! whatever the size of the body.

use sim_core::{Command, CommandOutcome, Pose, VehicleClass, WorldConfig};
use sim_physics::{BodyShape, PhysicsError, Scene, Simulation, VehicleSpec};

const FOUR_WHEELED: [VehicleClass; 5] = [
    VehicleClass::Car,
    VehicleClass::Suv,
    VehicleClass::Pickup,
    VehicleClass::Van,
    VehicleClass::Truck,
];

fn shape(class: VehicleClass, length: f64, width: f64, height: f64, mass_kg: f64) -> BodyShape {
    BodyShape {
        class,
        length,
        width,
        height,
        wheelbase: 0.6 * length,
        mass_kg,
    }
}

/// From the smallest car to the tallest truck of the CARLA catalogue.
fn sizes() -> [BodyShape; 6] {
    [
        shape(VehicleClass::Car, 2.21, 1.48, 1.38, 540.0),
        shape(VehicleClass::Car, 4.79, 2.16, 1.49, 1850.0),
        shape(VehicleClass::Suv, 5.57, 2.15, 2.05, 2945.0),
        shape(VehicleClass::Pickup, 6.27, 2.39, 2.10, 3775.0),
        shape(VehicleClass::Van, 6.37, 2.35, 2.43, 4365.0),
        shape(VehicleClass::Truck, 8.47, 2.89, 3.83, 11250.0),
    ]
}

#[test]
fn the_body_numbers_are_the_ones_of_the_spec() {
    for body in sizes() {
        let spec = VehicleSpec::from_body(&body).unwrap();
        assert_eq!(
            spec.chassis_half_extents,
            [body.length / 2.0, body.width / 2.0, body.height / 2.0]
        );
        assert_eq!(spec.wheelbase, body.wheelbase);
        assert_eq!(spec.mass_kg, body.mass_kg);
        assert_eq!(spec.validate(), Ok(()));
    }
}

#[test]
fn every_class_gives_a_valid_spec() {
    for class in FOUR_WHEELED {
        let spec = VehicleSpec::from_body(&shape(class, 5.0, 2.0, 1.8, 2000.0)).unwrap();
        assert_eq!(spec.validate(), Ok(()), "{class:?}");
    }
}

#[test]
fn a_vehicle_with_two_wheels_has_no_spec() {
    for class in [VehicleClass::Bicycle, VehicleClass::Motorbike] {
        let error = VehicleSpec::from_body(&shape(class, 2.0, 0.8, 1.5, 200.0)).unwrap_err();
        assert!(
            matches!(error, PhysicsError::InvalidSpec { field: "class", .. }),
            "{error}"
        );
    }
}

#[test]
fn bad_body_numbers_are_refused() {
    let good = shape(VehicleClass::Car, 4.5, 1.9, 1.5, 1500.0);
    let bad = [
        BodyShape {
            length: 0.0,
            ..good
        },
        BodyShape {
            width: -1.0,
            ..good
        },
        BodyShape {
            height: f64::NAN,
            ..good
        },
        BodyShape {
            mass_kg: 0.0,
            ..good
        },
        BodyShape {
            mass_kg: f64::INFINITY,
            ..good
        },
        BodyShape {
            wheelbase: 0.0,
            ..good
        },
        BodyShape {
            wheelbase: good.length,
            ..good
        },
        BodyShape {
            length: 50.0,
            wheelbase: 20.0,
            ..good
        },
    ];
    for body in bad {
        assert!(VehicleSpec::from_body(&body).is_err(), "{body:?}");
    }
}

#[test]
fn every_size_settles_on_flat_ground_without_moving() {
    for body in sizes() {
        let spec = VehicleSpec::from_body(&body).unwrap();
        let mut sim = Simulation::new(WorldConfig::new(1), spec, &Scene::default()).unwrap();
        let pose = Pose {
            z: spec.rest_height(),
            ..Pose::default()
        };
        let CommandOutcome::Spawned { actor_id } = sim.apply(Command::Spawn { pose }).unwrap()
        else {
            panic!("not spawned");
        };
        for _ in 0..600 {
            sim.step();
        }
        let actor = &sim.snapshot().entities[0];
        assert_eq!(actor.id, actor_id);
        let drift = (actor.pose.z - spec.rest_height()).abs();
        assert!(drift < 0.1, "{body:?} sank or bounced by {drift} m");
        assert!(actor.pose.x.hypot(actor.pose.y) < 0.1, "{body:?} crept");
    }
}
