use architecture_tests::{
    CRATES_IO, DepGraph, Violation, core_crates, network_violations, violations,
};

/// Builds a graph where each package id equals its name.
fn graph(members: &[&str], edges: &[(&str, &str)]) -> DepGraph {
    let mut graph = DepGraph {
        members: members.iter().map(|m| m.to_string()).collect(),
        ..DepGraph::default()
    };
    for member in members {
        graph.names.insert(member.to_string(), member.to_string());
    }
    for &(from, to) in edges {
        graph.names.insert(from.to_string(), from.to_string());
        graph.names.insert(to.to_string(), to.to_string());
        let deps = graph.deps.entry(from.to_string()).or_default();
        deps.push(to.to_string());
        for name in [from, to] {
            if !members.contains(&name) {
                let source = CRATES_IO.to_string();
                graph.sources.insert(name.to_string(), source);
            }
        }
    }
    graph
}

fn path(names: &[&str]) -> Violation {
    Violation {
        path: names.iter().map(|n| n.to_string()).collect(),
    }
}

#[test]
fn rejects_a_direct_forbidden_dependency() {
    let graph = graph(&["sim-core"], &[("sim-core", "godot")]);
    assert_eq!(violations(&graph), [path(&["sim-core", "godot"])]);
}

#[test]
fn rejects_a_transitive_forbidden_dependency() {
    let graph = graph(&["sim-map"], &[("sim-map", "serde"), ("serde", "bevy_ecs")]);
    assert_eq!(
        violations(&graph),
        [path(&["sim-map", "serde", "bevy_ecs"])]
    );
}

#[test]
fn rejects_every_forbidden_family() {
    for forbidden in [
        "godot",
        "godot-core",
        "godot-ffi",
        "gdext",
        "gdnative",
        "bevy",
        "bevy_app",
        "pyo3",
        "pyo3-ffi",
        "winit",
        "wgpu",
        "wgpu-core",
        "egui",
        "eframe",
        "openxr",
        "sdl2",
        "godot-bridge",
    ] {
        let graph = graph(&["sim-core", "godot-bridge"], &[("sim-core", forbidden)]);
        assert_eq!(violations(&graph).len(), 1, "{forbidden}");
    }
}

#[test]
fn accepts_allowed_dependencies_and_cycles() {
    let graph = graph(
        &["sim-core"],
        &[("sim-core", "serde"), ("serde", "libm"), ("libm", "serde")],
    );
    assert_eq!(violations(&graph), []);
}

#[test]
fn only_allowlisted_members_are_exempt() {
    let graph = graph(
        &["godot-bridge", "future-crate"],
        &[("godot-bridge", "godot"), ("future-crate", "godot")],
    );
    assert_eq!(core_crates(&graph), ["future-crate"]);
    assert_eq!(violations(&graph), [path(&["future-crate", "godot"])]);
}

#[test]
fn the_real_workspace_core_has_no_forbidden_dependencies() {
    let workspace = architecture_tests::workspace_graph().expect("cargo metadata");
    let core: Vec<String> = core_crates(&workspace)
        .iter()
        .map(|name| name.to_string())
        .collect();
    assert!(
        core.iter().any(|name| name == "sim-core"),
        "the firewall is not looking at the core"
    );
    let mut found = std::collections::BTreeSet::new();
    for member in &core {
        let graph = architecture_tests::member_graph(member).expect("cargo tree");
        assert!(
            graph.deps.values().any(|deps| !deps.is_empty()),
            "the firewall sees no dependency edges of {member}"
        );
        for violation in violations(&graph) {
            found.insert(violation.path.join(" -> "));
        }
    }
    assert!(found.is_empty(), "forbidden dependencies: {found:#?}");
}

/// Physics sits behind the `sim_core::Dynamics` seam: the core must not know the
/// engine that implements it.
#[test]
fn sim_core_does_not_depend_on_the_physics_engine() {
    let graph = architecture_tests::workspace_graph().expect("cargo metadata");
    let id_of = |name: &str| {
        let member = graph.members.iter().find(|id| graph.names[*id] == name);
        member.unwrap_or_else(|| panic!("{name} is not a member"))
    };
    let closure = |root: &str| {
        let mut seen = std::collections::BTreeSet::new();
        let mut queue = vec![id_of(root)];
        while let Some(id) = queue.pop() {
            for dep in graph.deps.get(id).into_iter().flatten() {
                if seen.insert(graph.names[dep].as_str()) {
                    queue.push(dep);
                }
            }
        }
        seen
    };
    let is_engine = |name: &&str| name.starts_with("rapier") || name.starts_with("parry");
    assert!(closure("sim-physics").iter().any(is_engine));
    assert!(!closure("sim-core").iter().any(is_engine));
}

