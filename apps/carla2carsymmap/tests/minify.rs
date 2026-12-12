//! The minifier is deterministic and does not change what the importer reads.

mod common;

use carla2carsymmap::minify;
use common::{HILL, equivalent, roadrunner_style, shape, town05_path};

#[test]
fn whitespace_and_comments_go_and_the_map_is_the_same() {
    let min = minify(HILL, None).unwrap();
    assert!(min.len() < HILL.len());
    assert!(!min.contains('\n') && !min.contains("<!--"));
    equivalent(&shape(HILL).unwrap(), &shape(&min).unwrap()).unwrap();
    // Minifying twice changes nothing.
    assert_eq!(minify(&min, None).unwrap(), min);
}

#[test]
fn rounded_numbers_import_to_an_equivalent_lane_graph() {
    let long = roadrunner_style(HILL);
    assert!(long.contains("e0"), "the fixture must use exponent numbers");
    let rounded = minify(&long, Some(10)).unwrap();
    assert!(rounded.len() < long.len());
    equivalent(&shape(&long).unwrap(), &shape(&rounded).unwrap()).unwrap();
}

#[test]
fn rounding_prints_short_numbers_and_leaves_text_and_integers_alone() {
    let xml = r#"<a id="1.50" name="2.0" junction="-1" s="1.2345678e+1" t="-0.0000001" d="1e-3" n="12" k="3.0"/>"#;
    let min = minify(xml, Some(4)).unwrap();
    assert!(
        min.ends_with(r#"<a id="1.50" name="2.0" junction="-1" s="12.35" t="-0.0000001" d="0.001" n="12" k="3"/>"#),
        "{min}"
    );
}

#[test]
fn text_is_escaped_and_blank_text_dropped() {
    let xml = "<?xml version=\"1.0\"?>\n<r a=\"x &amp; &quot;y&quot;\">\n  <g><![CDATA[+proj=tmerc <>]]></g>\n  <e>  </e>\n</r>";
    assert_eq!(
        minify(xml, None).unwrap(),
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><r a=\"x &amp; &quot;y&quot;\"><g>+proj=tmerc &lt;&gt;</g><e/></r>"
    );
}

#[test]
fn invalid_xml_is_an_error_not_a_panic() {
    assert!(minify("<a><b></a>", None).is_err());
    assert!(minify("", None).is_err());
}

/// The real file is kept out of git (`data/raw/`). Without it, say so.
#[test]
fn real_town05_rounds_to_an_equivalent_lane_graph_if_present() {
    let path = town05_path();
    let Ok(xml) = std::fs::read_to_string(&path) else {
        eprintln!(
            "SKIPPED: {} is absent; run ci/fetch-carla-map.sh to run this check",
            path.display()
        );
        return;
    };
    // Whitespace removal only: the numbers are exactly the file's.
    let reference = shape(&minify(&xml, None).unwrap()).unwrap();
    let min = minify(&xml, Some(10)).unwrap();
    let rounded = shape(&min).unwrap();
    eprintln!(
        "town05: {} -> {} bytes; {} roads, {} junctions, {} lanes, {:.1} m of lane; vertices {} vs {}",
        xml.len(),
        min.len(),
        rounded.roads,
        rounded.junctions,
        rounded.lanes,
        rounded.lane_length,
        reference.vertices,
        rounded.vertices
    );
    assert_eq!(
        (rounded.roads, rounded.junctions, rounded.lanes),
        (323, 21, 486)
    );
    equivalent(&reference, &rounded).unwrap();
    // The check can tell: six digits move the surface by millimetres and the
    // mesh size by several percent, so they are not an acceptable default.
    let coarse = shape(&minify(&xml, Some(6)).unwrap()).unwrap();
    assert!(
        equivalent(&reference, &coarse).is_err(),
        "six digits are equivalent after all: the default could shrink"
    );
}

#[test]
fn authoring_data_is_dropped_and_the_map_does_not_change() {
    let xml = common::HILL.replace(
        "</road>",
        r#"<signals><signal name="Brand_Light" id="1" s="1" t="1" text="x" type="1000001" subtype="-1" country="OpenDRIVE" dynamic="yes"><userData><vectorSignal signalId="{g}"/></userData></signal></signals><objects><object name="Mesh_01" id="2" s="1" t="1" length="1" width="1"/></objects></road>"#,
    );
    let min = minify(&xml, None).unwrap();
    for gone in [
        "Brand_Light",
        "Mesh_01",
        "userData",
        "vectorSignal",
        "text=",
    ] {
        assert!(!min.contains(gone), "{gone} survived");
    }
    for kept in ["<signal id=\"1\"", "<object id=\"2\"", "type=\"1000001\""] {
        assert!(min.contains(kept), "{kept} was lost: {min}");
    }
    equivalent(&shape(&xml).unwrap(), &shape(&min).unwrap()).unwrap();
}
