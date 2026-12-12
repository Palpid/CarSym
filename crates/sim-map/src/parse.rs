//! XML to an intermediate road model. Nothing in the document is executed,
//! fetched or opened.

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

use roxmltree::{Document, Node, ParsingOptions};
use sim_core::SurfaceKind;

use crate::geometry::{Cubic, Geometry, MAX_TURN, Shape};
use crate::{
    Connection, ContactPoint, GeoOffset, Header, ImportLimits, Junction, LaneType, MapError, Road,
    TrafficRule,
};

/// Largest magnitude accepted for any number in the document.
const MAX_NUMBER: f64 = 1e9;
/// Longest road accepted, in metres.
const MAX_ROAD_LENGTH: f64 = 1e6;
const MAX_LANES_PER_SIDE: usize = 128;
/// Longest road or junction id, in bytes; ids are copied into lanes and edges.
const MAX_ID_BYTES: usize = 64;
/// Gap tolerated between consecutive reference line elements, in metres.
const S_TOLERANCE: f64 = 1e-3;
/// Jump tolerated where one element of a reference line meets the next, in
/// metres and radians.
const POSITION_TOLERANCE: f64 = 0.05;
const HEADING_TOLERANCE: f64 = 0.01;
/// Largest total heading change of all reference lines of a map, in radians. It
/// bounds the work of integrating spirals over a whole document.
const MAX_MAP_TURN: f64 = 100_000.0;

pub(crate) struct ParsedMap {
    pub header: Header,
    pub roads: BTreeMap<String, RoadData>,
    pub junctions: BTreeMap<String, Junction>,
}

pub(crate) struct RoadData {
    pub road: Road,
    pub predecessor: Option<RoadLink>,
    pub successor: Option<RoadLink>,
    pub geometry: Vec<Geometry>,
    pub elevation: Vec<Cubic>,
    pub lane_offset: Vec<Cubic>,
    pub sections: Vec<Section>,
}

#[derive(Clone)]
pub(crate) enum RoadLink {
    Road { id: String, contact: ContactPoint },
    Junction(String),
}

pub(crate) struct Section {
    pub s: f64,
    /// Every lane but the centre one, whatever its type.
    pub lanes: BTreeMap<i32, LaneData>,
}

pub(crate) struct LaneData {
    /// `None` for a lane that vehicles do not drive on.
    pub drivable: Option<LaneType>,
    pub surface: SurfaceKind,
    /// Record starts are offsets from the section start.
    pub width: Vec<Cubic>,
    pub predecessors: Vec<i32>,
    pub successors: Vec<i32>,
}

/// The size-checked, DTD-free document tree of an untrusted map.
pub(crate) fn open(xml: &str, limits: ImportLimits) -> Result<Document<'_>, MapError> {
    if xml.len() > limits.max_bytes {
        return Err(MapError::TooLarge {
            what: "byte",
            limit: limits.max_bytes,
        });
    }
    crate::prescan::bound_attributes(xml, limits.max_attributes)?;
    // DTDs, and with them entity expansion, stay disabled.
    let options = ParsingOptions {
        nodes_limit: limits.max_nodes,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(xml, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => MapError::TooLarge {
            what: "XML node",
            limit: limits.max_nodes as usize,
        },
        other => MapError::Xml(other.to_string()),
    })
}

