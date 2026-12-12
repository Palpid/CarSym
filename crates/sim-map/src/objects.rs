//! Signals, signal references, controllers and road objects of an OpenDRIVE
//! document, reduced to neutral data.
//!
//! What is kept is geometry and meaning: where a thing is (road, `s`, `t`,
//! height, heading), what it is (an enumerated kind) and how signals group
//! (controllers, turn relation). What is **not** kept is any string a file author
//! chose: names, `text`, GUIDs and `userData` can name game assets or third-party
//! products, so they are never copied. Ids are generated here (`sg0`, `ob0`,
//! `ct0`, ..) in a stable order; the numeric id of the source is kept only when
//! it is a plain number. The type, subtype and country codes are kept only when
//! they are short and made of letters, digits and `.-_`.
//!
//! Reading is opt-in ([`read_objects`]): [`crate::LaneGraph::from_xodr`] does not
//! look at these elements, so a map that is loaded without its package does not
//! change behaviour.

use std::collections::{BTreeMap, BTreeSet};

use roxmltree::Node;
use serde::{Deserialize, Serialize};

use crate::parse::{self, child, children, identifier, invalid, number, text};
use crate::{ImportLimits, MapError};

/// Version of the JSON form (`map.objects.json`).
pub const OBJECTS_FORMAT: u32 = 1;
/// Longest type, subtype or country code, in bytes.
const MAX_CODE_BYTES: usize = 16;
/// Largest magnitude of a position or size, in metres.
const MAX_EXTENT: f64 = 1e6;
/// Largest magnitude of a heading, in radians.
const MAX_ANGLE: f64 = 1e3;

/// Bounds on what an untrusted map may make the reader keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectLimits {
    pub max_signals: usize,
    pub max_references: usize,
    pub max_controllers: usize,
    /// Signals one controller may list.
    pub max_controls: usize,
    pub max_objects: usize,
}

impl Default for ObjectLimits {
    fn default() -> Self {
        Self {
            max_signals: 4_096,
            max_references: 16_384,
            max_controllers: 4_096,
            max_controls: 256,
            max_objects: 16_384,
        }
    }
}

/// Which way a signal or object faces relative to the increasing `s`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Facing {
    /// `+`: valid for traffic that drives towards increasing `s`.
    Forward,
    /// `-`: valid for traffic that drives towards decreasing `s`.
    Backward,
    /// `none`, or not stated: valid in both directions.
    Both,
}

/// What a signal is, as far as this project cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// OpenDRIVE types 1000001 to 1000011 (three-light heads and the like).
    TrafficLight,
    /// Type 206.
    Stop,
    /// Type 205.
    Yield,
    Other,
}

/// What a road object is. Chosen from the OpenDRIVE `type` and from the name
/// by a fixed list of generic words; the name itself is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectKind {
    Crosswalk,
    StopLine,
    RoadMarking,
    SignPost,
    Other,
}

/// Where a signal leads, from the one `userData` key that is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TurnRelation {
    Left,
    Right,
    Straight,
}

/// A `<signal>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapSignal {
    /// Generated: `sg0`, `sg1`, .. in order of road, `s`, `t`.
    pub id: String,
    /// The number the source gave it, when it was one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    pub road: String,
    pub s: f64,
    pub t: f64,
    pub z_offset: f64,
    /// `hOffset`, relative to the road, in radians.
    pub heading: f64,
    pub facing: Facing,
    /// `dynamic="yes"`: it can change its state.
    pub dynamic: bool,
    pub kind: SignalKind,
    #[serde(rename = "type")]
    pub signal_type: String,
    pub subtype: String,
    pub country: String,
    /// `value`, when the source gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
}

/// A `<signalReference>`: a road that is governed by a signal placed elsewhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalReference {
    /// The `id` of a [`MapSignal`].
    pub signal: String,
    pub road: String,
    pub s: f64,
    pub t: f64,
    pub facing: Facing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<TurnRelation>,
}

/// A `<controller>`: signals that change together. `sequence` orders the
/// controllers of one junction, which is the order of its phases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignalController {
    /// Generated: `ct0`, `ct1`, ..
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    pub sequence: u32,
    /// Ids of [`MapSignal`]s, sorted.
    pub signals: Vec<String>,
}

/// An `<object>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoadObject {
    /// Generated: `ob0`, `ob1`, ..
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<u64>,
    pub road: String,
    pub s: f64,
    pub t: f64,
    pub z_offset: f64,
    pub heading: f64,
    pub facing: Facing,
    pub kind: ObjectKind,
    pub length: f64,
    pub width: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<f64>,
}

