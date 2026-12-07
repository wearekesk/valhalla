//! The gurka end-to-end test framework (`test/gurka/gurka.h`): ASCII maps become an OSM PBF,
//! tiles are built from it, and requests run against the tiles through the full API.
//!
//! See `docs/docs/contributing/gurka.md` for the framework reference. Relative work dirs resolve
//! under [`test_utils::build_dir`] like the C++ tests resolve them under the CMake build dir.

#![allow(
    clippy::missing_panics_doc,
    clippy::missing_errors_doc,
    clippy::must_use_candidate,
    clippy::implicit_hasher,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::too_many_arguments,
    clippy::float_cmp,
    clippy::doc_markdown,
    clippy::similar_names,
    clippy::type_complexity,
    clippy::too_many_lines
)]

pub mod pbf;
pub mod request;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use baldr::{DirectedEdge, GraphId, K_VEHICULAR_ACCESS};
use config::Config;
use graph_reader::{GraphReader, GraphTilePtr};
use midgard::coord::Coord;
use midgard::pointll::PointLL;
use mjolnir::osmdata::OSMWayNode;
use mjolnir::osmway::OSMWay;
use mjolnir::seq::Sequence;
pub use mjolnir::util::BuildStage;

pub use test_utils;

/// `gurka::nodelayout`: node name -> location.
pub type NodeLayout = BTreeMap<String, PointLL>;
/// Tags of one way, node or relation.
pub type Tags = BTreeMap<String, String>;
/// `gurka::ways`: way name (its node names in order) -> tags.
pub type Ways = BTreeMap<String, Tags>;
/// `gurka::nodes`: node name -> tags.
pub type Nodes = BTreeMap<String, Tags>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelationMemberType {
    NodeMember,
    WayMember,
}
pub use RelationMemberType::{NodeMember as node_member, WayMember as way_member};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationMember {
    pub member_type: RelationMemberType,
    pub r#ref: String,
    pub role: String,
}

