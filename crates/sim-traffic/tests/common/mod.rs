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
