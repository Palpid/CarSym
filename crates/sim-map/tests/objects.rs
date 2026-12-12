//! Signals, signal references, controllers and objects: read as neutral data,
//! bounded, deterministic, and never carrying a name or `userData` string.

mod common;

use common::OneRoad;
use sim_map::{
    Facing, ImportLimits, LaneGraph, MapError, ObjectKind, ObjectLimits, SignalKind, TurnRelation,
    read_objects,
};

/// A 10 m road (id `1`) with `extra` inside `<road>` and `tail` after it.
fn doc(extra: &str, tail: &str) -> String {
    let xml = OneRoad::default().xml();
    xml.replace("</road>", &format!("{extra}</road>{tail}"))
}

fn read(xml: &str) -> Result<sim_map::MapObjects, MapError> {
    read_objects(xml, ImportLimits::default(), &ObjectLimits::default())
}

const SIGNALS: &str = r#"<signals>
  <signal name="Signal_3Light_Post01" id="20" s="9.5" t="3" zOffset="2.5" hOffset="3.25" orientation="+" dynamic="yes" country="OpenDRIVE" type="1000001" subtype="-1" value="-1" text="Acme Corp" height="1" width="1">
    <validity fromLane="0" toLane="0"/>
    <userData><vectorSignal signalId="{96f83f04-f88e-4665-8380-860e9b6531be}"/></userData>
  </signal>
  <signal name="Sign_Stop" id="3" s="1" t="-3" orientation="-" dynamic="no" country="OpenDRIVE" type="206" subtype="-1"/>
  <signalReference id="20" s="4" t="0" orientation="+">
    <userData><vectorSignal signalId="{aaaa}" gateId="{bbbb}" turnRelation="Left"/></userData>
  </signalReference>
</signals>"#;
const CONTROLLER: &str = r#"<controller name="ctrl20" id="500" sequence="2"><control signalId="20" type=""/><control signalId="20" type=""/></controller>"#;

#[test]
fn signals_references_and_controllers_are_read_with_generated_ids() {
    let found = read(&doc(SIGNALS, CONTROLLER)).unwrap();
    assert_eq!(found.format, 1);
    // Ordered by road, s, t: the stop sign (s = 1) comes first.
    let ids: Vec<_> = found.signals.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["sg0", "sg1"]);
    let stop = &found.signals[0];
    assert_eq!((stop.source_id, stop.kind), (Some(3), SignalKind::Stop));
    assert_eq!(
        (stop.facing, stop.dynamic, stop.s, stop.t),
        (Facing::Backward, false, 1.0, -3.0)
    );
    let light = &found.signals[1];
    assert_eq!(light.kind, SignalKind::TrafficLight);
    assert!(light.dynamic && light.value == Some(-1.0));
    assert_eq!((light.z_offset, light.heading), (2.5, 3.25));
    assert_eq!(
        (
            light.signal_type.as_str(),
            light.subtype.as_str(),
            light.country.as_str()
        ),
        ("1000001", "-1", "OpenDRIVE")
    );
    assert_eq!(found.signal_references.len(), 1);
    let reference = &found.signal_references[0];
    assert_eq!(
        (reference.signal.as_str(), reference.turn),
        ("sg1", Some(TurnRelation::Left))
    );
    let controller = &found.controllers[0];
    assert_eq!((controller.id.as_str(), controller.sequence), ("ct0", 2));
    assert_eq!(
        controller.signals,
        ["sg1"],
        "a repeated control counts once"
    );
}

#[test]
fn no_name_text_guid_or_user_data_reaches_the_result() {
    let objects = r#"<objects><object id="7" name="Unreal_Brand_Mesh_01" s="2" t="1" hdg="0.5" type="-1" length="1" width="2" height="3"><userData><vectorObject asset="/Game/Carla/Static/Secret"/></userData></object></objects>"#;
    let found = read(&doc(&format!("{SIGNALS}{objects}"), CONTROLLER)).unwrap();
    let json = serde_json::to_string(&found).unwrap();
    for leak in [
        "Signal_3Light",
        "Sign_Stop",
        "Acme",
        "96f83f04",
        "aaaa",
        "bbbb",
        "Unreal",
        "Brand",
        "Secret",
        "Carla",
        "ctrl20",
        "vectorSignal",
        "userData",
    ] {
        assert!(!json.contains(leak), "`{leak}` leaked into {json}");
    }
}