/// Directive D03: interfaces reach the simulation only through `sim-api`, which
/// in turn knows nothing about any of them.
#[test]
fn interfaces_depend_only_on_the_application_layer() {
    let graph = architecture_tests::workspace_graph().expect("cargo metadata");
    let id_of = |name: &str| {
        let member = graph.members.iter().find(|id| graph.names[*id] == name);
        member.unwrap_or_else(|| panic!("{name} is not a member"))
    };
    let mut interfaces = vec!["simctl", "mcp-server"];
    // Gauntlet G01 removes the bridge and expects the rest to keep passing.
    if std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/godot-bridge"
    ))
    .exists()
    {
        interfaces.push("godot-bridge");
    }
    for interface in interfaces {
        let own: Vec<&str> = graph.deps[id_of(interface)]
            .iter()
            .filter(|dep| graph.members.contains(dep))
            .map(|dep| graph.names[dep].as_str())
            .collect();
        assert_eq!(own, ["sim-api"], "{interface}");
    }

    let mut seen = std::collections::BTreeSet::new();
    let mut queue = vec![id_of("sim-api")];
    while let Some(id) = queue.pop() {
        for dep in graph.deps.get(id).into_iter().flatten() {
            if seen.insert(graph.names[dep].as_str()) {
                queue.push(dep);
            }
        }
    }
    for interface in ["clap", "rmcp", "tokio"] {
        assert!(!seen.contains(interface), "sim-api reaches {interface}");
    }
}

/// Presentation toolkits that no list of forbidden names had thought of.
#[test]
fn rejects_anything_that_is_not_allowed() {
    for unknown in ["sdl3", "sdl3-sys", "gtk4", "gtk4-sys", "slint", "godotenv"] {
        let direct = graph(&["sim-core"], &[("sim-core", unknown)]);
        assert_eq!(violations(&direct), [path(&["sim-core", unknown])]);
        let transitive = graph(&["sim-map"], &[("sim-map", "serde"), ("serde", unknown)]);
        assert_eq!(
            violations(&transitive),
            [path(&["sim-map", "serde", unknown])]
        );
    }
}

#[test]
fn the_allowlist_names_no_presentation_technology() {
    let families = [
        "godot", "gdext", "gdnative", "bevy", "pyo3", "winit", "wgpu", "egui", "eframe", "openxr",
        "sdl", "gtk",
    ];
    for name in architecture_tests::ALLOWED_EXTERNAL {
        assert!(!families.iter().any(|f| name.starts_with(f)), "{name}");
    }
}

/// An allowed name says nothing about the code behind it: a `[patch]`, a path or
/// a git dependency can put anything under it.
#[test]
fn rejects_an_allowed_name_from_another_source() {
    for source in [
        None,
        Some("git+https://example.invalid/serde#0123456"),
        Some("registry+https://example.invalid/index"),
    ] {
        let mut graph = graph(&["sim-core"], &[("sim-core", "serde")]);
        match source {
            Some(source) => graph
                .sources
                .insert("serde".to_string(), source.to_string()),
            None => graph.sources.remove("serde"),
        };
        assert_eq!(
            violations(&graph),
            [path(&["sim-core", "serde"])],
            "{source:?}"
        );
    }
}

/// The network crates are exempt from the allowlist, and nobody else is.
#[test]
fn only_network_members_are_exempt_for_network_packages() {
    let graph = graph(
        &["sim-net", "sim-core"],
        &[("sim-net", "iroh"), ("sim-core", "iroh")],
    );
    assert_eq!(core_crates(&graph), ["sim-core"]);
    assert_eq!(violations(&graph), [path(&["sim-core", "iroh"])]);
    assert_eq!(network_violations(&graph), []);
}

#[test]
fn a_core_crate_cannot_depend_on_a_network_crate() {
    for network in ["sim-net", "p2p-demo"] {
        let graph = graph(&["sim-core", network], &[("sim-core", network)]);
        assert_eq!(
            violations(&graph),
            [path(&["sim-core", network])],
            "{network}"
        );
    }
    // Also through another core crate.
    let graph = graph(
        &["sim-core", "sim-api", "sim-net"],
        &[("sim-api", "sim-core"), ("sim-core", "sim-net")],
    );
    assert!(!violations(&graph).is_empty());
}

