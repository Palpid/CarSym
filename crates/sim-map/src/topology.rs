//! Turns road, lane and junction links into directed edges between drivable lanes.
//!
//! Links say which lane ends touch. The driving direction of each lane then
//! decides which of the two is the successor.

use std::collections::BTreeSet;

use crate::parse::{ParsedMap, RoadData, RoadLink};
use crate::{Connection, ContactPoint, DrivingDirection, LaneId, LaneType, MapError, TrafficRule};

/// In right-hand traffic the lanes right of the reference line (negative ids)
/// run along `s`; left-hand traffic mirrors that.
pub(crate) fn direction(rule: TrafficRule, lane: i32) -> DrivingDirection {
    if (lane < 0) == (rule == TrafficRule::RightHand) {
        DrivingDirection::Forward
    } else {
        DrivingDirection::Backward
    }
}

/// One end of one lane section's lane.
#[derive(Clone, Copy)]
struct LaneEnd<'a> {
    road: &'a RoadData,
    section: usize,
    lane: i32,
    end: ContactPoint,
}

impl LaneEnd<'_> {
    fn id(self) -> LaneId {
        LaneId::new(self.road.road.id.clone(), self.section as u32, self.lane)
    }

    fn exists(self) -> bool {
        self.road.sections[self.section]
            .lanes
            .contains_key(&self.lane)
    }

    fn lane_type(self) -> Option<LaneType> {
        self.road.sections[self.section]
            .lanes
            .get(&self.lane)
            .and_then(|l| l.drivable)
    }

    /// Whether traffic can leave and can enter the lane through this end.
    fn flow(self) -> (bool, bool) {
        if self.lane_type() == Some(LaneType::Bidirectional) {
            return (true, true);
        }
        let forward = direction(self.road.road.rule, self.lane) == DrivingDirection::Forward;
        let exit = forward == (self.end == ContactPoint::End);
        (exit, !exit)
    }
}

type Edges = BTreeSet<(LaneId, LaneId)>;

/// All `(from, to)` pairs of the map.
pub(crate) fn edges(map: &ParsedMap) -> Result<Edges, MapError> {
    let mut edges = Edges::new();
    for road in map.roads.values() {
        check_road_references(map, road)?;
        lane_links(map, road, &mut edges)?;
    }
    for junction in map.junctions.values() {
        for connection in &junction.connections {
            junction_links(map, &junction.id, connection, &mut edges)?;
        }
    }
    Ok(edges)
}

fn check_road_references(map: &ParsedMap, road: &RoadData) -> Result<(), MapError> {
    let context = || format!("road {}", road.road.id);
    if let Some(junction) = &road.road.junction
        && !map.junctions.contains_key(junction)
    {
        return Err(dangling(context(), format!("junction {junction}")));
    }
    for link in [&road.predecessor, &road.successor].into_iter().flatten() {
        match link {
            RoadLink::Road { id, .. } if !map.roads.contains_key(id) => {
                return Err(dangling(context(), format!("road {id}")));
            }
            RoadLink::Junction(id) if !map.junctions.contains_key(id) => {
                return Err(dangling(context(), format!("junction {id}")));
            }
            _ => {}
        }
    }
    Ok(())
}

