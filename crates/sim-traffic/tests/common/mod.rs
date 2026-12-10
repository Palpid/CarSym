#![allow(dead_code)]

use sim_map::LaneGraph;

/// The included circuit map.
pub fn circuit() -> LaneGraph {
    let included = sim_assets::included(&sim_assets::PackageLimits::default()).unwrap();
    included.into_iter().next().unwrap().into_graph()
}

/// `roads` unconnected straight roads of `length` metres, 30 m apart, each with
/// one driving lane per side. Road `n` (1-based) lies along +X at `y = 30 (n - 1)`.
pub fn straight_roads(roads: usize, length: f64) -> LaneGraph {
    let mut xml = String::from(
        "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"test\"/>",
    );
    for n in 1..=roads {
        let y = 30.0 * (n - 1) as f64;
        xml.push_str(&format!(
            "<road id=\"{n}\" length=\"{length}\" junction=\"-1\"><planView>\
             <geometry s=\"0\" x=\"0\" y=\"{y}\" hdg=\"0\" length=\"{length}\"><line/></geometry>\
             </planView><lanes><laneSection s=\"0\">\
             <left><lane id=\"1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></left>\
             <center><lane id=\"0\" type=\"none\"/></center>\
             <right><lane id=\"-1\" type=\"driving\"><width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></right>\
             </laneSection></lanes></road>"
        ));
    }
    xml.push_str("</OpenDRIVE>");
    LaneGraph::from_xodr(&xml).unwrap()
}

/// A four-way crossing at the origin with a single junction `100`: four
/// incoming roads of 100 m (1 from the west, 2 from the east, 3 from the south,
/// 4 from the north), four outgoing ones (5 to the east, 6 to the west, 7 to the
/// north, 8 to the south) and one 20 m straight connecting road per incoming
/// one (9 to 12). Each road has a single driving lane `-1`.
pub fn crossing() -> LaneGraph {
    crossings(1)
}

/// `count` separate copies of [`crossing`], 400 m apart along +X: copy `c` has
/// the roads `100 c + n` and the junction `100 + c`.
pub fn crossings(count: u32) -> LaneGraph {
    use std::f64::consts::{FRAC_PI_2, PI};
    fn road(id: u32, x: f64, y: f64, hdg: f64, link: &str, junction: Option<u32>) -> String {
        let (length, lane_link, junction) = match junction {
            Some(j) => (
                20.0,
                "<link><predecessor id=\"-1\"/><successor id=\"-1\"/></link>",
                j.to_string(),
            ),
            None => (100.0, "", "-1".to_string()),
        };
        format!(
            "<road id=\"{id}\" length=\"{length}\" junction=\"{junction}\"><link>{link}</link>\
             <planView><geometry s=\"0\" x=\"{x}\" y=\"{y}\" hdg=\"{hdg}\" length=\"{length}\"><line/></geometry></planView>\
             <lanes><laneSection s=\"0\"><center><lane id=\"0\" type=\"none\"/></center>\
             <right><lane id=\"-1\" type=\"driving\">{lane_link}\
             <width sOffset=\"0\" a=\"3.5\" b=\"0\" c=\"0\" d=\"0\"/></lane></right></laneSection></lanes></road>"
        )
    }
    let mut xml = String::from(
        "<?xml version=\"1.0\"?><OpenDRIVE><header revMajor=\"1\" revMinor=\"6\" name=\"crossing\"/>",
    );
    for c in 0..count {
        let (ox, base, j) = (400.0 * f64::from(c), 100 * c, 100 + c);
        let into = format!("<successor elementType=\"junction\" elementId=\"{j}\"/>");
        let from = format!("<predecessor elementType=\"junction\" elementId=\"{j}\"/>");
        let through = |a: u32, b: u32| {
            format!(
                "<predecessor elementType=\"road\" elementId=\"{}\" contactPoint=\"end\"/>\
                 <successor elementType=\"road\" elementId=\"{}\" contactPoint=\"start\"/>",
                base + a,
                base + b
            )
        };
        for (id, x, y, hdg) in [
            (1, -110.0, 0.0, 0.0),
            (2, 110.0, 0.0, PI),
            (3, 0.0, -110.0, FRAC_PI_2),
            (4, 0.0, 110.0, -FRAC_PI_2),
        ] {
            xml.push_str(&road(base + id, ox + x, y, hdg, &into, None));
        }
        for (id, x, y, hdg) in [
            (5, 10.0, 0.0, 0.0),
            (6, -10.0, 0.0, PI),
            (7, 0.0, 10.0, FRAC_PI_2),
            (8, 0.0, -10.0, -FRAC_PI_2),
        ] {
            xml.push_str(&road(base + id, ox + x, y, hdg, &from, None));
        }
        for (id, x, y, hdg, a, b) in [
            (9, -10.0, 0.0, 0.0, 1, 5),
            (10, 10.0, 0.0, PI, 2, 6),
            (11, 0.0, -10.0, FRAC_PI_2, 3, 7),
            (12, 0.0, 10.0, -FRAC_PI_2, 4, 8),
        ] {
            xml.push_str(&road(base + id, ox + x, y, hdg, &through(a, b), Some(j)));
        }
        xml.push_str(&format!("<junction id=\"{j}\" name=\"crossing {c}\">"));
        for (n, (incoming, connecting)) in
            [(1, 9), (2, 10), (3, 11), (4, 12)].into_iter().enumerate()
        {
            xml.push_str(&format!(
                "<connection id=\"{n}\" incomingRoad=\"{}\" connectingRoad=\"{}\" contactPoint=\"start\">\
                 <laneLink from=\"-1\" to=\"-1\"/></connection>",
                base + incoming,
                base + connecting
            ));
        }
        xml.push_str("</junction>");
    }
    xml.push_str("</OpenDRIVE>");
    LaneGraph::from_xodr(&xml).unwrap()
}
