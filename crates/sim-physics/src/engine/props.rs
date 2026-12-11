//! The props of an engine: boxes moved from outside, see [`crate::Prop`].

use std::collections::BTreeMap;

use rapier3d_f64::prelude::*;
use sim_core::{EntityId, Orientation};

use super::{Engine, PROP_TAG, is_actor, is_prop};
use crate::props::{self, Prop, PropContact, PropDrive, PropState};
use crate::vehicle::pose;
use crate::{GRAVITY, PhysicsError};

/// Per second, the share of its speed a free prop loses to damping. Together
/// with the friction of the ground it brings a pushed car to rest in a few
/// seconds.
const FREE_LINEAR_DAMPING: f64 = 1.5;
/// Same for its turning.
const FREE_ANGULAR_DAMPING: f64 = 3.0;

pub(super) struct PropBody {
    body: RigidBodyHandle,
    half_extents: [f64; 3],
    mass_kg: f64,
    free: bool,
    /// Velocity given to it by its last kinematic move; a prop that is freed
    /// keeps it.
    carried: Vector,
}

/// The shortest signed angle from `from` to `to`, in `(-pi, pi]`.
fn shortest(from: f64, to: f64) -> f64 {
    let delta = (to - from) % std::f64::consts::TAU;
    if delta > std::f64::consts::PI {
        delta - std::f64::consts::TAU
    } else if delta <= -std::f64::consts::PI {
        delta + std::f64::consts::TAU
    } else {
        delta
    }
}

impl Engine {
    /// Makes the props of the engine the ones in `props`: creates the new
    /// ones, removes those not listed and sets how each moves in the next step.
    /// All of `props` is checked first, so a refusal changes nothing.
    pub(crate) fn set_props(&mut self, props: &[Prop], dt: f64) -> Result<(), PhysicsError> {
        props::validate(props)?;
        for prop in props {
            match self.props.get(&prop.id) {
                Some(existing)
                    if existing.half_extents != prop.half_extents
                        || existing.mass_kg != prop.mass_kg =>
                {
                    return Err(PhysicsError::InvalidProp {
                        id: prop.id,
                        requirement: "cannot change its size or mass: remove it and add it again",
                    });
                }
                None if prop.drive == PropDrive::Free => {
                    return Err(PhysicsError::InvalidProp {
                        id: prop.id,
                        requirement: "cannot be created free: it needs a first pose",
                    });
                }
                _ => {}
            }
        }
        let mut sorted: Vec<&Prop> = props.iter().collect();
        sorted.sort_by_key(|prop| prop.id);
        let gone: Vec<u64> = self
            .props
            .keys()
            .filter(|id| sorted.binary_search_by_key(*id, |prop| prop.id).is_err())
            .copied()
            .collect();
        for id in gone {
            if let Some(prop) = self.props.remove(&id) {
                self.bodies.remove(
                    prop.body,
                    &mut self.islands,
                    &mut self.colliders,
                    &mut self.impulse_joints,
                    &mut self.multibody_joints,
                    &mut self.soft_bodies,
                    true,
                );
            }
        }
        for prop in sorted {
            self.drive_prop(prop, dt);
        }
        Ok(())
    }

    fn drive_prop(&mut self, prop: &Prop, dt: f64) {
        let Some(existing) = self.props.get_mut(&prop.id) else {
            // Validated: only a kinematic one can be new.
            if let PropDrive::Kinematic { position, yaw } = prop.drive {
                self.create_prop(prop, position, yaw);
            }
            return;
        };
        let body = &mut self.bodies[existing.body];
        match prop.drive {
            PropDrive::Kinematic { position, yaw } => {
                if existing.free {
                    body.set_body_type(RigidBodyType::KinematicVelocityBased, true);
                    body.set_linear_damping(0.0);
                    body.set_angular_damping(0.0);
                    existing.free = false;
                }
                let target = Vector::from_array(position);
                let now = body.translation();
                let heading = Orientation {
                    x: body.rotation().x,
                    y: body.rotation().y,
                    z: body.rotation().z,
                    w: body.rotation().w,
                }
                .yaw();
                let velocity = (target - now) / dt;
                body.set_linvel(velocity, true);
                body.set_angvel(Vector::new(0.0, 0.0, shortest(heading, yaw) / dt), true);
                existing.carried = velocity;
            }
            PropDrive::Free => {
                if !existing.free {
                    body.set_body_type(RigidBodyType::Dynamic, true);
                    body.set_linear_damping(FREE_LINEAR_DAMPING);
                    body.set_angular_damping(FREE_ANGULAR_DAMPING);
                    body.set_linvel(existing.carried, true);
                    body.set_angvel(Vector::ZERO, true);
                    existing.free = true;
                }
            }
        }
    }

    fn create_prop(&mut self, prop: &Prop, position: [f64; 3], yaw: f64) {
        let body = RigidBodyBuilder::kinematic_velocity_based()
            .pose(pose(position, Orientation::from_yaw(yaw)))
            .enabled_rotations(false, false, true)
            .can_sleep(false);
        let handle = self.bodies.insert(body);
        let [x, y, z] = prop.half_extents;
        let collider = ColliderBuilder::cuboid(x, y, z)
            .mass(prop.mass_kg)
            .user_data(PROP_TAG | u128::from(prop.id));
        self.colliders
            .insert_with_parent(collider, handle, &mut self.bodies);
        self.props.insert(
            prop.id,
            PropBody {
                body: handle,
                half_extents: prop.half_extents,
                mass_kg: prop.mass_kg,
                free: false,
                carried: Vector::ZERO,
            },
        );
    }

    /// Gravity for the free props, as an impulse before the step.
    pub(super) fn pull_free_props(&mut self, dt: f64) {
        for prop in self.props.values().filter(|prop| prop.free) {
            let weight = Vector::new(0.0, 0.0, -GRAVITY * prop.mass_kg * dt);
            self.bodies[prop.body].apply_impulse(weight, true);
        }
    }

    /// Adds to `found` what the last pipeline step solved between props and
    /// vehicles.
    pub(super) fn collect_prop_contacts(&self, found: &mut BTreeMap<(u64, EntityId), f64>) {
        for pair in self.narrow_phase.contact_pairs() {
            if !pair.has_any_active_contact() {
                continue;
            }
            let tags = [pair.collider1, pair.collider2].map(|c| self.colliders[c].user_data);
            let (prop, actor) = match tags {
                [a, b] if is_prop(a) && is_actor(b) => (a, b),
                [a, b] if is_prop(b) && is_actor(a) => (b, a),
                _ => continue,
            };
            // The low 64 bits are the id.
            let key = (prop as u64, EntityId(actor as u64));
            *found.entry(key).or_insert(0.0) += pair.total_impulse_magnitude();
        }
    }

    pub(crate) fn prop_states(&self) -> Vec<PropState> {
        self.props
            .iter()
            .map(|(&id, prop)| {
                let body = &self.bodies[prop.body];
                let rotation = body.rotation();
                let yaw = Orientation {
                    x: rotation.x,
                    y: rotation.y,
                    z: rotation.z,
                    w: rotation.w,
                }
                .yaw();
                PropState {
                    id,
                    position: body.translation().to_array(),
                    yaw,
                    velocity: body.linvel().to_array(),
                    free: prop.free,
                }
            })
            .collect()
    }

    pub(crate) fn prop_contacts(&self) -> &[PropContact] {
        &self.prop_contacts
    }
}