/// Everything read by [`read_objects`], and the content of `map.objects.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapObjects {
    /// [`OBJECTS_FORMAT`].
    pub format: u32,
    pub signals: Vec<MapSignal>,
    pub signal_references: Vec<SignalReference>,
    pub controllers: Vec<SignalController>,
    pub objects: Vec<RoadObject>,
}

impl MapObjects {
    pub fn is_empty(&self) -> bool {
        self.signals.is_empty()
            && self.signal_references.is_empty()
            && self.controllers.is_empty()
            && self.objects.is_empty()
    }

    /// Checks the data of an untrusted file against the map it belongs to:
    /// counts, ids, numbers, codes, roads and `s` within them, and that every
    /// reference leads to a signal. `road_length` gives the length of a road.
    pub fn validate(
        &self,
        road_length: impl Fn(&str) -> Option<f64>,
        limits: &ObjectLimits,
    ) -> Result<(), MapError> {
        if self.format != OBJECTS_FORMAT {
            return Err(invalid(
                "map objects",
                &format!("format {} is not {OBJECTS_FORMAT}", self.format),
            ));
        }
        let counts = [
            ("signals", self.signals.len(), limits.max_signals),
            (
                "signal references",
                self.signal_references.len(),
                limits.max_references,
            ),
            (
                "controllers",
                self.controllers.len(),
                limits.max_controllers,
            ),
            ("objects", self.objects.len(), limits.max_objects),
        ];
        for (what, count, limit) in counts {
            if count > limit {
                return Err(MapError::TooLarge { what, limit });
            }
        }
        let place = |context: &str, road: &str, s: f64, t: f64| {
            let length = road_length(road).ok_or_else(|| MapError::DanglingReference {
                context: context.to_string(),
                target: format!("road {road}"),
            })?;
            if !(s.is_finite() && (0.0..=length + 1e-6).contains(&s)) {
                return Err(invalid(context, "`s` is outside its road"));
            }
            finite(context, "t", t, MAX_EXTENT)
        };
        let mut signal_ids = BTreeSet::new();
        for signal in &self.signals {
            let context = format!("signal {}", signal.id);
            generated("sg", &signal.id, &context)?;
            if !signal_ids.insert(signal.id.as_str()) {
                return Err(invalid(&context, "duplicate id"));
            }
            place(&context, &signal.road, signal.s, signal.t)?;
            finite(&context, "z_offset", signal.z_offset, MAX_EXTENT)?;
            finite(&context, "heading", signal.heading, MAX_ANGLE)?;
            if let Some(value) = signal.value {
                finite(&context, "value", value, MAX_EXTENT)?;
            }
            for (name, code) in [
                ("type", &signal.signal_type),
                ("subtype", &signal.subtype),
                ("country", &signal.country),
            ] {
                code_text(&context, name, code)?;
            }
        }
        for reference in &self.signal_references {
            let context = format!("reference to signal {}", reference.signal);
            if !signal_ids.contains(reference.signal.as_str()) {
                return Err(MapError::DanglingReference {
                    context,
                    target: format!("signal {}", reference.signal),
                });
            }
            place(&context, &reference.road, reference.s, reference.t)?;
        }
        let mut controller_ids = BTreeSet::new();
        for controller in &self.controllers {
            let context = format!("controller {}", controller.id);
            generated("ct", &controller.id, &context)?;
            if !controller_ids.insert(controller.id.as_str()) {
                return Err(invalid(&context, "duplicate id"));
            }
            if controller.signals.len() > limits.max_controls {
                return Err(MapError::TooLarge {
                    what: "signals of a controller",
                    limit: limits.max_controls,
                });
            }
            for pair in controller.signals.windows(2) {
                if id_order(&pair[0], &pair[1]).is_ge() {
                    return Err(invalid(&context, "signals are not sorted and distinct"));
                }
            }
            for id in &controller.signals {
                if !signal_ids.contains(id.as_str()) {
                    return Err(MapError::DanglingReference {
                        context,
                        target: format!("signal {id}"),
                    });
                }
            }
        }
        let mut object_ids = BTreeSet::new();
        for object in &self.objects {
            let context = format!("object {}", object.id);
            generated("ob", &object.id, &context)?;
            if !object_ids.insert(object.id.as_str()) {
                return Err(invalid(&context, "duplicate id"));
            }
            place(&context, &object.road, object.s, object.t)?;
            finite(&context, "z_offset", object.z_offset, MAX_EXTENT)?;
            finite(&context, "heading", object.heading, MAX_ANGLE)?;
            for (name, value) in [
                ("length", Some(object.length)),
                ("width", Some(object.width)),
            ]
            .into_iter()
            .chain([("height", object.height), ("radius", object.radius)])
            {
                if let Some(value) = value
                    && !(value.is_finite() && (0.0..=MAX_EXTENT).contains(&value))
                {
                    return Err(invalid(&context, &format!("`{name}` is out of range")));
                }
            }
        }
        Ok(())
    }
}