#[test]
fn objects_are_read_and_classified_without_their_names() {
    let objects = r#"<objects>
  <object id="2" name="SimpleCrosswalk" s="1" t="0" hdg="1.5" type="crosswalk" length="3" width="4"/>
  <object id="1" name="StopLine" s="1" t="-1" hdg="0" type="-1" length="7" width="0"><outline/></object>
  <object id="9" name="Stencil_STOP" s="3" t="2" zOffset="0.1" orientation="+" type="-1" length="2" width="2"/>
  <object id="4" name="SignPost_10ft" s="5" t="2" type="-1" height="3" width="0.05" length="0.05" radius="0.1"/>
  <object id="6" name="Whatever" s="6" t="2" type="none"/>
</objects>"#;
    let found = read(&doc(objects, "")).unwrap();
    let kinds: Vec<_> = found
        .objects
        .iter()
        .map(|o| (o.id.as_str(), o.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("ob0", ObjectKind::StopLine),
            ("ob1", ObjectKind::Crosswalk),
            ("ob2", ObjectKind::RoadMarking),
            ("ob3", ObjectKind::SignPost),
            ("ob4", ObjectKind::Other),
        ]
    );
    let post = &found.objects[3];
    assert_eq!(
        (post.height, post.radius, post.length),
        (Some(3.0), Some(0.1), 0.05)
    );
    assert_eq!(found.objects[2].facing, Facing::Forward);
    assert_eq!(found.objects[2].z_offset, 0.1);
}

#[test]
fn the_result_does_not_depend_on_document_order() {
    let a = r#"<objects><object id="1" name="a" s="1" t="0" length="1" width="1"/><object id="2" name="b" s="2" t="0" length="1" width="1"/></objects>"#;
    let b = r#"<objects><object id="2" name="b" s="2" t="0" length="1" width="1"/><object id="1" name="a" s="1" t="0" length="1" width="1"/></objects>"#;
    assert_eq!(read(&doc(a, "")).unwrap(), read(&doc(b, "")).unwrap());
    let once = serde_json::to_string(&read(&doc(SIGNALS, CONTROLLER)).unwrap()).unwrap();
    assert_eq!(
        once,
        serde_json::to_string(&read(&doc(SIGNALS, CONTROLLER)).unwrap()).unwrap()
    );
}

#[test]
fn a_document_without_them_gives_an_empty_result_and_from_xodr_ignores_them() {
    assert!(read(&OneRoad::default().xml()).unwrap().is_empty());
    let xml = doc(SIGNALS, CONTROLLER);
    let graph = LaneGraph::from_xodr(&xml).unwrap();
    assert!(graph.map_objects().is_none(), "reading signals is opt-in");
}

fn invalid(extra: &str, tail: &str) -> MapError {
    read(&doc(extra, tail)).expect_err("the document should be refused")
}

#[test]
fn malformed_input_is_a_typed_error() {
    let cases = [
        r#"<signals><signal id="1" s="1" t="0" type="206" subtype="-1" country="X" orientation="*"/></signals>"#,
        r#"<signals><signal id="1" s="1" t="0" type="a b" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="1" t="0" type="" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="1" t="0" type="1234567890123456789" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="11" t="0" type="1" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="-1" t="0" type="1" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="x" t="0" type="1" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="1" t="NaN" type="1" subtype="-1" country="X"/></signals>"#,
        r#"<signals><signal id="1" s="1" t="0" type="1" subtype="-1" country="X" dynamic="maybe"/></signals>"#,
        r#"<signals><signal s="1" t="0" type="1" subtype="-1" country="X"/></signals>"#,
        r#"<objects><object id="1" s="1" t="0" length="-1" width="1"/></objects>"#,
        r#"<objects><object id="1" s="1" t="0" length="1" width="1" height="1e12"/></objects>"#,
        r#"<objects><object id="1" s="99" t="0" length="1" width="1"/></objects>"#,
    ];
    for case in cases {
        assert!(
            matches!(invalid(case, ""), MapError::Invalid { .. }),
            "{case}"
        );
    }
}

#[test]
fn a_duplicate_signal_id_and_a_dangling_control_are_refused() {
    let twice = r#"<signals><signal id="1" s="1" t="0" type="206" subtype="-1" country="X"/><signal id="1" s="2" t="0" type="206" subtype="-1" country="X"/></signals>"#;
    assert!(matches!(invalid(twice, ""), MapError::Invalid { .. }));
    let dangling = r#"<controller id="1"><control signalId="nope"/></controller>"#;
    assert!(matches!(
        invalid("", dangling),
        MapError::DanglingReference { .. }
    ));
    let unknown = r#"<signals><signalReference id="404" s="1" t="0"/></signals>"#;
    assert!(matches!(
        invalid(unknown, ""),
        MapError::DanglingReference { .. }
    ));
    let bad_sequence = r#"<controller id="1" sequence="-4"/>"#;
    assert!(matches!(
        invalid("", bad_sequence),
        MapError::Invalid { .. }
    ));
    let twin = r#"<controller id="1"/><controller id="1"/>"#;
    assert!(matches!(invalid("", twin), MapError::Invalid { .. }));
}

