//! OSM XML reader. No network, no DTD, bounded sizes.

use std::collections::BTreeMap;

use crate::ImportError;

/// Bounds on what an untrusted extract may make the importer allocate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_bytes: usize,
    pub max_xml_nodes: u32,
    pub max_nodes: usize,
    pub max_ways: usize,
    pub max_nodes_per_way: usize,
    pub max_tags_per_way: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 128 << 20,
            max_xml_nodes: 8_000_000,
            max_nodes: 1_000_000,
            max_ways: 200_000,
            max_nodes_per_way: 2_000,
            max_tags_per_way: 256,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub id: i64,
    pub refs: Vec<i64>,
    pub tags: BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct Osm {
    /// `(lat, lon)` in degrees.
    pub nodes: BTreeMap<i64, (f64, f64)>,
    /// In file order.
    pub ways: Vec<Way>,
}

fn too_large(what: &'static str, limit: usize) -> ImportError {
    ImportError::TooLarge { what, limit }
}

fn attr<T: std::str::FromStr>(node: roxmltree::Node, name: &str) -> Result<T, ImportError> {
    node.attribute(name)
        .and_then(|v| v.trim().parse().ok())
        .ok_or_else(|| {
            ImportError::Invalid(format!(
                "<{}> without a valid `{name}`",
                node.tag_name().name()
            ))
        })
}

pub fn parse(xml: &str, limits: &Limits) -> Result<Osm, ImportError> {
    if xml.len() > limits.max_bytes {
        return Err(too_large("byte", limits.max_bytes));
    }
    let options = roxmltree::ParsingOptions {
        nodes_limit: limits.max_xml_nodes,
        ..roxmltree::ParsingOptions::default()
    };
    let document = roxmltree::Document::parse_with_options(xml, options).map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => too_large("XML node", limits.max_xml_nodes as usize),
        other => ImportError::Xml(other.to_string()),
    })?;
    let root = document.root_element();
    if root.tag_name().name() != "osm" {
        return Err(ImportError::NotOsm);
    }
    let mut osm = Osm::default();
    for element in root.children().filter(roxmltree::Node::is_element) {
        match element.tag_name().name() {
            "node" => {
                if osm.nodes.len() >= limits.max_nodes {
                    return Err(too_large("node", limits.max_nodes));
                }
                let id: i64 = attr(element, "id")?;
                let lat: f64 = attr(element, "lat")?;
                let lon: f64 = attr(element, "lon")?;
                if !(lat.is_finite() && lon.is_finite() && lat.abs() <= 85.0 && lon.abs() <= 180.0)
                {
                    return Err(ImportError::Invalid(format!(
                        "node {id} has a coordinate out of range"
                    )));
                }
                if osm.nodes.insert(id, (lat, lon)).is_some() {
                    return Err(ImportError::Invalid(format!("duplicate node {id}")));
                }
            }
            "way" => {
                if osm.ways.len() >= limits.max_ways {
                    return Err(too_large("way", limits.max_ways));
                }
                osm.ways.push(way(element, limits)?);
            }
            _ => {}
        }
    }
    Ok(osm)
}

fn way(element: roxmltree::Node, limits: &Limits) -> Result<Way, ImportError> {
    let id: i64 = attr(element, "id")?;
    let mut refs = Vec::new();
    let mut tags = BTreeMap::new();
    for child in element.children().filter(roxmltree::Node::is_element) {
        match child.tag_name().name() {
            "nd" => {
                if refs.len() >= limits.max_nodes_per_way {
                    return Err(too_large("node of one way", limits.max_nodes_per_way));
                }
                refs.push(attr(child, "ref")?);
            }
            "tag" => {
                if tags.len() >= limits.max_tags_per_way {
                    return Err(too_large("tag of one way", limits.max_tags_per_way));
                }
                let (Some(k), Some(v)) = (child.attribute("k"), child.attribute("v")) else {
                    return Err(ImportError::Invalid(format!("way {id}: <tag> without k/v")));
                };
                tags.insert(k.to_string(), v.to_string());
            }
            _ => {}
        }
    }
    Ok(Way { id, refs, tags })
}