/// iroh may be used, but only the real one from crates.io.
#[test]
fn network_packages_must_come_from_crates_io() {
    for source in [
        None,
        Some("git+https://example.invalid/iroh#0123456"),
        Some("registry+https://example.invalid/index"),
    ] {
        let mut graph = graph(&["sim-net"], &[("sim-net", "iroh"), ("iroh", "noq")]);
        match source {
            Some(source) => graph.sources.insert("noq".to_string(), source.to_string()),
            None => graph.sources.remove("noq"),
        };
        assert_eq!(
            network_violations(&graph),
            [path(&["sim-net", "iroh", "noq"])],
            "{source:?}"
        );
    }
}

#[test]
fn a_network_crate_cannot_reach_the_presentation_layer() {
    let graph = graph(&["sim-net", "godot-bridge"], &[("sim-net", "godot-bridge")]);
    assert_eq!(network_violations(&graph).len(), 1);
}

#[test]
fn the_allowlist_does_not_grow_for_the_network() {
    for name in [
        "iroh",
        "noq",
        "iroh-relay",
        "rustls",
        "hyper",
        "reqwest",
        "quinn",
    ] {
        assert!(
            !architecture_tests::ALLOWED_EXTERNAL.contains(&name),
            "{name} must stay out of the core allowlist"
        );
    }
}

/// The real workspace: the network crates are present, resolve only from
/// crates.io, and nothing of the core or of the shipped binaries reaches them.
#[test]
fn the_real_network_crates_are_isolated_from_the_core_and_the_package() {
    let graph = architecture_tests::workspace_graph().expect("cargo metadata");
    let id_of = |name: &str| graph.members.iter().find(|id| graph.names[*id] == name);
    let closure = |root: &str| {
        let mut seen = std::collections::BTreeSet::new();
        let mut queue = vec![id_of(root).unwrap_or_else(|| panic!("{root} is not a member"))];
        while let Some(id) = queue.pop() {
            for dep in graph.deps.get(id).into_iter().flatten() {
                if seen.insert(graph.names[dep].as_str()) {
                    queue.push(dep);
                }
            }
        }
        seen
    };
    assert!(
        closure("sim-net").contains("iroh"),
        "the firewall is not looking at the network crate"
    );
    let network = architecture_tests::member_graph("sim-net").expect("cargo tree");
    assert!(
        network.names.values().any(|name| name == "iroh"),
        "cargo tree does not show iroh under sim-net"
    );
    let found: Vec<String> = network_violations(&network)
        .iter()
        .map(|v| v.path.join(" -> "))
        .collect();
    assert!(found.is_empty(), "{found:#?}");

    let mut shipped = vec!["simctl", "mcp-server"];
    // Gauntlet G01 removes the bridge.
    if id_of("godot-bridge").is_some() {
        shipped.push("godot-bridge");
    }
    for root in core_crates(&graph).into_iter().chain(shipped) {
        let reached = closure(root);
        for network in ["sim-net", "p2p-demo", "iroh", "iroh-relay", "noq"] {
            assert!(!reached.contains(network), "{root} reaches {network}");
        }
    }
}

#[test]
fn the_tree_parser_reads_sources_and_markers() {
    let text = "0sim-net v0.1.0 (/w/crates/sim-net)\n1iroh v1.6.0\n2serde_derive v1.0.229 (proc-macro)\n\
                2noq v0.1.0 (https://example.invalid/noq#abc)\n1sim-core v0.1.0 (/w/crates/sim-core)\n\
                2serde v1.0.229 (*)\n";
    let members = std::collections::BTreeSet::from(["sim-net", "sim-core"]);
    let graph = architecture_tests::parse_tree(text, &members);
    assert_eq!(graph.members.len(), 2);
    let id = |name: &str| {
        graph
            .names
            .iter()
            .find(|(_, n)| *n == name)
            .map(|(id, _)| id)
    };
    assert_eq!(graph.sources[id("iroh").unwrap()], CRATES_IO);
    assert_eq!(graph.sources[id("serde_derive").unwrap()], CRATES_IO);
    assert!(graph.sources[id("noq").unwrap()].starts_with("(https://"));
    assert_eq!(
        network_violations(&graph),
        [path(&["sim-net", "iroh", "noq"])]
    );
    // A substitute of the same name under a member is not a member.
    assert!(!graph.members.iter().any(|m| m.starts_with("iroh")));
}