impl RelationMember {
    pub fn new(member_type: RelationMemberType, r#ref: &str, role: &str) -> Self {
        Self {
            member_type,
            r#ref: r#ref.to_owned(),
            role: role.to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Relation {
    pub members: Vec<RelationMember>,
    pub tags: Tags,
}

/// `gurka::relations`.
pub type Relations = Vec<Relation>;

/// `gurka::map`: the config the tiles were built with and the node layout, plus the OSM ids
/// assigned to each node and way name.
#[derive(Debug, Clone)]
pub struct Map {
    pub config: Config,
    pub nodes: NodeLayout,
    pub node_osm_ids: HashMap<String, u64>,
    pub way_osm_ids: HashMap<String, u64>,
}

/// Tags from `key, value` pairs; like a `std::map` initializer list, the first of duplicate keys
/// wins.
pub fn tags<K: AsRef<str>, V: AsRef<str>>(kvs: impl IntoIterator<Item = (K, V)>) -> Tags {
    let mut t = Tags::new();
    for (k, v) in kvs {
        t.entry(k.as_ref().to_owned())
            .or_insert_with(|| v.as_ref().to_owned());
    }
    t
}

/// `gurka::ways` / `gurka::nodes` literal: `ways! { "AB" => {"highway" => "primary"}, ... }`.
#[macro_export]
macro_rules! ways {
    ($($name:expr => { $($k:expr => $v:expr),* $(,)? }),* $(,)?) => {{
        #[allow(unused_mut)]
        let mut w = $crate::Ways::new();
        $( w.entry(($name).to_string()).or_insert_with(|| $crate::tags::<String, String>(::std::vec![$((($k).to_string(), ($v).to_string())),*])); )*
        w
    }};
}

/// Same as [`ways!`], for `gurka::nodes`.
#[macro_export]
macro_rules! nodes {
    ($($t:tt)*) => { $crate::ways!($($t)*) };
}

/// A [`Tags`] literal: `tags! {"type" => "restriction"}`.
#[macro_export]
macro_rules! tags {
    ($($k:expr => $v:expr),* $(,)?) => {
        $crate::tags::<String, String>(::std::vec![$((($k).to_string(), ($v).to_string())),*])
    };
}

pub mod detail {
    use super::{HashMap, HashSet, NodeLayout, Nodes, PointLL, Relations, Ways};
    use crate::RelationMemberType;
    use crate::pbf::{self, ItemType, Member, Object, OsmObject};
    use crate::request::Doc;

    /// `to_ll`.
    pub fn to_ll(nodes: &NodeLayout, node_name: &str) -> PointLL {
        *nodes
            .get(node_name)
            .unwrap_or_else(|| panic!("no node {node_name} in the layout"))
    }

    /// `to_lls`: node names to their locations.
    pub fn to_lls<S: AsRef<str>>(nodes: &NodeLayout, node_names: &[S]) -> Vec<PointLL> {
        node_names
            .iter()
            .map(|n| to_ll(nodes, n.as_ref()))
            .collect()
    }

    /// `build_valhalla_request(location_types, waypoints, costing, options, stop_type)`.
    ///
    /// `options` keys are JSON pointers whose string values are set last, so they add to or
    /// override the generated request.
    pub fn build_valhalla_request<K: AsRef<str>, V: AsRef<str>>(
        location_types: &[&str],
        waypoints: &[Vec<PointLL>],
        costing: &str,
        options: impl IntoIterator<Item = (K, V)>,
        stop_type: &str,
    ) -> String {
        assert_eq!(location_types.len(), waypoints.len());
        let options: Vec<(String, String)> = options
            .into_iter()
            .map(|(k, v)| (k.as_ref().to_owned(), v.as_ref().to_owned()))
            .collect();

        let mut doc = Doc::Object(Vec::new());
        for (location_type, points) in location_types.iter().zip(waypoints) {
            let locations = points
                .iter()
                .map(|p| {
                    let mut o = vec![
                        ("lon".to_owned(), Doc::Double(p.lng())),
                        ("lat".to_owned(), Doc::Double(p.lat())),
                    ];
                    if !stop_type.is_empty() {
                        o.push(("type".to_owned(), Doc::Str(stop_type.to_owned())));
                    }
                    Doc::Object(o)
                })
                .collect();
            doc.add_member(location_type, Doc::Array(locations));
        }

        doc.add_member("costing", Doc::Str(costing.to_owned()));

        let speed_types_key = format!("{costing}/speed_types");
        let custom_speed_types = options.iter().any(|(k, _)| k.contains(&speed_types_key));

        let mut co = Vec::new();
        if !custom_speed_types {
            let mut speed_types = vec![
                Doc::Str("freeflow".into()),
                Doc::Str("constrained".into()),
                Doc::Str("predicted".into()),
            ];
            if options
                .iter()
                .any(|(k, v)| k == "/date_time/type" && v == "0")
            {
                speed_types.push(Doc::Str("current".into()));
            }
            co.push(("speed_types".to_owned(), Doc::Array(speed_types)));
        }
        doc.add_member(
            "costing_options",
            Doc::Object(vec![(costing.to_owned(), Doc::Object(co))]),
        );
        doc.add_member("verbose", Doc::Bool(true));

        for (k, v) in &options {
            if let Some(cut) = k.rfind("/-") {
                let parent = &k[..cut];
                if doc.pointer_get(parent).is_none() {
                    doc.pointer_set(parent, Doc::Array(Vec::new()));
                }
            }
            doc.pointer_set(k, Doc::Str(v.clone()));
        }

        doc.add_member("shape_match", Doc::Str("map_snap".into()));
        doc.to_json()
    }

    fn is_c_space(b: u8) -> bool {
        matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
    }

    fn trim_is_empty(s: &[u8]) -> bool {
        s.iter().all(|b| is_c_space(*b))
    }

    /// `splitter("\n", content)`: `std::sregex_token_iterator` with submatch -1, which yields a
    /// trailing empty piece only when the content has no newline at all.
    fn split_lines(content: &str) -> Vec<Vec<u8>> {
        let bytes = content.as_bytes();
        let mut pieces: Vec<Vec<u8>> = bytes.split(|b| *b == b'\n').map(<[u8]>::to_vec).collect();
        if pieces.len() > 1 && pieces.last().is_some_and(Vec::is_empty) {
            pieces.pop();
        }
        pieces
    }

    /// `map_to_coordinates(map, gridsize_metres, topleft)`: every alphanumeric character of the
    /// ASCII map becomes a node, `gridsize_metres` apart per character, projected west then south
    /// of `topleft` (lon, lat).
    pub fn map_to_coordinates(map: &str, gridsize_metres: f64, topleft: PointLL) -> NodeLayout {
        let rad_earth = f64::from(midgard::constants::K_RAD_EARTH_METERS);
        let y2lat_m = |y: f64| {
            (2.0 * (y / rad_earth).exp().atan() - midgard::constants::K_PI_D / 2.0)
                * midgard::constants::K_DEG_PER_RAD_D
        };
        let x2lon_m = |x: f64| (x / rad_earth) * midgard::constants::K_DEG_PER_RAD_D;

        let mut lines = split_lines(map);
        while lines.first().is_some_and(|l| trim_is_empty(l)) {
            lines.remove(0);
        }
        if lines.is_empty() {
            return NodeLayout::new();
        }

        let mut min_whitespace = usize::MAX;
        for line in &lines {
            if trim_is_empty(line) {
                continue;
            }
            let pos = line
                .iter()
                .position(|b| !is_c_space(*b))
                .unwrap_or(line.len());
            min_whitespace = min_whitespace.min(pos);
            if min_whitespace == 0 {
                break;
            }
        }
        for line in &mut lines {
            if line.len() < min_whitespace {
                continue;
            }
            line.drain(..min_whitespace);
        }

        let mut result = NodeLayout::new();
        for (y, line) in lines.iter().enumerate() {
            for (x, ch) in line.iter().enumerate() {
                if ch.is_ascii_alphanumeric() {
                    let lon = topleft.lng() + x2lon_m(x as f64 * gridsize_metres);
                    let lat = topleft.lat() - y2lat_m(y as f64 * gridsize_metres);
                    let name = (*ch as char).to_string();
                    assert!(
                        !result.contains_key(&name),
                        "Duplicate node name in ascii map, only single char names are supported: {name}"
                    );
                    result.insert(name, PointLL::new(lon, lat));
                }
            }
        }
        result
    }

    /// `map_to_coordinates` with the top left corner at 0,0.
    pub fn map_to_coordinates_default(map: &str, gridsize_metres: f64) -> NodeLayout {
        map_to_coordinates(map, gridsize_metres, PointLL::new(0.0, 0.0))
    }

    fn timestamp() -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    }

    /// `build_pbf(node_locations, ways, nodes, relations, filename, strict, node_osm_ids,
    /// way_osm_ids)`: writes the OSM PBF for the map and returns the node and way name -> OSM id
    /// maps.
    pub fn build_pbf(
        node_locations: &NodeLayout,
        ways: &Ways,
        nodes: &Nodes,
        relations: &Relations,
        filename: &str,
        strict: bool,
    ) -> Result<(HashMap<String, u64>, HashMap<String, u64>), String> {
        let mut used_nodes: HashSet<String> = HashSet::new();
        for name in ways.keys().chain(nodes.keys()) {
            for ch in name.chars() {
                used_nodes.insert(ch.to_string());
            }
        }
        for relation in relations {
            for member in &relation.members {
                if member.member_type == RelationMemberType::NodeMember {
                    used_nodes.insert(member.r#ref.clone());
                }
            }
        }
        if strict {
            let mut sorted: Vec<&String> = used_nodes.iter().collect();
            sorted.sort();
            for used_node in sorted {
                if !node_locations.contains_key(used_node) {
                    return Err(format!(
                        "Node {used_node} was referred to but was not in the ASCII map"
                    ));
                }
            }
        }

        let mut osm_id: u64 = 0;
        let mut used_osm_ids: HashSet<u64> = HashSet::new();
        let mut next_id = |osm_id: &mut u64| loop {
            *osm_id += 1;
            if used_osm_ids.insert(*osm_id) {
                return *osm_id;
            }
        };
        let parse_id = |s: &str| {
            s.trim()
                .parse::<u64>()
                .map_err(|e| format!("bad osm_id {s}: {e}"))
        };

        let now = timestamp();
        let mut objects: Vec<OsmObject> = Vec::new();

        let mut node_osm_id_map: HashMap<String, u64> = HashMap::new();
        for (name, loc) in node_locations {
            if !used_nodes.contains(name) {
                continue;
            }
            let id = match nodes.get(name).and_then(|t| t.get("osm_id")) {
                Some(pinned) => parse_id(pinned)?,
                None => next_id(&mut osm_id),
            };
            node_osm_id_map.insert(name.clone(), id);
            let mut tags = Vec::new();
            match nodes.get(name) {
                None => tags.push(("name".to_owned(), name.clone())),
                Some(otags) => {
                    if !otags.contains_key("name") {
                        tags.push(("name".to_owned(), name.clone()));
                    }
                    tags.extend(otags.iter().map(|(k, v)| (k.clone(), v.clone())));
                }
            }
            objects.push(OsmObject {
                id: id as i64,
                version: 1,
                timestamp: now,
                changeset: 0,
                tags,
                object: Object::Node {
                    lon7: pbf::double_to_fix(loc.lng()),
                    lat7: pbf::double_to_fix(loc.lat()),
                },
            });
        }

        let mut way_osm_id_map: HashMap<String, u64> = HashMap::new();
        for (name, way_tags) in ways {
            let id = match way_tags.get("osm_id") {
                Some(pinned) => parse_id(pinned)?,
                None => next_id(&mut osm_id),
            };
            way_osm_id_map.insert(name.clone(), id);
            let refs = name
                .chars()
                .map(|ch| *node_osm_id_map.entry(ch.to_string()).or_insert(0) as i64)
                .collect();
            let mut tags = Vec::new();
            if !way_tags.contains_key("name") {
                tags.push(("name".to_owned(), name.clone()));
            }
            tags.extend(way_tags.iter().map(|(k, v)| (k.clone(), v.clone())));
            objects.push(OsmObject {
                id: id as i64,
                version: 1,
                timestamp: now,
                changeset: 1001,
                tags,
                object: Object::Way { refs },
            });
        }

        for relation in relations {
            let mut members = Vec::new();
            for member in &relation.members {
                match member.member_type {
                    RelationMemberType::NodeMember => members.push(Member {
                        item_type: ItemType::Node,
                        id: *node_osm_id_map.entry(member.r#ref.clone()).or_insert(0) as i64,
                        role: member.role.clone(),
                    }),
                    RelationMemberType::WayMember => {
                        if strict && !way_osm_id_map.contains_key(&member.r#ref) {
                            return Err(format!(
                                "Relation member refers to an undefined way {}",
                                member.r#ref
                            ));
                        }
                        members.push(Member {
                            item_type: ItemType::Way,
                            id: *way_osm_id_map.entry(member.r#ref.clone()).or_insert(0) as i64,
                            role: member.role.clone(),
                        });
                    }
                }
            }
            let id = osm_id;
            osm_id += 1;
            objects.push(OsmObject {
                id: id as i64,
                version: 1,
                timestamp: now,
                changeset: 0,
                tags: relation
                    .tags
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
                object: Object::Relation { members },
            });
        }

        objects.sort_by(|a, b| {
            a.item_type()
                .cmp(&b.item_type())
                .then((a.id as u64).cmp(&(b.id as u64)))
                .then(a.version.cmp(&b.version))
        });
        pbf::write_pbf(filename, "valhalla-test-creator", &objects)
            .map_err(|e| format!("{filename}: {e}"))?;
        Ok((node_osm_id_map, way_osm_id_map))
    }

    fn street_names(names: &[proto::StreetName]) -> String {
        names
            .iter()
            .map(|n| n.value.as_str())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// `get_paths`: per route, the `/`-joined names of every edge on the trip.
    pub fn get_paths(result: &proto::Api) -> Vec<Vec<String>> {
        let mut paths = Vec::new();
        for route in result.trip.iter().flat_map(|t| &t.routes) {
            let mut path = Vec::new();
            for leg in &route.legs {
                for node in &leg.node {
                    if let Some(edge) = &node.edge {
                        path.push(street_names(&edge.name));
                    }
                }
            }
            paths.push(path);
        }
        paths
    }

    pub(crate) fn tile_dir(map: &crate::Map) -> String {
        map.config
            .get::<String>("mjolnir.tile_dir")
            .expect("mjolnir.tile_dir")
    }
}

/// `buildtiles(layout, ways, nodes, relations, workdir)` with the default
/// `{"mjolnir.concurrency": "1"}` options and the full pipeline.
pub fn buildtiles(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    workdir: &str,
) -> Map {
    buildtiles_with(
        layout,
        ways,
        nodes,
        relations,
        workdir,
        [("mjolnir.concurrency", "1")],
    )
}

/// `buildtiles(layout, ways, nodes, relations, workdir, config_options)`.
pub fn buildtiles_with<K: AsRef<str>, V: AsRef<str>>(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    workdir: &str,
    config_options: impl IntoIterator<Item = (K, V)>,
) -> Map {
    buildtiles_stages(
        layout,
        ways,
        nodes,
        relations,
        workdir,
        config_options,
        BuildStage::Initialize,
        BuildStage::Validate,
    )
}

/// `buildtiles(layout, ways, nodes, relations, workdir, config_options, start_stage, end_stage)`.
pub fn buildtiles_stages<K: AsRef<str>, V: AsRef<str>>(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    workdir: &str,
    config_options: impl IntoIterator<Item = (K, V)>,
    start_stage: BuildStage,
    end_stage: BuildStage,
) -> Map {
    let config = test_utils::make_config(workdir, config_options, &HashSet::new());
    buildtiles_config(
        layout,
        ways,
        nodes,
        relations,
        &config,
        start_stage,
        end_stage,
    )
}

/// `buildtiles(layout, ways, nodes, relations, config, start_stage, end_stage)`.
pub fn buildtiles_config(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    config: &Config,
    start_stage: BuildStage,
    end_stage: BuildStage,
) -> Map {
    try_buildtiles_config(
        layout,
        ways,
        nodes,
        relations,
        config,
        start_stage,
        end_stage,
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// [`buildtiles_config`] returning the error the C++ version throws.
pub fn try_buildtiles_config(
    layout: &NodeLayout,
    ways: &Ways,
    nodes: &Nodes,
    relations: &Relations,
    config: &Config,
    start_stage: BuildStage,
    end_stage: BuildStage,
) -> Result<Map, String> {
    let mut result = Map {
        config: config.clone(),
        nodes: layout.clone(),
        node_osm_ids: HashMap::new(),
        way_osm_ids: HashMap::new(),
    };
    let workdir = detail::tile_dir(&result);
    if workdir == "/" {
        return Err("Can't use / for tests, as we need to clean it out first".to_owned());
    }

    let pbf_filename = format!("{workdir}/map.pbf");
    if start_stage == BuildStage::Initialize {
        if Path::new(&workdir).exists() {
            std::fs::remove_dir_all(&workdir).map_err(|e| format!("{workdir}: {e}"))?;
        }
        std::fs::create_dir_all(&workdir).map_err(|e| format!("{workdir}: {e}"))?;
        eprintln!("[          ] generating map PBF at {pbf_filename}");
        let (node_ids, way_ids) =
            detail::build_pbf(&result.nodes, ways, nodes, relations, &pbf_filename, true)?;
        result.node_osm_ids = node_ids;
        result.way_osm_ids = way_ids;
    } else if !Path::new(&pbf_filename).exists() {
        return Err(format!(
            "Can't resume from stage {start_stage:?}, no previous partial build in {workdir}"
        ));
    }
    eprintln!("[          ] building tiles in {workdir}");
    mjolnir::build_tile_set::build_tile_set(
        &result.config,
        &[pbf_filename],
        start_stage,
        end_stage,
    )
    .map_err(|e| e.to_string())?;
    Ok(result)
}

/// A directed edge inside its tile, the `const DirectedEdge*` the C++ helpers return: it derefs to
/// the tile's own record, so tile lookups keyed by the edge's address (`IsClosed`,
/// `trafficspeed`, `GetSpeed`) work on it.
#[derive(Clone)]
pub struct TileEdge {
    tile: GraphTilePtr,
    index: usize,
}

impl TileEdge {
    fn new(tile: GraphTilePtr, index: usize) -> Option<Self> {
        (index < tile.directed_edges().len()).then_some(Self { tile, index })
    }

    /// The tile holding the edge.
    pub fn tile(&self) -> &GraphTilePtr {
        &self.tile
    }
}

impl std::ops::Deref for TileEdge {
    type Target = DirectedEdge;

    fn deref(&self) -> &DirectedEdge {
        &self.tile.directed_edges()[self.index]
    }
}

impl std::fmt::Debug for TileEdge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

/// The edge, its id, its opposing edge and that edge's id, as `findEdge` returns them; the edges
/// are `None` when nothing matched.
pub type FoundEdge = (GraphId, Option<TileEdge>, GraphId, Option<TileEdge>);

fn opposing(reader: &GraphReader, forward_edge_id: GraphId, forward: TileEdge) -> FoundEdge {
    let mut reverse_tile = None;
    let reverse_edge_id = reader.get_opposing_edge_id(forward_edge_id, &mut reverse_tile);
    let reverse = reverse_tile.and_then(|t| TileEdge::new(t, reverse_edge_id.id() as usize));
    (forward_edge_id, Some(forward), reverse_edge_id, reverse)
}

/// `findEdge(reader, nodes, way_name, end_node)`: the non-shortcut directed edge named
/// `way_name` that ends at `end_node`, and its opposing edge.
pub fn find_edge(
    reader: &GraphReader,
    nodes: &NodeLayout,
    way_name: &str,
    end_node: &str,
) -> FoundEdge {
    find_edge_with(
        reader,
        nodes,
        way_name,
        end_node,
        GraphId::INVALID,
        0,
        false,
    )
}

/// `findEdge(reader, nodes, way_name, end_node, tile_id, way_id, is_shortcut)`. With an empty
/// `way_name` the edge is matched by `way_id` instead and must be drivable forward.
pub fn find_edge_with(
    reader: &GraphReader,
    nodes: &NodeLayout,
    way_name: &str,
    end_node: &str,
    tile_id: GraphId,
    way_id: u64,
    is_shortcut: bool,
) -> FoundEdge {
    let tileset = if tile_id.is_valid() {
        vec![tile_id]
    } else {
        reader.get_tile_set()
    };
    let end_node_coordinates = detail::to_ll(nodes, end_node);
    for tile_id in tileset {
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        for (i, forward_directed_edge) in tile.directed_edges().iter().enumerate() {
            if forward_directed_edge.is_shortcut() != is_shortcut {
                continue;
            }
            let de_endnode = forward_directed_edge.endnode();
            let mut reverse_tile = Some(tile.clone());
            if !reader.get_graph_tile_reuse(de_endnode, &mut reverse_tile) {
                continue;
            }
            let Ok(de_endnode_coordinates) =
                reverse_tile.as_ref().expect("held").node_ll(de_endnode)
            else {
                continue;
            };
            let threshold = 0.00001;
            if (de_endnode_coordinates.lng() - end_node_coordinates.lng()).abs() >= threshold
                || (de_endnode_coordinates.lat() - end_node_coordinates.lat()).abs() >= threshold
            {
                continue;
            }
            let mut forward_edge_id = tile_id;
            forward_edge_id.set_id(i as u32);
            if way_name.is_empty() {
                if way_id != 0
                    && tile
                        .edgeinfo(forward_directed_edge)
                        .is_ok_and(|ei| ei.wayid() == way_id)
                {
                    if forward_directed_edge.forwardaccess() & u32::from(K_VEHICULAR_ACCESS) == 0 {
                        continue;
                    }
                    return opposing(
                        reader,
                        forward_edge_id,
                        TileEdge {
                            tile: tile.clone(),
                            index: i,
                        },
                    );
                }
            } else if tile
                .get_names(forward_directed_edge)
                .unwrap_or_default()
                .iter()
                .any(|name| name == way_name)
            {
                return opposing(
                    reader,
                    forward_edge_id,
                    TileEdge {
                        tile: tile.clone(),
                        index: i,
                    },
                );
            }
        }
    }
    (GraphId::INVALID, None, GraphId::INVALID, None)
}

/// `findEdgeByNodes`: the edge from `begin_node_name` to `end_node_name`.
pub fn find_edge_by_nodes(
    reader: &GraphReader,
    nodes: &NodeLayout,
    begin_node_name: &str,
    end_node_name: &str,
) -> (GraphId, TileEdge) {
    let end_ll = detail::to_ll(nodes, end_node_name);
    let begin_ll = detail::to_ll(nodes, begin_node_name);
    for tile_id in reader.get_tile_set() {
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        for (i, e) in tile.directed_edges().iter().enumerate() {
            let ll = reader
                .get_graph_tile(e.endnode())
                .and_then(|t| t.node_ll(e.endnode()).ok());
            if !ll.is_some_and(|ll| ll.approximately_equal(&end_ll)) {
                continue;
            }
            let mut edge_id = tile_id;
            edge_id.set_id(i as u32);
            let begin_node_id = reader.edge_startnode(edge_id, &mut None);
            let ll = tile.node_ll(begin_node_id).ok();
            if !ll.is_some_and(|ll| ll.approximately_equal(&begin_ll)) {
                continue;
            }
            return (
                edge_id,
                TileEdge {
                    tile: tile.clone(),
                    index: i,
                },
            );
        }
    }
    panic!("Couldnt not find edge for nodes {begin_node_name}, {end_node_name}");
}

/// `findNode`: the graph node at the named node's location.
pub fn find_node(reader: &GraphReader, nodes: &NodeLayout, node_name: &str) -> GraphId {
    let ll = detail::to_ll(nodes, node_name);
    for tile_id in reader.get_tile_set() {
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        let mut node_id = tile_id;
        while node_id.id() < tile.header().nodecount() {
            if tile
                .node_ll(node_id)
                .is_ok_and(|n| n.approximately_equal(&ll))
            {
                return node_id;
            }
            node_id.increment();
        }
    }
    panic!("Could not find node {node_name}");
}

/// `findWay(map, way_name)`: the `OSMWay` of a named way in a partial build's `ways.bin`.
pub fn find_way(map: &Map, way_name: &str) -> OSMWay {
    let id = map
        .way_osm_ids
        .get(way_name)
        .unwrap_or_else(|| panic!("Could not find way {way_name}"));
    find_way_by_id(map, *id)
}

/// `findWay(map, way_id)`.
pub fn find_way_by_id(map: &Map, way_id: u64) -> OSMWay {
    let ways: Sequence<OSMWay> =
        Sequence::open(&format!("{}/ways.bin", detail::tile_dir(map)), false).expect("ways.bin");
    ways.iter()
        .find(|w| w.way_id() == way_id)
        .unwrap_or_else(|| panic!("Could not find way {way_id}"))
}

/// `findWayNodes(map, node_name)`: every `way_nodes.bin` entry of a named node.
pub fn find_way_nodes(map: &Map, node_name: &str) -> Vec<OSMWayNode> {
    let id = map
        .node_osm_ids
        .get(node_name)
        .unwrap_or_else(|| panic!("Could not find node {node_name}"));
    find_way_nodes_by_id(map, *id)
}

/// `findWayNodes(map, node_id)`.
pub fn find_way_nodes_by_id(map: &Map, node_id: u64) -> Vec<OSMWayNode> {
    let way_nodes: Sequence<OSMWayNode> =
        Sequence::open(&format!("{}/way_nodes.bin", detail::tile_dir(map)), false)
            .expect("way_nodes.bin");
    way_nodes
        .iter()
        .filter(|wn| wn.node.osmid_ == node_id)
        .collect()
}

/// `dump_geojson_graph`: every edge and named node of the map as GeoJSON.
pub fn dump_geojson_graph(graph: &Map) -> String {
    use serde_json::{Value, json};
    let mut features: Vec<Value> = Vec::new();
    let reader = GraphReader::new(&graph.config.get_child("mjolnir").expect("mjolnir"))
        .expect("graph reader");
    for tile_id in reader.get_tile_set() {
        if reader.over_committed() {
            reader.trim();
        }
        let Some(tile) = reader.get_graph_tile(tile_id) else {
            continue;
        };
        for (i, edge) in tile.directed_edges().iter().enumerate() {
            let edge_id = GraphId::new(tile_id.tileid(), tile_id.level(), i as u32);
            let Ok(info) = tile.edgeinfo(edge) else {
                continue;
            };
            let names = info.get_names().unwrap_or_default();
            let opp = reader.get_opposing_edge_id(edge_id, &mut None);
            let (edge_key, opp_key) = if edge.forward() {
                ("edge_id", "opp_edge_id")
            } else {
                ("opp_edge_id", "edge_id")
            };
            let mut properties = serde_json::Map::new();
            properties.insert(edge_key.into(), json!(edge_id.value.to_string()));
            properties.insert(opp_key.into(), json!(opp.value.to_string()));
            properties.insert("names".into(), json!(names));
            properties.insert("is_shortcut".into(), json!(edge.is_shortcut()));
            let coordinates: Vec<Value> = info
                .shape()
                .unwrap_or_default()
                .iter()
                .map(|p| json!([p.lng(), p.lat()]))
                .collect();
            features.push(json!({
                "type": "Feature",
                "properties": properties,
                "geometry": {"type": "LineString", "coordinates": coordinates},
            }));
        }
    }
    for (name, point) in &graph.nodes {
        features.push(json!({
            "type": "Feature",
            "properties": {"name": name},
            "geometry": {"type": "Point", "coordinates": [point.lng(), point.lat()]},
        }));
    }
    let doc = json!({"type": "FeatureCollection", "features": features});
    let mut out = Vec::new();
    let mut ser = serde_json::Serializer::with_formatter(
        &mut out,
        serde_json::ser::PrettyFormatter::with_indent(b"    "),
    );
    serde::Serialize::serialize(&doc, &mut ser).expect("serialize geojson");
    String::from_utf8(out).expect("utf8 json")
}

#[cfg(feature = "actor")]
mod actor;
#[cfg(feature = "actor")]
pub use actor::{
    convert_to_json, do_action, do_action_api, do_action_matrix, do_action_tile,
    do_action_waypoints,
};

pub mod assert {
    #[cfg(feature = "actor")]
    pub use crate::actor::osrm;

    pub mod raw {
        use midgard::pointll::PointLL;
        use proto::directions_leg::maneuver::Type as ManeuverType;

        fn expect_near(actual: f32, expected: f32, margin: f32, what: &str) {
            assert!(
                (actual - expected).abs() <= margin,
                "{what}: {actual} is not within {margin} of {expected}"
            );
        }

        /// `EXPECT_FLOAT_EQ`: within 4 ULPs.
        fn expect_float_eq(actual: f32, expected: f32, what: &str) {
            let biased = |f: f32| {
                let b = f.to_bits();
                if b & 0x8000_0000 == 0 {
                    b | 0x8000_0000
                } else {
                    (!b).wrapping_add(1)
                }
            };
            let (a, e) = (biased(actual), biased(expected));
            let close = !actual.is_nan() && !expected.is_nan() && a.abs_diff(e) <= 4;
            assert!(close, "{what}: {actual} != {expected}");
        }

        /// `expect_maneuvers`: the maneuver types of the single route, all legs.
        pub fn expect_maneuvers(result: &proto::Api, expected_maneuvers: &[ManeuverType]) {
            let routes = result
                .directions
                .as_ref()
                .map_or(&[][..], |d| &d.routes[..]);
            assert_eq!(routes.len(), 1);
            let actual: Vec<ManeuverType> = routes[0]
                .legs
                .iter()
                .flat_map(|l| &l.maneuver)
                .map(proto::directions_leg::Maneuver::r#type)
                .collect();
            assert_eq!(
                actual, expected_maneuvers,
                "Actual maneuvers didn't match expected maneuvers"
            );
        }

        /// `expect_maneuver_begin_path_indexes`.
        pub fn expect_maneuver_begin_path_indexes(result: &proto::Api, expected_indexes: &[u32]) {
            let routes = result
                .directions
                .as_ref()
                .map_or(&[][..], |d| &d.routes[..]);
            assert_eq!(routes.len(), 1);
            let actual: Vec<u32> = routes[0]
                .legs
                .iter()
                .flat_map(|l| &l.maneuver)
                .map(|m| m.begin_path_index)
                .collect();
            assert_eq!(
                actual, expected_indexes,
                "Actual maneuver begin path indexes didn't match expected indexes"
            );
        }

        /// `expect_instructions_at_maneuver_index`.
        pub fn expect_instructions_at_maneuver_index(
            result: &proto::Api,
            maneuver_index: i32,
            expected_text_instruction: &str,
            expected_verbal_succinct_transition_instruction: &str,
            expected_verbal_transition_alert_instruction: &str,
            expected_verbal_pre_transition_instruction: &str,
            expected_verbal_post_transition_instruction: &str,
        ) {
            let routes = result
                .directions
                .as_ref()
                .map_or(&[][..], |d| &d.routes[..]);
            assert_eq!(routes.len(), 1);
            assert_eq!(routes[0].legs.len(), 1);
            let maneuvers = &routes[0].legs[0].maneuver;
            assert!(maneuver_index >= 0 && (maneuver_index as usize) < maneuvers.len());
            let m = &maneuvers[maneuver_index as usize];
            assert_eq!(m.text_instruction, expected_text_instruction);
            assert_eq!(
                m.verbal_succinct_transition_instruction,
                expected_verbal_succinct_transition_instruction
            );
            assert_eq!(
                m.verbal_transition_alert_instruction,
                expected_verbal_transition_alert_instruction
            );
            assert_eq!(
                m.verbal_pre_transition_instruction,
                expected_verbal_pre_transition_instruction
            );
            assert_eq!(
                m.verbal_post_transition_instruction,
                expected_verbal_post_transition_instruction
            );
        }

        /// `expect_path_length`: the trip shape length, the summed edge lengths and the directions
        /// summary length all equal `expected_length_km` (within `error_margin` when non-zero).
        pub fn expect_path_length(result: &proto::Api, expected_length_km: f32, error_margin: f32) {
            let routes = result.trip.as_ref().map_or(&[][..], |t| &t.routes[..]);
            assert_eq!(routes.len(), 1);

            let mut length_m = 0.0f64;
            for route in routes {
                for leg in &route.legs {
                    let points: Vec<PointLL> =
                        midgard::encoded::decode_default(&leg.shape).expect("leg shape");
                    length_m += midgard::util::length(&points);
                }
            }
            if error_margin == 0.0 {
                expect_float_eq(length_m as f32, expected_length_km * 1000.0, "shape length");
            } else {
                expect_near(
                    length_m as f32,
                    expected_length_km * 1000.0,
                    1.0,
                    "shape length",
                );
            }

            let mut length_km = 0.0f64;
            for leg in &routes[0].legs {
                for node in &leg.node {
                    if let Some(edge) = &node.edge {
                        length_km += f64::from(edge.length_km);
                    }
                }
            }
            if error_margin == 0.0 {
                expect_float_eq(length_km as f32, expected_length_km, "edge length");
            } else {
                expect_near(
                    length_km as f32,
                    expected_length_km,
                    error_margin,
                    "edge length",
                );
            }

            let mut length_km = 0.0f64;
            for leg in result
                .directions
                .as_ref()
                .map_or(&[][..], |d| &d.routes[0].legs[..])
            {
                length_km += f64::from(leg.summary.as_ref().map_or(0.0, |s| s.length));
            }
            if error_margin == 0.0 {
                expect_float_eq(length_km as f32, expected_length_km, "summary length");
            } else {
                expect_near(
                    length_km as f32,
                    expected_length_km,
                    error_margin,
                    "summary length",
                );
            }
        }

        /// `expect_eta`: the summed leg summary times.
        pub fn expect_eta(result: &proto::Api, expected_eta_seconds: f32, error_margin: f32) {
            let routes = result.trip.as_ref().map_or(&[][..], |t| &t.routes[..]);
            assert_eq!(routes.len(), 1);
            let mut eta_sec = 0.0f64;
            for leg in result
                .directions
                .as_ref()
                .map_or(&[][..], |d| &d.routes[0].legs[..])
            {
                eta_sec += leg.summary.as_ref().map_or(0.0, |s| s.time);
            }
            if error_margin == 0.0 {
                expect_float_eq(eta_sec as f32, expected_eta_seconds, "eta");
            } else {
                expect_near(eta_sec as f32, expected_eta_seconds, error_margin, "eta");
            }
        }

        /// `expect_path`: the edge names of the single route.
        pub fn expect_path<S: AsRef<str>>(
            result: &proto::Api,
            expected_names: &[S],
            message: &str,
        ) {
            let routes = result.trip.as_ref().map_or(&[][..], |t| &t.routes[..]);
            assert_eq!(routes.len(), 1);
            let actual = crate::detail::get_paths(result).swap_remove(0);
            let expected: Vec<&str> = expected_names.iter().map(AsRef::as_ref).collect();
            assert_eq!(
                actual, expected,
                "Actual path didn't match expected path. {message}"
            );
        }
    }
}