/// Reads the signals, controllers and objects of an OpenDRIVE document.
/// Everything is bounded by `limits` and `objects`, and nothing is copied that
/// is not listed in the module documentation.
pub fn read_objects(
    xml: &str,
    limits: ImportLimits,
    objects: &ObjectLimits,
) -> Result<MapObjects, MapError> {
    let document = parse::open(xml, limits)?;
    let root = document.root_element();
    if root.tag_name().name() != "OpenDRIVE" {
        return Err(MapError::NotOpenDrive);
    }
    let mut signals = Vec::new();
    let mut references = Vec::new();
    let mut raw_objects = Vec::new();
    for road in children(root, "road") {
        let id = identifier(road, "road")?;
        let length = number(road, "length", &format!("road {id}"))?;
        for block in children(road, "signals") {
            for node in children(block, "signal") {
                bounded(signals.len(), objects.max_signals, "signals")?;
                signals.push(read_signal(node, &id, length)?);
            }
            for node in children(block, "signalReference") {
                bounded(
                    references.len(),
                    objects.max_references,
                    "signal references",
                )?;
                references.push((read_reference(node, &id, length)?, node));
            }
        }
        for block in children(road, "objects") {
            for node in children(block, "object") {
                bounded(raw_objects.len(), objects.max_objects, "objects")?;
                raw_objects.push(read_object(node, &id, length)?);
            }
        }
    }

    signals
        .sort_by(|a, b| place_order(&a.1.road, a.1.s, a.1.t, &b.1.road, b.1.s, b.1.t, &a.0, &b.0));
    let mut by_source = BTreeMap::new();
    let mut kept = Vec::with_capacity(signals.len());
    for (n, (raw, mut signal)) in signals.into_iter().enumerate() {
        signal.id = format!("sg{n}");
        if by_source.insert(raw.clone(), signal.id.clone()).is_some() {
            return Err(invalid(&format!("signal {raw}"), "duplicate signal id"));
        }
        kept.push(signal);
    }
    let mut signal_references = Vec::with_capacity(references.len());
    for (mut reference, node) in references {
        let raw = text(node, "id", "signalReference")?;
        reference.signal =
            by_source
                .get(raw)
                .cloned()
                .ok_or_else(|| MapError::DanglingReference {
                    context: format!("signalReference on road {}", reference.road),
                    target: "a signal".to_string(),
                })?;
        signal_references.push(reference);
    }
    signal_references
        .sort_by(|a, b| place_order(&a.road, a.s, a.t, &b.road, b.s, b.t, &a.signal, &b.signal));

    let mut controllers = Vec::new();
    for node in children(root, "controller") {
        bounded(controllers.len(), objects.max_controllers, "controllers")?;
        controllers.push(read_controller(node, &by_source, objects)?);
    }
    controllers.sort_by(|a, b| (a.1.sequence, &a.0).cmp(&(b.1.sequence, &b.0)));
    let mut seen = BTreeSet::new();
    let controllers = controllers
        .into_iter()
        .enumerate()
        .map(|(n, (raw, mut controller))| {
            if !seen.insert(raw.clone()) {
                return Err(invalid(&format!("controller {raw}"), "duplicate id"));
            }
            controller.id = format!("ct{n}");
            Ok(controller)
        })
        .collect::<Result<Vec<_>, MapError>>()?;

    raw_objects
        .sort_by(|a, b| place_order(&a.1.road, a.1.s, a.1.t, &b.1.road, b.1.s, b.1.t, &a.0, &b.0));
    let objects = raw_objects
        .into_iter()
        .enumerate()
        .map(|(n, (_, mut object))| {
            object.id = format!("ob{n}");
            object
        })
        .collect();
    Ok(MapObjects {
        format: OBJECTS_FORMAT,
        signals: kept,
        signal_references,
        controllers,
        objects,
    })
}