pub(crate) fn parse(xml: &str, limits: ImportLimits) -> Result<ParsedMap, MapError> {
    let document = open(xml, limits)?;
    let root = document.root_element();
    if root.tag_name().name() != "OpenDRIVE" {
        return Err(MapError::NotOpenDrive);
    }
    if document.descendants().any(|n| is(&n, "include")) {
        return Err(unsupported("<include> of external content", "document"));
    }

    let header = header(child(root, "header").ok_or_else(|| invalid("document", "no <header>"))?)?;
    let mut roads = BTreeMap::new();
    let mut turn = 0.0;
    for node in children(root, "road") {
        let data = road(node)?;
        for piece in &data.geometry {
            turn += piece.max_curvature() * piece.length;
        }
        // Checked as roads are read: continuity below integrates them.
        if turn > MAX_MAP_TURN {
            return Err(MapError::TooLarge {
                what: "radian of reference line turn",
                limit: MAX_MAP_TURN as usize,
            });
        }
        check_continuity(&data.geometry, &data.road.id)?;
        let id = data.road.id.clone();
        if roads.insert(id.clone(), data).is_some() {
            return Err(invalid(&format!("road {id}"), "duplicate road id"));
        }
    }
    let mut junctions = BTreeMap::new();
    for node in children(root, "junction") {
        let junction = junction(node)?;
        let id = junction.id.clone();
        if junctions.insert(id.clone(), junction).is_some() {
            return Err(invalid(&format!("junction {id}"), "duplicate junction id"));
        }
    }
    Ok(ParsedMap {
        header,
        roads,
        junctions,
    })
}

fn header(node: Node) -> Result<Header, MapError> {
    let rev_major = integer(node, "revMajor", "header")?;
    if rev_major != 1 {
        return Err(unsupported("major revision other than 1", "header"));
    }
    let offset = child(node, "offset")
        .map(|o| {
            Ok::<_, MapError>(GeoOffset {
                x: number(o, "x", "header offset")?,
                y: number(o, "y", "header offset")?,
                z: number(o, "z", "header offset")?,
                heading: number(o, "hdg", "header offset")?,
            })
        })
        .transpose()?;
    Ok(Header {
        rev_major,
        rev_minor: integer(node, "revMinor", "header")?,
        name: node.attribute("name").unwrap_or_default().to_string(),
        geo_reference: child(node, "geoReference")
            .and_then(|g| g.text())
            .map(|text| text.trim().to_string()),
        offset,
    })
}

fn road(node: Node) -> Result<RoadData, MapError> {
    let id = identifier(node, "road")?;
    let context = format!("road {id}");
    let length = number(node, "length", &context)?;
    if !(length > 0.0 && length <= MAX_ROAD_LENGTH) {
        return Err(invalid(&context, "length out of range"));
    }
    let rule = match node.attribute("rule") {
        None | Some("RHT") => TrafficRule::RightHand,
        Some("LHT") => TrafficRule::LeftHand,
        Some(other) => return Err(invalid(&context, &format!("unknown rule `{other}`"))),
    };
    let junction = match text(node, "junction", &context)? {
        "-1" => None,
        other => Some(other.to_string()),
    };
    refuse_surface_changes(node, &context)?;

    let link = child(node, "link");
    let road_link = |tag| {
        link.and_then(|l| child(l, tag))
            .map(|n| road_link(n, &context))
            .transpose()
    };

    let elevation = match child(node, "elevationProfile") {
        Some(profile) => cubics(profile, "elevation", "s", &context)?,
        None => Vec::new(),
    };
    let lanes = only(node, "lanes", &context)?.ok_or_else(|| invalid(&context, "no <lanes>"))?;

    Ok(RoadData {
        predecessor: road_link("predecessor")?,
        successor: road_link("successor")?,
        geometry: plan_view(node, length, &context)?,
        elevation,
        lane_offset: cubics(lanes, "laneOffset", "s", &context)?,
        sections: sections(lanes, length, &context)?,
        road: Road {
            name: node.attribute("name").unwrap_or_default().to_string(),
            id,
            length,
            junction,
            rule,
        },
    })
}

/// Lateral profiles and road surfaces tilt or displace the lanes. They are not
/// implemented, so only records that have no effect are accepted.
fn refuse_surface_changes(road: Node, context: &str) -> Result<(), MapError> {
    if let Some(profile) = child(road, "lateralProfile") {
        for record in profile.children().filter(Node::is_element) {
            if !["superelevation", "crossfall", "shape"].contains(&record.tag_name().name()) {
                continue;
            }
            for name in ["a", "b", "c", "d"] {
                if number(record, name, context)? != 0.0 {
                    return Err(unsupported(
                        "non-zero superelevation, crossfall or shape",
                        context,
                    ));
                }
            }
        }
    }
    if child(road, "surface").is_some_and(|s| child(s, "CRG").is_some()) {
        return Err(unsupported("CRG road surface", context));
    }
    Ok(())
}

