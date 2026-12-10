//! OpenDRIVE 1.6 writer. Numbers are rounded to a fixed grid and every
//! collection is in id order, so the same network is always the same bytes.

use std::fmt::Write;

use crate::network::{Contact, End, Network, Piece, Road, RoadKind, pieces_length};

fn r6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}

fn r9(v: f64) -> f64 {
    (v * 1e9).round() / 1e9 + 0.0
}

fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars().filter(|c| !c.is_control()).take(64) {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

fn contact(end: End) -> &'static str {
    match end {
        End::Start => "start",
        End::End => "end",
    }
}

/// Length of a road as written: the sum of its rounded pieces.
pub fn written_length(pieces: &[Piece]) -> f64 {
    r6(pieces.iter().map(|p| r6(p.length)).sum())
}

fn plan_view(out: &mut String, pieces: &[Piece]) {
    out.push_str("    <planView>\n");
    let mut s = 0.0;
    for p in pieces {
        let length = r6(p.length);
        let shape = if p.curvature == 0.0 {
            "<line/>".to_string()
        } else {
            format!("<arc curvature=\"{:.12}\"/>", p.curvature)
        };
        let _ = writeln!(
            out,
            "      <geometry s=\"{}\" x=\"{}\" y=\"{}\" hdg=\"{}\" length=\"{}\">{}</geometry>",
            r6(s),
            r6(p.x),
            r6(p.y),
            r9(p.heading),
            length,
            shape
        );
        s += length;
    }
    out.push_str("    </planView>\n");
}

fn lane(out: &mut String, id: i32, width: f64, link: Option<(i32, i32)>) {
    let _ = write!(
        out,
        "          <lane id=\"{id}\" type=\"driving\" level=\"false\">"
    );
    if let Some((from, to)) = link {
        let _ = write!(
            out,
            "<link><predecessor id=\"{from}\"/><successor id=\"{to}\"/></link>"
        );
    }
    let _ = writeln!(
        out,
        "<width sOffset=\"0\" a=\"{width}\" b=\"0\" c=\"0\" d=\"0\"/></lane>"
    );
}

fn link_element(tag: &str, junction: Option<u32>) -> String {
    junction.map_or_else(String::new, |j| {
        format!("<{tag} elementType=\"junction\" elementId=\"{j}\"/>")
    })
}

fn road_link(tag: &str, c: &Contact) -> String {
    format!(
        "<{tag} elementType=\"road\" elementId=\"{}\" contactPoint=\"{}\"/>",
        c.road,
        contact(c.end)
    )
}

fn write_road(out: &mut String, road: &Road) {
    let length = written_length(&road.pieces);
    let (junction, links) = match &road.kind {
        RoadKind::Street { start, end, .. } => (
            "-1".to_string(),
            format!(
                "{}{}",
                link_element("predecessor", *start),
                link_element("successor", *end)
            ),
        ),
        RoadKind::Connector {
            junction, from, to, ..
        } => (
            junction.to_string(),
            format!(
                "{}{}",
                road_link("predecessor", from),
                road_link("successor", to)
            ),
        ),
    };
    let _ = writeln!(
        out,
        "  <road name=\"{}\" length=\"{length}\" id=\"{}\" junction=\"{junction}\">",
        escape(&road.name),
        road.id
    );
    if !links.is_empty() {
        let _ = writeln!(out, "    <link>{links}</link>");
    }
    plan_view(out, &road.pieces);
    out.push_str("    <lanes>\n");
    match &road.kind {
        RoadKind::Street { layout, .. } => {
            let offset = layout.offset();
            if offset != 0.0 {
                let _ = writeln!(
                    out,
                    "      <laneOffset s=\"0\" a=\"{}\" b=\"0\" c=\"0\" d=\"0\"/>",
                    r6(offset)
                );
            }
            out.push_str("      <laneSection s=\"0\">\n");
            if layout.left > 0 {
                out.push_str("        <left>\n");
                for k in 1..=i32::from(layout.left) {
                    lane(out, k, layout.width, None);
                }
                out.push_str("        </left>\n");
            }
            out.push_str(
                "        <center><lane id=\"0\" type=\"none\" level=\"false\"/></center>\n",
            );
            if layout.right > 0 {
                out.push_str("        <right>\n");
                for k in 1..=i32::from(layout.right) {
                    lane(out, -k, layout.width, None);
                }
                out.push_str("        </right>\n");
            }
        }
        RoadKind::Connector {
            width, from, to, ..
        } => {
            // The lane is centred on the reference line.
            let _ = writeln!(
                out,
                "      <laneOffset s=\"0\" a=\"{}\" b=\"0\" c=\"0\" d=\"0\"/>",
                r6(width / 2.0)
            );
            out.push_str("      <laneSection s=\"0\">\n");
            out.push_str(
                "        <center><lane id=\"0\" type=\"none\" level=\"false\"/></center>\n",
            );
            out.push_str("        <right>\n");
            lane(out, -1, *width, Some((from.lane, to.lane)));
            out.push_str("        </right>\n");
        }
    }
    out.push_str("      </laneSection>\n    </lanes>\n  </road>\n");
}

/// The whole map. `source` goes into a comment, for provenance.
pub fn write(network: &Network, name: &str, source: &str) -> String {
    let (lat0, lon0) = network.projection.origin();
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        out,
        "<!-- Generated by osm2xodr. Source: {} -->",
        source.replace("--", "- -").replace('\n', " ")
    );
    let _ = writeln!(
        out,
        "<!-- Frame: local tangent plane at lat {lat0:.5} lon {lon0:.5} (WGS84); X east, Y north, Z up, metres; right-handed. -->"
    );
    out.push_str("<!-- Elevation: flat, z = 0 everywhere; no elevationProfile is written. -->\n");
    out.push_str("<OpenDRIVE>\n");
    let _ = writeln!(
        out,
        "  <header revMajor=\"1\" revMinor=\"6\" name=\"{}\" version=\"1\" vendor=\"osm2xodr\">",
        escape(name)
    );
    let _ = writeln!(
        out,
        "    <geoReference><![CDATA[+proj=aeqd +lat_0={lat0:.5} +lon_0={lon0:.5} +x_0=0 +y_0=0 +datum=WGS84 +units=m +no_defs]]></geoReference>"
    );
    out.push_str("  </header>\n");
    for road in &network.roads {
        write_road(&mut out, road);
    }
    for junction in &network.junctions {
        let _ = writeln!(
            out,
            "  <junction name=\"j{}\" id=\"{}\">",
            junction.id, junction.id
        );
        for (n, c) in junction.connections.iter().enumerate() {
            let _ = writeln!(
                out,
                "    <connection id=\"{n}\" incomingRoad=\"{}\" connectingRoad=\"{}\" contactPoint=\"start\"><laneLink from=\"{}\" to=\"-1\"/></connection>",
                c.incoming, c.connecting, c.from_lane
            );
        }
        out.push_str("  </junction>\n");
    }
    out.push_str("</OpenDRIVE>\n");
    out
}

/// Total length of all pieces, for reports.
pub fn total_length(network: &Network) -> f64 {
    network.roads.iter().map(|r| pieces_length(&r.pieces)).sum()
}