/// Generated ids in the order of their numbers: `sg9` before `sg10`.
fn id_order(a: &str, b: &str) -> std::cmp::Ordering {
    (a.len(), a).cmp(&(b.len(), b))
}

fn bounded(len: usize, limit: usize, what: &'static str) -> Result<(), MapError> {
    if len >= limit {
        return Err(MapError::TooLarge { what, limit });
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn place_order<K: Ord>(
    road_a: &str,
    s_a: f64,
    t_a: f64,
    road_b: &str,
    s_b: f64,
    t_b: f64,
    key_a: &K,
    key_b: &K,
) -> std::cmp::Ordering {
    road_a
        .cmp(road_b)
        .then(s_a.total_cmp(&s_b))
        .then(t_a.total_cmp(&t_b))
        .then(key_a.cmp(key_b))
}

/// A number that may be absent.
fn optional(node: Node, name: &str, context: &str) -> Result<Option<f64>, MapError> {
    if node.has_attribute(name) {
        number(node, name, context).map(Some)
    } else {
        Ok(None)
    }
}

fn along(node: Node, road: &str, length: f64, context: &str) -> Result<(f64, f64), MapError> {
    let s = number(node, "s", context)?;
    let t = number(node, "t", context)?;
    if !(0.0..=length + 1e-6).contains(&s) || t.abs() > MAX_EXTENT {
        return Err(invalid(
            &format!("{context} on road {road}"),
            "position is outside its road",
        ));
    }
    Ok((s, t))
}

fn facing(node: Node, context: &str) -> Result<Facing, MapError> {
    match node.attribute("orientation") {
        Some("+") => Ok(Facing::Forward),
        Some("-") => Ok(Facing::Backward),
        None | Some("none") => Ok(Facing::Both),
        Some(_) => Err(invalid(context, "orientation must be `+`, `-` or `none`")),
    }
}

/// The only `userData` this reader keeps: `turnRelation` of a `vectorSignal`.
fn turn_relation(node: Node) -> Option<TurnRelation> {
    let value = child(node, "userData")
        .and_then(|data| child(data, "vectorSignal"))
        .and_then(|signal| signal.attribute("turnRelation"))?;
    match value.to_ascii_lowercase().as_str() {
        "left" => Some(TurnRelation::Left),
        "right" => Some(TurnRelation::Right),
        "straight" => Some(TurnRelation::Straight),
        _ => None,
    }
}

fn code(node: Node, name: &str, context: &str) -> Result<String, MapError> {
    let value = node.attribute(name).unwrap_or("-1");
    code_text(context, name, value)?;
    Ok(value.to_string())
}

fn code_text(context: &str, name: &str, value: &str) -> Result<(), MapError> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    if value.is_empty() || value.len() > MAX_CODE_BYTES || !value.bytes().all(plain) {
        return Err(invalid(
            context,
            &format!("`{name}` is not a short code of letters, digits and `.-_`"),
        ));
    }
    Ok(())
}

fn finite(context: &str, name: &str, value: f64, limit: f64) -> Result<(), MapError> {
    if value.is_finite() && value.abs() <= limit {
        Ok(())
    } else {
        Err(invalid(context, &format!("`{name}` is out of range")))
    }
}

/// `prefix` and a number, as written by the reader.
fn generated(prefix: &str, id: &str, context: &str) -> Result<(), MapError> {
    let digits = id.strip_prefix(prefix).unwrap_or("");
    if digits.is_empty() || digits.len() > 9 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid(
            context,
            &format!("id is not `{prefix}` and a number"),
        ));
    }
    Ok(())
}

fn source_number(node: Node) -> Option<u64> {
    node.attribute("id")
        .filter(|id| id.len() <= 15 && id.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|id| id.parse().ok())
}

fn signal_kind(signal_type: &str) -> SignalKind {
    match signal_type {
        "206" => SignalKind::Stop,
        "205" => SignalKind::Yield,
        t if t.len() == 7 && t.starts_with("10000") => SignalKind::TrafficLight,
        _ => SignalKind::Other,
    }
}