fn road_link(node: Node, context: &str) -> Result<RoadLink, MapError> {
    if node.has_attribute("elementS") || node.has_attribute("elementDir") {
        return Err(unsupported("link to a point along a road", context));
    }
    let id = text(node, "elementId", context)?.to_string();
    match text(node, "elementType", context)? {
        "road" => Ok(RoadLink::Road {
            contact: contact_point(node, context)?,
            id,
        }),
        "junction" => Ok(RoadLink::Junction(id)),
        _ => Err(invalid(context, "unknown elementType")),
    }
}

fn contact_point(node: Node, context: &str) -> Result<ContactPoint, MapError> {
    match text(node, "contactPoint", context)? {
        "start" => Ok(ContactPoint::Start),
        "end" => Ok(ContactPoint::End),
        _ => Err(invalid(context, "contactPoint must be `start` or `end`")),
    }
}

fn plan_view(road: Node, length: f64, context: &str) -> Result<Vec<Geometry>, MapError> {
    let plan = only(road, "planView", context)?.ok_or_else(|| invalid(context, "no <planView>"))?;
    let mut geometry: Vec<Geometry> = Vec::new();
    let mut covered = 0.0;
    for node in children(plan, "geometry") {
        let piece = piece(node, context)?;
        if (piece.s - covered).abs() > S_TOLERANCE {
            return Err(invalid(context, "geometry leaves a gap or overlaps in s"));
        }
        covered = piece.s + piece.length;
        geometry.push(piece);
    }
    if geometry.is_empty() || (covered - length).abs() > S_TOLERANCE {
        return Err(invalid(context, "geometry does not cover the road length"));
    }
    Ok(geometry)
}

/// The reference line may not jump or kink between its elements.
fn check_continuity(geometry: &[Geometry], road: &str) -> Result<(), MapError> {
    for pair in geometry.windows(2) {
        let (end, next) = (pair[0].at(pair[0].length), &pair[1]);
        let gap = (end.x - next.x).hypot(end.y - next.y);
        let kink = (end.heading - next.heading + PI).rem_euclid(TAU) - PI;
        if gap > POSITION_TOLERANCE || kink.abs() > HEADING_TOLERANCE {
            return Err(invalid(
                &format!("road {road}"),
                &format!("reference line is discontinuous at s = {}", next.s),
            ));
        }
    }
    Ok(())
}

fn piece(node: Node, context: &str) -> Result<Geometry, MapError> {
    let mut shape = None;
    for kind in node.children().filter(Node::is_element) {
        shape = Some(match kind.tag_name().name() {
            "line" => Shape::Line,
            "arc" => Shape::Arc {
                curvature: number(kind, "curvature", context)?,
            },
            "spiral" => Shape::Spiral {
                start: number(kind, "curvStart", context)?,
                end: number(kind, "curvEnd", context)?,
            },
            "poly3" => return Err(unsupported("poly3 geometry", context)),
            "paramPoly3" => return Err(unsupported("paramPoly3 geometry", context)),
            _ => continue,
        });
        break;
    }
    let piece = Geometry {
        s: number(node, "s", context)?,
        x: number(node, "x", context)?,
        y: number(node, "y", context)?,
        heading: number(node, "hdg", context)?,
        length: number(node, "length", context)?,
        shape: shape.ok_or_else(|| invalid(context, "geometry without a shape"))?,
    };
    if !(piece.length > 0.0 && piece.length <= MAX_ROAD_LENGTH) {
        return Err(invalid(context, "geometry length out of range"));
    }
    if piece.max_curvature() * piece.length > MAX_TURN {
        return Err(invalid(context, "geometry turns implausibly far"));
    }
    Ok(piece)
}

