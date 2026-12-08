mod common;

use common::*;
use sim_map::{ContactPoint, LaneGraph, LaneId};

fn successors(map: &LaneGraph, id: &LaneId) -> Vec<String> {
    let found = map.successors(id).unwrap();
    found.iter().map(ToString::to_string).collect()
}

/// Every edge, with its reverse present in `predecessors`.
fn edges(map: &LaneGraph) -> Vec<(String, String)> {
    let mut edges = Vec::new();
    for from in map.lanes() {
        for to in map.successors(&from.id).unwrap() {
            assert!(map.predecessors(to).unwrap().contains(&from.id));
            edges.push((from.id.to_string(), to.to_string()));
        }
    }
    let reverse: usize = map
        .lanes()
        .map(|l| map.predecessors(&l.id).unwrap().len())
        .sum();
    assert_eq!(reverse, edges.len());
    edges
}

/// Each edge must be geometrically continuous in position and heading.
fn assert_continuous(map: &LaneGraph) {
    for from in map.lanes() {
        let end = *map.centerline(&from.id, 1.0).unwrap().last().unwrap();
        for to in map.successors(&from.id).unwrap() {
            let start = map.centerline(to, 1.0).unwrap()[0];
            let pose = start.pose;
            assert_sample(end, [pose.x, pose.y, pose.z, pose.yaw, start.width]);
        }
    }
}

#[test]
fn links_across_sections_and_roads_follow_driving_direction() {
    let map = load(LINK);
    let pairs = [
        ("10/0/-1", "10/1/-1"),
        ("10/1/-1", "20/0/1"),
        ("10/1/1", "10/0/1"),
        ("20/0/-1", "10/1/1"),
    ];
    let expected: Vec<_> = pairs
        .iter()
        .map(|&(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(edges(&map), expected);
    assert_continuous(&map);
}

#[test]
fn junction_connections_become_edges() {
    let map = load(JUNCTION);
    assert_eq!(successors(&map, &lane("1", 0, -1)), ["4/0/-1", "5/0/-1"]);
    assert_eq!(successors(&map, &lane("4", 0, -1)), ["2/0/-1"]);
    assert_eq!(successors(&map, &lane("5", 0, -1)), ["3/0/-1"]);
    assert_eq!(successors(&map, &lane("2", 0, 1)), ["6/0/1"]);
    assert_eq!(successors(&map, &lane("6", 0, 1)), ["1/0/1"]);
    assert_eq!(edges(&map).len(), 6);
    assert_continuous(&map);

    assert_eq!(map.road("4").unwrap().junction.as_deref(), Some("100"));
    let junction = map.junctions().next().unwrap();
    assert_eq!(
        (junction.id.as_str(), junction.name.as_str()),
        ("100", "tee")
    );
    assert_eq!(junction.connections.len(), 3);
    assert_eq!(junction.connections[2].contact_point, ContactPoint::End);
    assert_eq!(junction.connections[2].lane_links, [(1, 1)]);
}

#[test]
fn import_is_repeatable() {
    assert_eq!(edges(&load(JUNCTION)), edges(&load(JUNCTION)));
}

#[test]
fn junction_lane_links_alone_connect_the_incoming_road() {
    // Strip everything on the connecting roads that points back to the incoming
    // road, leaving the junction's own laneLink (and, for roads 4 and 5, the
    // incoming road's junction link) as the only evidence.
    let back_link = r#"<predecessor elementType="road" elementId="1" contactPoint="end"/>"#;
    let xml = JUNCTION
        .replace(r#"<predecessor id="-1"/>"#, "")
        .replace(r#"<successor id="1"/>"#, "")
        .replacen(back_link, "", 2);
    assert_eq!(edges(&load(&xml)), edges(&load(JUNCTION)));
}