/// `<lane><link>`: predecessor and successor are meant along `s`, not along the
/// direction of travel.
fn lane_links(map: &ParsedMap, road: &RoadData, edges: &mut Edges) -> Result<(), MapError> {
    for (index, section) in road.sections.iter().enumerate() {
        // Links of other lane types can never produce an edge.
        for (&lane, data) in section.lanes.iter().filter(|(_, l)| l.drivable.is_some()) {
            let here = |end| LaneEnd {
                road,
                section: index,
                lane,
                end,
            };
            for (end, targets) in [
                (ContactPoint::Start, &data.predecessors),
                (ContactPoint::End, &data.successors),
            ] {
                for &target in targets {
                    if let Some(other) = neighbour(map, here(end), target)? {
                        connect(here(end), other, edges)?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// The lane end that a lane link at `from` points to, or `None` where the road
/// runs into a junction, whose connections are authoritative.
fn neighbour<'a>(
    map: &'a ParsedMap,
    from: LaneEnd<'a>,
    lane: i32,
) -> Result<Option<LaneEnd<'a>>, MapError> {
    let road = from.road;
    let (inner, outer) = match from.end {
        ContactPoint::Start => (from.section.checked_sub(1), &road.predecessor),
        ContactPoint::End => (
            Some(from.section + 1).filter(|&s| s < road.sections.len()),
            &road.successor,
        ),
    };
    let other = if let Some(section) = inner {
        let end = match from.end {
            ContactPoint::Start => ContactPoint::End,
            ContactPoint::End => ContactPoint::Start,
        };
        LaneEnd {
            road,
            section,
            lane,
            end,
        }
    } else {
        match outer {
            Some(RoadLink::Road { id, contact }) => end_of(&map.roads[id], *contact, lane),
            Some(RoadLink::Junction(_)) => return Ok(None),
            None => {
                return Err(dangling(
                    format!("lane {}", from.id()),
                    "a linked road".to_string(),
                ));
            }
        }
    };
    if !other.exists() {
        return Err(dangling(
            format!("lane {}", from.id()),
            format!("lane {}", other.id()),
        ));
    }
    Ok(Some(other))
}

fn end_of(road: &RoadData, end: ContactPoint, lane: i32) -> LaneEnd<'_> {
    let section = match end {
        ContactPoint::Start => 0,
        ContactPoint::End => road.sections.len() - 1,
    };
    LaneEnd {
        road,
        section,
        lane,
        end,
    }
}

fn junction_links(
    map: &ParsedMap,
    junction: &str,
    connection: &Connection,
    edges: &mut Edges,
) -> Result<(), MapError> {
    let context = || format!("junction {junction} connection {}", connection.id);
    let road = |id: &String| {
        map.roads
            .get(id)
            .ok_or_else(|| dangling(context(), format!("road {id}")))
    };
    let incoming = road(&connection.incoming_road)?;
    let connecting = road(&connection.connecting_road)?;
    let incoming_end =
        incoming_end(junction, connection, incoming, connecting).ok_or_else(|| {
            MapError::Invalid {
                context: context(),
                reason: "cannot tell which end of the incoming road enters the junction"
                    .to_string(),
            }
        })?;
    for &(from, to) in &connection.lane_links {
        let from = end_of(incoming, incoming_end, from);
        let to = end_of(connecting, connection.contact_point, to);
        if let Some(missing) = [from, to].into_iter().find(|l| !l.exists()) {
            return Err(dangling(context(), format!("lane {}", missing.id())));
        }
        connect(from, to, edges)?;
    }
    Ok(())
}

/// The connecting road's own link names the end it touches. Without one, the
/// incoming road must reference the junction at exactly one end.
fn incoming_end(
    junction: &str,
    connection: &Connection,
    incoming: &RoadData,
    connecting: &RoadData,
) -> Option<ContactPoint> {
    let back = match connection.contact_point {
        ContactPoint::Start => &connecting.predecessor,
        ContactPoint::End => &connecting.successor,
    };
    if let Some(RoadLink::Road { id, contact }) = back
        && *id == connection.incoming_road
    {
        return Some(*contact);
    }
    let enters =
        |link: &Option<RoadLink>| matches!(link, Some(RoadLink::Junction(id)) if id == junction);
    match (enters(&incoming.predecessor), enters(&incoming.successor)) {
        (true, false) => Some(ContactPoint::Start),
        (false, true) => Some(ContactPoint::End),
        _ => None,
    }
}

/// Adds the edges between two touching ends; links to lanes that are not
/// drivable are outside the graph.
fn connect(a: LaneEnd, b: LaneEnd, edges: &mut Edges) -> Result<(), MapError> {
    if a.lane_type().is_none() || b.lane_type().is_none() {
        return Ok(());
    }
    let ((a_exit, a_entry), (b_exit, b_entry)) = (a.flow(), b.flow());
    let (ab, ba) = (a_exit && b_entry, b_exit && a_entry);
    if ab {
        edges.insert((a.id(), b.id()));
    }
    if ba {
        edges.insert((b.id(), a.id()));
    }
    if !(ab || ba) {
        return Err(MapError::Invalid {
            context: format!("lane {}", a.id()),
            reason: format!("linked head-on with lane {}", b.id()),
        });
    }
    Ok(())
}

fn dangling(context: String, target: String) -> MapError {
    MapError::DanglingReference { context, target }
}