/// Reads `<tag {start} a b c d>` children, which must be ordered by start.
fn cubics(parent: Node, tag: &str, start: &str, context: &str) -> Result<Vec<Cubic>, MapError> {
    let mut records: Vec<Cubic> = Vec::new();
    for node in children(parent, tag) {
        let record = Cubic {
            s: number(node, start, context)?,
            a: number(node, "a", context)?,
            b: number(node, "b", context)?,
            c: number(node, "c", context)?,
            d: number(node, "d", context)?,
        };
        if records.last().is_some_and(|last| record.s < last.s) {
            return Err(invalid(context, &format!("<{tag}> records out of order")));
        }
        records.push(record);
    }
    Ok(records)
}

fn sections(lanes: Node, length: f64, context: &str) -> Result<Vec<Section>, MapError> {
    let mut sections: Vec<Section> = Vec::new();
    for node in children(lanes, "laneSection") {
        if node.attribute("singleSide") == Some("true") {
            return Err(unsupported("single-sided lane section", context));
        }
        let s = number(node, "s", context)?;
        let ordered = match sections.last() {
            Some(previous) => s > previous.s && s < length,
            None => s == 0.0,
        };
        if !ordered {
            return Err(invalid(
                context,
                "lane sections must start at 0 and increase within the road",
            ));
        }
        only(node, "center", context)?;
        let mut found = BTreeMap::new();
        for (side, sign) in [("left", 1), ("right", -1)] {
            side_lanes(node, side, sign, &mut found, context)?;
        }
        sections.push(Section { s, lanes: found });
    }
    if sections.is_empty() {
        return Err(invalid(context, "no lane section"));
    }
    Ok(sections)
}

/// Lane ids must run 1, 2, .. (left) or -1, -2, .. (right) outwards without gaps,
/// because each lane is placed by the widths of those inside it.
fn side_lanes(
    section: Node,
    side: &str,
    sign: i32,
    found: &mut BTreeMap<i32, LaneData>,
    context: &str,
) -> Result<(), MapError> {
    let Some(side) = only(section, side, context)? else {
        return Ok(());
    };
    let mut ids = Vec::new();
    for node in children(side, "lane") {
        if ids.len() == MAX_LANES_PER_SIDE {
            return Err(MapError::TooLarge {
                what: "lanes per side",
                limit: MAX_LANES_PER_SIDE,
            });
        }
        let id: i32 = integer(node, "id", context)?;
        let context = format!("{context} lane {id}");
        ids.push(id);
        found.insert(id, lane(node, &context)?);
    }
    ids.sort_unstable_by_key(|id| id.unsigned_abs());
    let contiguous = ids.iter().zip(1..).all(|(&id, n)| id == sign * n);
    if !contiguous {
        return Err(invalid(
            context,
            "lane ids are not contiguous from the centre",
        ));
    }
    Ok(())
}

fn lane(node: Node, context: &str) -> Result<LaneData, MapError> {
    let kind = text(node, "type", context)?;
    let drivable = LaneType::from_attribute(kind);
    if !matches!(node.attribute("direction"), None | Some("standard")) {
        return Err(unsupported("non-standard lane direction", context));
    }
    let width = cubics(node, "width", "sOffset", context)?;
    match width.first() {
        Some(first) if first.s == 0.0 => {}
        Some(_) => return Err(invalid(context, "first width record must start at 0")),
        None if child(node, "border").is_some() => {
            return Err(unsupported("lane defined by <border>", context));
        }
        None => return Err(invalid(context, "lane without width")),
    }
    if drivable.is_some() {
        for height in children(node, "height") {
            if number(height, "inner", context)? != 0.0 || number(height, "outer", context)? != 0.0
            {
                return Err(unsupported("raised driving lane", context));
            }
        }
    }
    let link = child(node, "link");
    let linked = |tag| {
        link.into_iter()
            .flat_map(|l| children(l, tag))
            .map(|n| integer(n, "id", context))
            .collect::<Result<Vec<i32>, _>>()
    };
    let surface = match kind {
        _ if drivable.is_some() => SurfaceKind::Driving,
        "shoulder" | "stop" | "border" => SurfaceKind::Shoulder,
        "sidewalk" | "walking" => SurfaceKind::Sidewalk,
        "biking" => SurfaceKind::Biking,
        "parking" => SurfaceKind::Parking,
        "median" => SurfaceKind::Median,
        _ => SurfaceKind::Other,
    };
    Ok(LaneData {
        drivable,
        surface,
        width,
        predecessors: linked("predecessor")?,
        successors: linked("successor")?,
    })
}