fn read_signal(node: Node, road: &str, length: f64) -> Result<(String, MapSignal), MapError> {
    let raw = identifier(node, "signal")?;
    let context = format!("signal {raw} on road {road}");
    let (s, t) = along(node, road, length, &context)?;
    let signal_type = code(node, "type", &context)?;
    let dynamic = match node.attribute("dynamic") {
        None | Some("no") => false,
        Some("yes") => true,
        Some(_) => return Err(invalid(&context, "dynamic must be `yes` or `no`")),
    };
    let value = optional(node, "value", &context)?;
    let z_offset = optional(node, "zOffset", &context)?.unwrap_or(0.0);
    let heading = optional(node, "hOffset", &context)?.unwrap_or(0.0);
    finite(&context, "heading", heading, MAX_ANGLE)?;
    finite(&context, "zOffset", z_offset, MAX_EXTENT)?;
    let signal = MapSignal {
        id: String::new(),
        source_id: source_number(node),
        road: road.to_string(),
        s,
        t,
        z_offset,
        heading,
        facing: facing(node, &context)?,
        dynamic,
        kind: signal_kind(&signal_type),
        subtype: code(node, "subtype", &context)?,
        country: code(node, "country", &context)?,
        signal_type,
        value,
    };
    Ok((raw, signal))
}

fn read_reference(node: Node, road: &str, length: f64) -> Result<SignalReference, MapError> {
    let context = format!("signalReference on road {road}");
    let (s, t) = along(node, road, length, &context)?;
    identifier(node, &context)?;
    Ok(SignalReference {
        signal: String::new(),
        road: road.to_string(),
        s,
        t,
        facing: facing(node, &context)?,
        turn: turn_relation(node),
    })
}

fn read_controller(
    node: Node,
    signals: &BTreeMap<String, String>,
    limits: &ObjectLimits,
) -> Result<(String, SignalController), MapError> {
    let raw = identifier(node, "controller")?;
    let context = format!("controller {raw}");
    let sequence = match node.attribute("sequence") {
        None => 0,
        Some(text) => text
            .trim()
            .parse()
            .map_err(|_| invalid(&context, "`sequence` is not a valid integer"))?,
    };
    let mut listed = BTreeSet::new();
    for control in children(node, "control") {
        if listed.len() >= limits.max_controls {
            return Err(MapError::TooLarge {
                what: "signals of a controller",
                limit: limits.max_controls,
            });
        }
        let id = text(control, "signalId", &context)?;
        let signal = signals.get(id).ok_or_else(|| MapError::DanglingReference {
            context: context.clone(),
            target: "a signal".to_string(),
        })?;
        listed.insert(signal.clone());
    }
    let mut signals: Vec<String> = listed.into_iter().collect();
    signals.sort_by(|a, b| id_order(a, b));
    let controller = SignalController {
        id: String::new(),
        source_id: source_number(node),
        sequence,
        signals,
    };
    Ok((raw, controller))
}

fn object_kind(name: &str, object_type: &str) -> ObjectKind {
    let name = name.to_ascii_lowercase();
    if object_type == "crosswalk" || name.contains("crosswalk") {
        ObjectKind::Crosswalk
    } else if name.contains("stopline") || name.contains("stop_line") {
        ObjectKind::StopLine
    } else if ["stencil", "solid", "dash", "speed", "arrow", "marking"]
        .iter()
        .any(|word| name.contains(word))
    {
        ObjectKind::RoadMarking
    } else if name.contains("signpost") || name.contains("sign_post") {
        ObjectKind::SignPost
    } else {
        ObjectKind::Other
    }
}

fn read_object(node: Node, road: &str, length: f64) -> Result<(String, RoadObject), MapError> {
    let raw = identifier(node, "object")?;
    let context = format!("object {raw} on road {road}");
    let (s, t) = along(node, road, length, &context)?;
    let size = |name: &str| -> Result<Option<f64>, MapError> {
        let value = optional(node, name, &context)?;
        match value {
            Some(v) if !(0.0..=MAX_EXTENT).contains(&v) => {
                Err(invalid(&context, &format!("`{name}` is out of range")))
            }
            other => Ok(other),
        }
    };
    let heading = optional(node, "hdg", &context)?.unwrap_or(0.0);
    let z_offset = optional(node, "zOffset", &context)?.unwrap_or(0.0);
    finite(&context, "hdg", heading, MAX_ANGLE)?;
    finite(&context, "zOffset", z_offset, MAX_EXTENT)?;
    let object = RoadObject {
        id: String::new(),
        source_id: source_number(node),
        road: road.to_string(),
        s,
        t,
        z_offset,
        heading,
        facing: facing(node, &context)?,
        kind: object_kind(
            node.attribute("name").unwrap_or_default(),
            node.attribute("type").unwrap_or_default(),
        ),
        length: size("length")?.unwrap_or(0.0),
        width: size("width")?.unwrap_or(0.0),
        height: size("height")?,
        radius: size("radius")?,
    };
    Ok((raw, object))
}