#[test]
fn oversized_input_is_refused_with_the_limit_named() {
    let many = |n: usize, one: &str, wrap: &str| {
        let body: String = (0..n).map(|i| one.replace("{i}", &i.to_string())).collect();
        format!("<{wrap}>{body}</{wrap}>")
    };
    let signal = r#"<signal id="{i}" s="1" t="0" type="206" subtype="-1" country="X"/>"#;
    let object = r#"<object id="{i}" s="1" t="0" length="1" width="1"/>"#;
    let reference = r#"<signalReference id="0" s="1" t="0"/>"#;
    let limits = ObjectLimits {
        max_signals: 3,
        max_references: 3,
        max_controllers: 3,
        max_controls: 3,
        max_objects: 3,
    };
    let go = |extra: String, tail: &str| {
        read_objects(&doc(&extra, tail), ImportLimits::default(), &limits)
    };
    let ok = many(3, signal, "signals");
    assert!(go(ok, "").is_ok(), "exactly the limit is accepted");
    for (extra, tail, what) in [
        (many(4, signal, "signals"), "", "signals"),
        (
            format!(
                "{}{}",
                many(1, signal, "signals"),
                many(4, reference, "signals")
            ),
            "",
            "signal references",
        ),
        (many(4, object, "objects"), "", "objects"),
        (
            String::new(),
            "<controller id=\"1\"/><controller id=\"2\"/><controller id=\"3\"/><controller id=\"4\"/>",
            "controllers",
        ),
    ] {
        match go(extra, tail) {
            Err(MapError::TooLarge {
                what: found,
                limit: 3,
            }) => assert_eq!(found, what),
            other => panic!("{what}: {other:?}"),
        }
    }
    let controls: String = (0..4)
        .map(|i| format!("<control signalId=\"{i}\"/>"))
        .collect();
    let tail = format!("<controller id=\"1\">{controls}</controller>");
    let four = many(4, signal, "signals");
    // Four signals are over the limit of three before the controller is read.
    assert!(matches!(go(four, &tail), Err(MapError::TooLarge { .. })));
    let three = many(3, signal, "signals");
    let tail = format!("<controller id=\"1\">{controls}</controller>");
    assert!(matches!(
        go(three, &tail),
        Err(MapError::TooLarge {
            what: "signals of a controller",
            ..
        } | MapError::DanglingReference { .. })
    ));
}

#[test]
fn hostile_documents_are_refused_not_followed() {
    assert!(matches!(read("<a/>"), Err(MapError::NotOpenDrive)));
    assert!(matches!(read("<OpenDRIVE"), Err(MapError::Xml(_))));
    let bomb = r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><OpenDRIVE/>"#;
    assert!(read(bomb).is_err());
}

#[test]
fn objects_attach_to_a_map_and_are_checked_against_its_roads() {
    let xml = doc(SIGNALS, CONTROLLER);
    let found = read(&xml).unwrap();
    let graph = LaneGraph::from_xodr(&xml).unwrap();
    let graph = graph
        .with_objects(found.clone(), &ObjectLimits::default())
        .unwrap();
    assert_eq!(graph.map_objects(), Some(&found));

    let attach = |change: &dyn Fn(&mut sim_map::MapObjects)| {
        let mut copy = found.clone();
        change(&mut copy);
        LaneGraph::from_xodr(&xml)
            .unwrap()
            .with_objects(copy, &ObjectLimits::default())
    };
    assert!(attach(&|o| o.signals[0].road = "nowhere".into()).is_err());
    assert!(attach(&|o| o.signals[0].s = 10.5).is_err());
    assert!(attach(&|o| o.signals[0].id = "Unreal".into()).is_err());
    assert!(
        attach(&|o| o.signals[1].id = "sg0".into()).is_err(),
        "duplicate id"
    );
    assert!(attach(&|o| o.signal_references[0].signal = "sg9".into()).is_err());
    assert!(attach(&|o| o.controllers[0].signals = vec!["sg9".into()]).is_err());
    assert!(attach(&|o| o.signals[0].signal_type = "a/b".into()).is_err());
    assert!(attach(&|o| o.format = 2).is_err());
}