fn junction(node: Node) -> Result<Junction, MapError> {
    let id = identifier(node, "junction")?;
    let context = format!("junction {id}");
    if !matches!(node.attribute("type"), None | Some("default")) {
        return Err(unsupported("direct or virtual junction", &context));
    }
    let connections = children(node, "connection")
        .map(|c| {
            Ok(Connection {
                id: text(c, "id", &context)?.to_string(),
                incoming_road: text(c, "incomingRoad", &context)?.to_string(),
                connecting_road: text(c, "connectingRoad", &context)?.to_string(),
                contact_point: contact_point(c, &context)?,
                lane_links: children(c, "laneLink")
                    .map(|l| Ok((integer(l, "from", &context)?, integer(l, "to", &context)?)))
                    .collect::<Result<_, MapError>>()?,
            })
        })
        .collect::<Result<_, MapError>>()?;
    Ok(Junction {
        name: node.attribute("name").unwrap_or_default().to_string(),
        id,
        connections,
    })
}

// Elements are matched by local name: some exporters declare a namespace.
pub(crate) fn is(node: &Node, tag: &str) -> bool {
    node.is_element() && node.tag_name().name() == tag
}

pub(crate) fn children<'a, 'input>(
    node: Node<'a, 'input>,
    tag: &str,
) -> impl Iterator<Item = Node<'a, 'input>> {
    node.children().filter(move |n| is(n, tag))
}

pub(crate) fn child<'a, 'input>(node: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|n| is(n, tag))
}

/// The single `tag` child, if any. Reading just the first of several would drop
/// the others without a word.
fn only<'a, 'input>(
    node: Node<'a, 'input>,
    tag: &str,
    context: &str,
) -> Result<Option<Node<'a, 'input>>, MapError> {
    let mut found = node.children().filter(|n| is(n, tag));
    let first = found.next();
    match found.next() {
        Some(_) => Err(invalid(context, &format!("more than one <{tag}>"))),
        None => Ok(first),
    }
}

pub(crate) fn text<'a>(node: Node<'a, '_>, name: &str, context: &str) -> Result<&'a str, MapError> {
    node.attribute(name).ok_or_else(|| {
        let element = node.tag_name().name();
        invalid(context, &format!("<{element}> lacks `{name}`"))
    })
}

pub(crate) fn identifier(node: Node, context: &str) -> Result<String, MapError> {
    let id = text(node, "id", context)?;
    if id.len() > MAX_ID_BYTES {
        return Err(invalid(context, "id is too long"));
    }
    Ok(id.to_string())
}

pub(crate) fn number(node: Node, name: &str, context: &str) -> Result<f64, MapError> {
    let raw = text(node, name, context)?;
    raw.trim()
        .parse()
        .ok()
        .filter(|value: &f64| value.is_finite() && value.abs() <= MAX_NUMBER)
        .ok_or_else(|| invalid(context, &format!("`{name}` is not a usable number")))
}

pub(crate) fn integer<T: std::str::FromStr>(
    node: Node,
    name: &str,
    context: &str,
) -> Result<T, MapError> {
    text(node, name, context)?
        .trim()
        .parse()
        .map_err(|_| invalid(context, &format!("`{name}` is not a valid integer")))
}

pub(crate) fn invalid(context: &str, reason: &str) -> MapError {
    MapError::Invalid {
        context: context.to_string(),
        reason: reason.to_string(),
    }
}

fn unsupported(feature: &'static str, context: &str) -> MapError {
    MapError::Unsupported {
        feature,
        context: context.to_string(),
    }
}
