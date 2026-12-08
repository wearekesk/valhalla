//! Port of `valhalla/mjolnir/graphbuilder.h` / `src/mjolnir/graphbuilder.cc`: edges and nodes
//! from the parsed ways (`BuildEdges`) and the local level tiles (`Build`).
//!
//! Tiles are built in parallel (rayon), each tile from read-only inputs into its own file, so
//! the output bytes do not depend on the thread count.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Mutex;

use baldr::edge_info::LinguisticTextHeader;
use baldr::graphconstants::K_MAX_TURN_RESTRICTION_EDGES;
use baldr::graphconstants::RestrictionType;
use baldr::graphconstants::{
    CycleLane, IntersectionType, K_AUTO_ACCESS, K_MAX_DENSITY, K_MAX_INTERNAL_LENGTH, K_MCN,
    K_NO_ELEVATION_DATA, Language, NodeType, PronunciationAlphabet, RoadClass, TaggedValue, Use,
};
use baldr::sign::SignType;
use baldr::turn_lanes::TurnLanes;
use baldr::{AccessRestriction, GraphId, LaneConnectivity, NodeInfo, SignInfo, TileHierarchy};
use config::Config;
use midgard::sequence::MemAdvice;
use midgard::{MemMap, PointLL, Sequence, Tiles};
use rayon::prelude::*;

use crate::admin::{
    Aabb, AdminBuilder, AdminSource, LanguagePolyIndex, PolyMap, get_admin_info, get_multi_poly_id,
    get_multi_poly_id_with_admins, get_multi_poly_indexes, get_time_zones, open_admin_source,
};
use crate::dataquality::DataQuality;
use crate::directededgebuilder::{DirectedEdgeArgs, build_directed_edge};
use crate::error::{MjolnirError, Result};
use crate::ferry_connections::reclassify_ferry_connections;
use crate::graphtilebuilder::GraphTileBuilder;
use crate::linkclassification::reclassify_links;
use crate::node_expander::{Edge, Node, collect_node_edges};
use crate::osmdata::{OSMData, OSMWayNode, OSMWayNodeShape};
use crate::osmlinguistic::{DiffType, OSMLinguisticType};
use crate::osmnode::OSMNode;
use crate::osmnodelinguistic::OSMNodeLinguistic;
use crate::osmrestriction::OSMRestriction;
use crate::osmway::{LinguisticMap, OSMWay};
use crate::uniquenames::UniqueNames;
use crate::util::{
    BuildStats, Counter, K_MINOR, K_STOP_SIGN, K_YIELD_SIGN, compute_curvature, get_tag_tokens,
};

pub use crate::refs::get_ref;

/// `GetSortKey`: key used to sort nodes spatially within a tile.
pub fn get_sort_key(node: &OSMNode, tiling: &Tiles<PointLL>) -> u32 {
    let ll = node.latlng();
    let tile_id = tiling.tile_id(&ll);
    if tile_id < 0 {
        tracing::error!("GetSortKey: Invalid tile id, node osm id = {}", node.osmid_);
        return 0;
    }
    crate::hilbert::tile_hilbert_index(&ll, tiling, tile_id)
}

fn p(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn hardware_concurrency() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

/// `Node` ordering used by `SortGraph`.
fn node_less(a: &Node, b: &Node) -> bool {
    if a.graph_id == b.graph_id {
        if a.sort_key == b.sort_key {
            a.node.osmid_ < b.node.osmid_
        } else {
            a.sort_key < b.sort_key
        }
    } else {
        a.graph_id < b.graph_id
    }
}

/// `sequence::sort`: when everything fits one sort buffer the C++ is a plain `std::sort`, which
/// is reproduced exactly (ties keep the libstdc++ order); larger files use the chunked sort.
fn sequence_sort<T: bytemuck::Pod + Send + Sync>(
    file: &Path,
    less: impl Fn(&T, &T) -> bool + Sync,
    concurrency: usize,
) -> Result<()> {
    let buffer_size = (1024 * 1024 * 512 / std::mem::size_of::<T>()).max(1);
    let count = std::fs::metadata(file)
        .map_err(|e| MjolnirError::io(p(file), e))?
        .len() as usize
        / std::mem::size_of::<T>();
    if count == 0 {
        return Ok(());
    }
    if buffer_size >= count {
        let mut map = MemMap::<T>::open(&p(file), count, MemAdvice::Normal, false)?;
        crate::cxx::sort_by_less(map.as_mut_slice(), less);
        return Ok(());
    }
    let mut seq = Sequence::<T>::open(&p(file), false)?;
    seq.sort(less, concurrency, buffer_size)?;
    Ok(())
}

/// `SortGraph`: sort nodes by tile then spatially, assign node ids and point edges at them.
fn sort_graph(
    nodes_file: &Path,
    edges_file: &Path,
    concurrency: u32,
) -> Result<BTreeMap<GraphId, usize>> {
    tracing::info!("Sorting graph...");
    sequence_sort::<Node>(nodes_file, node_less, concurrency as usize)?;

    let starts_file = edges_file.with_file_name(format!(
        "{}.starts.tmp",
        edges_file
            .file_name()
            .map_or_default(|f| f.to_string_lossy().into_owned())
    ));
    let ends_file = edges_file.with_file_name(format!(
        "{}.ends.tmp",
        edges_file
            .file_name()
            .map_or_default(|f| f.to_string_lossy().into_owned())
    ));
    let mut tiles: BTreeMap<GraphId, usize> = BTreeMap::new();
    let mut node_count = 0usize;
    {
        let mut nodes = Sequence::<Node>::open(&p(nodes_file), false)?;
        let mut starts = Sequence::<[u32; 2]>::open(&p(&starts_file), true)?;
        let mut ends = Sequence::<[u32; 2]>::open(&p(&ends_file), true)?;
        let mut run_index = 0u32;
        let mut node_index = 0u32;
        let mut last_node = Node::default();
        let mut last_tile = GraphId::default();
        let mut err: Option<MjolnirError> = None;
        nodes.transform(|node| {
            if node_index == 0 || node.graph_id != last_tile {
                tiles.insert(node.graph_id, node_index as usize);
                last_tile = node.graph_id;
                node.graph_id.set_id(0);
                run_index = node_index;
                node_count += 1;
            } else if last_node.node.osmid_ != node.node.osmid_ {
                node.graph_id.set_id(last_node.graph_id.id() + 1);
                run_index = node_index;
                node_count += 1;
            } else {
                node.graph_id.set_id(last_node.graph_id.id());
            }
            if node.is_start()
                && let Err(e) = starts.push_back([node.start_of, run_index])
            {
                err.get_or_insert(e.into());
            }
            if node.is_end()
                && let Err(e) = ends.push_back([node.end_of, run_index])
            {
                err.get_or_insert(e.into());
            }
            last_node = *node;
            node_index += 1;
        })?;
        if let Some(e) = err {
            return Err(e);
        }
        starts.flush()?;
        ends.flush()?;
    }
    tracing::info!("Nodes processed. Sorting begin and end nodes by edge.");
    let by_edge = |a: &[u32; 2], b: &[u32; 2]| a[0] < b[0];
    sequence_sort::<[u32; 2]>(&starts_file, by_edge, concurrency as usize)?;
    sequence_sort::<[u32; 2]>(&ends_file, by_edge, concurrency as usize)?;
    {
        let starts = Sequence::<[u32; 2]>::open(&p(&starts_file), false)?;
        let ends = Sequence::<[u32; 2]>::open(&p(&ends_file), false)?;
        let mut edges = Sequence::<Edge>::open(&p(edges_file), false)?;
        tracing::info!("Sorting begin and end nodes done. Populating edges...");
        let n = starts.size().min(ends.size());
        for i in 0..n {
            let s = starts.get(i);
            let e = ends.get(i);
            let mut edge = edges.get(s[0] as usize);
            edge.sourcenode_ = s[1];
            edge.targetnode_ = e[1];
            edges.set(s[0] as usize, edge);
        }
        edges.flush()?;
    }
    let _ = std::fs::remove_file(&starts_file);
    let _ = std::fs::remove_file(&ends_file);
    tracing::info!("Finished with {node_count} graph nodes");
    Ok(tiles)
}

/// `BuildEdgeShapes`: the coordinates (and optionally node ids) of every way node, entry for
/// entry, in files small enough to stay cached under random reads.
fn build_edge_shapes(
    way_nodes_file: &Path,
    edge_shapes_file: &Path,
    edge_node_ids_file: &Path,
    keep_node_ids: bool,
) -> Result<()> {
    let size = std::fs::metadata(way_nodes_file)
        .map_err(|e| MjolnirError::io(p(way_nodes_file), e))?
        .len();
    let count = size as usize / std::mem::size_of::<OSMWayNode>();
    if count == 0 {
        return Ok(());
    }
    tracing::info!("Building edge shapes from {count} way nodes...");
    let way_nodes =
        MemMap::<OSMWayNode>::open(&p(way_nodes_file), count, MemAdvice::Sequential, true)?;
    let mut shapes = MemMap::<OSMWayNodeShape>::new();
    shapes.create(&p(edge_shapes_file), count, MemAdvice::Normal)?;
    let src = way_nodes.as_slice();
    shapes
        .as_mut_slice()
        .par_iter_mut()
        .zip(src.par_iter())
        .for_each(|(s, wn)| {
            *s = OSMWayNodeShape {
                lng7: wn.node.lng7_,
                lat7: wn.node.lat7_,
            };
        });
    if keep_node_ids {
        let mut ids = MemMap::<u64>::new();
        ids.create(&p(edge_node_ids_file), count, MemAdvice::Normal)?;
        ids.as_mut_slice()
            .par_iter_mut()
            .zip(src.par_iter())
            .for_each(|(id, wn)| {
                *id = if wn.node.synthetic() {
                    0
                } else {
                    wn.node.osmid_
                };
            });
    }
    Ok(())
}

/// `ConstructEdges`: split ways into edges at intersections and emit their end nodes.
fn construct_edges(
    ways_file: &Path,
    way_nodes_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
    graph_id_predicate: &dyn Fn(&OSMNode) -> GraphId,
    sort_key_predicate: &dyn Fn(&OSMNode) -> u32,
    infer_turn_channels: bool,
) -> Result<()> {
    tracing::info!("Creating graph edges from ways...");
    let ways = Sequence::<OSMWay>::open(&p(ways_file), false)?;
    let way_nodes = Sequence::<OSMWayNode>::open(&p(way_nodes_file), false)?;
    let mut edges = Sequence::<Edge>::open(&p(edges_file), true)?;
    let mut nodes = Sequence::<Node>::open(&p(nodes_file), true)?;
    let length =
        |idx1: usize, node2: &OSMNode| way_nodes.get(idx1).node.latlng().distance(&node2.latlng());

    let n_way_nodes = way_nodes.size();
    let mut current = 0usize;
    while current < n_way_nodes {
        let mut way_node = way_nodes.get(current);
        let way = ways.get(way_node.way_index as usize);
        let first = current;
        let last = first + way.node_count() as usize - way_node.way_shape_node_index as usize - 1;

        if way.area() {
            current = last + 1;
            continue;
        }

        let mut valid = true;
        for ni in current..=last {
            let wn = way_nodes.get(ni).node;
            if !wn.latlng().is_valid() {
                tracing::debug!(
                    "Node {} in way {} has not had coordinates initialized",
                    wn.osmid_,
                    way.way_id()
                );
                BuildStats::get().increment(Counter::FailedNodeInitialization);
                valid = false;
            }
        }
        if !valid {
            current = last + 1;
            continue;
        }

        let mut prev_edge = Edge::new(0, 0);
        let mut edge = Edge::make_edge(
            way_node.way_index,
            current as u32,
            &way,
            infer_turn_channels,
        );
        edge.set_way_begin(way_node.way_shape_node_index == 0);

        way_node.node.set_link_edge(way.link());
        way_node
            .node
            .set_non_link_edge(!way.link() && (way.auto_forward() || way.auto_backward()));
        nodes.push_back(Node::new(
            way_node.node,
            edges.size() as u32,
            u32::MAX,
            graph_id_predicate(&way_node.node),
            sort_key_predicate(&way_node.node),
        ))?;

        while current < n_way_nodes {
            current += 1;
            way_node = way_nodes.get(current);
            edge.set_llcount(edge.llcount() + 1);

            if way_node.node.intersection() {
                edge.set_shortlink(
                    way.link()
                        && length(edge.llindex_ as usize, &way_node.node)
                            < f64::from(K_MAX_INTERNAL_LENGTH),
                );
                way_node.node.set_link_edge(way.link());
                way_node
                    .node
                    .set_non_link_edge(!way.link() && (way.auto_forward() || way.auto_backward()));
                let end_of = (edges.size() + usize::from(prev_edge.is_valid())) as u32;
                nodes.push_back(Node::new(
                    way_node.node,
                    u32::MAX,
                    end_of,
                    graph_id_predicate(&way_node.node),
                    sort_key_predicate(&way_node.node),
                ))?;
                edge.set_way_end(current == last);
                if prev_edge.is_valid() {
                    edges.push_back(prev_edge)?;
                }
                prev_edge = edge;

                let mut doubled_back = false;
                while current != last && way_node.node.flat_loop() {
                    let next = way_nodes.get(current + 1);
                    if !next.node.flat_loop() {
                        break;
                    }
                    way_node = next;
                    current += 1;
                    doubled_back = current != last;
                }

                if current == last || doubled_back {
                    edges.push_back(prev_edge)?;
                    current += usize::from(!doubled_back);
                    break;
                }
                edge = Edge::make_edge(
                    way_node.way_index,
                    current as u32,
                    &way,
                    infer_turn_channels,
                );
                let last_idx = nodes.size() - 1;
                let mut node = nodes.get(last_idx);
                node.start_of = (edges.size() + 1) as u32;
                nodes.set(last_idx, node);
                if way.multiple_levels() {
                    tracing::debug!(
                        "Multilevel Way [ID:{}] - Additional edge created",
                        way.way_id()
                    );
                }
            } else if way_node.node.traffic_signal() {
                edge.set_traffic_signal(true);
                edge.set_forward_signal(way_node.node.forward_signal());
                edge.set_backward_signal(way_node.node.backward_signal());
            } else if way_node.node.stop_sign() {
                edge.set_stop_sign(true);
                edge.set_direction(way_node.node.direction());
                edge.set_forward_stop(way_node.node.forward_stop());
                edge.set_backward_stop(way_node.node.backward_stop());
            } else if way_node.node.yield_sign() {
                edge.set_yield_sign(true);
                edge.set_direction(way_node.node.direction());
                edge.set_forward_yield(way_node.node.forward_yield());
                edge.set_backward_yield(way_node.node.backward_yield());
            }
        }
    }
    edges.flush()?;
    nodes.flush()?;
    tracing::info!("Finished with {} graph edges", edges.size());
    Ok(())
}

/// The read-only inputs of one tile building thread.
struct TileInputs {
    ways: Sequence<OSMWay>,
    edge_shapes: Sequence<OSMWayNodeShape>,
    edge_node_ids: Option<Sequence<u64>>,
    edges: Sequence<Edge>,
    nodes: Sequence<Node>,
    cr_from: Sequence<OSMRestriction>,
    cr_to: Sequence<OSMRestriction>,
    linguistic_node: Sequence<OSMNodeLinguistic>,
}

/// `CreateSimpleTurnRestriction`.
fn create_simple_turn_restriction(
    wayid: u64,
    endnode: usize,
    inp: &TileInputs,
    osmdata: &OSMData,
) -> u32 {
    let res = osmdata.restrictions.equal_range(wayid);
    if res.is_empty() {
        return 0;
    }
    let node = inp.nodes.get(endnode);
    // libstdc++ unordered_multimap yields equal keys newest first
    let trs: Vec<&OSMRestriction> = res
        .iter()
        .rev()
        .filter(|r| r.via() == node.node.osmid_)
        .collect();
    if trs.is_empty() {
        return 0;
    }
    let bundle = collect_node_edges(endnode, &inp.nodes, &inp.edges);
    let wayids: Vec<u64> = bundle
        .node_edges
        .iter()
        .map(|(e, _)| inp.ways.get(e.wayindex_ as usize).osmwayid_)
        .collect();
    let mut mask = 0u32;
    for tr in trs {
        match tr.type_() {
            RestrictionType::NoLeftTurn
            | RestrictionType::NoRightTurn
            | RestrictionType::NoStraightOn
            | RestrictionType::NoUTurn
            | RestrictionType::NoEntry
            | RestrictionType::NoExit
            | RestrictionType::NoTurn => {
                if let Some(idx) = wayids.iter().position(|&w| w == tr.to()) {
                    mask |= 1u32.wrapping_shl(idx as u32);
                }
            }
            RestrictionType::OnlyRightTurn
            | RestrictionType::OnlyLeftTurn
            | RestrictionType::OnlyStraightOn => {
                for (idx, &w) in wayids.iter().enumerate() {
                    if w != tr.to() {
                        mask |= 1u32.wrapping_shl(idx as u32);
                    }
                }
            }
            _ => {}
        }
    }
    if mask >= (1u32 << K_MAX_TURN_RESTRICTION_EDGES) {
        tracing::debug!("Simple turn restrictions mask exceeds allowable limit on wayid: {wayid}");
        BuildStats::get().increment(Counter::ExceededTurnRestrictionMask);
    }
    mask
}

/// `AddAccessRestrictions`: returns the modes with access restrictions on this edge.
fn add_access_restrictions(
    edgeid: u32,
    wayid: u64,
    osmdata: &OSMData,
    forward: bool,
    graphtile: &mut GraphTileBuilder,
) -> u32 {
    use crate::osmaccessrestriction::AccessRestrictionDirection as D;
    let mut modes = 0u32;
    for r in osmdata.access_restrictions.equal_range(wayid).iter().rev() {
        let direction = r.direction();
        if direction == D::Both
            || (forward && direction == D::Forward)
            || (!forward && direction == D::Backward)
        {
            graphtile.add_access_restriction(AccessRestriction::new(
                edgeid,
                r.type_(),
                u32::from(r.modes()),
                r.value(),
                r.except_destination(),
            ));
            modes |= u32::from(r.modes());
        }
    }
    modes
}

/// `ComputeFerrySpeeds`: one speed per ferry way that has a duration.
fn compute_ferry_speeds(ways_file: &Path, way_nodes_file: &Path) -> Result<HashMap<u64, u32>> {
    let ways = Sequence::<OSMWay>::open(&p(ways_file), false)?;
    let way_nodes = Sequence::<OSMWayNode>::open(&p(way_nodes_file), false)?;
    let mut ferry_speeds = HashMap::new();
    let mut wn_index = 0usize;
    let n_wn = way_nodes.size();
    for way_index in 0..ways.size() {
        let way = ways.get(way_index);
        if !(way.ferry() && way.duration_ != 0) {
            continue;
        }
        let mut prev = PointLL::default();
        while wn_index < n_wn {
            let wn = way_nodes.get(wn_index);
            if (wn.way_index as usize) < way_index {
                let current_way_index = wn.way_index as usize;
                wn_index += (way_index - current_way_index - 1) * 2 + 1;
            } else {
                prev = wn.node.latlng();
                wn_index += 1;
                break;
            }
        }
        let mut length = 0.0f64;
        while wn_index < n_wn {
            let wn = way_nodes.get(wn_index);
            if wn.way_index as usize != way_index {
                break;
            }
            let curr = wn.node.latlng();
            length += prev.distance(&curr);
            prev = curr;
            wn_index += 1;
        }
        let speed = ((length * 3.6) / f64::from(way.duration_)) as u32;
        ferry_speeds
            .entry(way.way_id())
            .or_insert(if speed == 0 { 1 } else { speed });
    }
    Ok(ferry_speeds)
}

impl AdminBuilder for GraphTileBuilder {
    fn add_admin(
        &mut self,
        country_name: &str,
        state_name: &str,
        country_iso: &str,
        state_iso: &str,
    ) -> u32 {
        GraphTileBuilder::add_admin(self, country_name, state_name, country_iso, state_iso)
    }
    fn admin_has_state(&self, index: u32) -> bool {
        self.admins_builder(index as usize)
            .is_ok_and(|a| a.state_offset() != 0)
    }
}

fn linguistic_header(lang: u8, length: u8, alphabet: u8, name_index: u8) -> [u8; 3] {
    let mut h = LinguisticTextHeader::default();
    h.set_language(lang);
    h.set_length(length);
    h.set_phonetic_alphabet(alphabet);
    h.set_name_index(name_index);
    h.stored_bytes()
}

/// Pronunciation tokens and their languages for the four phonetic alphabets.
#[derive(Debug, Default, Clone)]
pub struct PronunciationTokens {
    pub ipa_tokens: Vec<String>,
    pub ipa_langs: Vec<Language>,
    pub nt_sampa_tokens: Vec<String>,
    pub nt_sampa_langs: Vec<Language>,
    pub katakana_tokens: Vec<String>,
    pub katakana_langs: Vec<Language>,
    pub jeita_tokens: Vec<String>,
    pub jeita_langs: Vec<Language>,
}

impl PronunciationTokens {
    fn any(&self) -> bool {
        !self.ipa_tokens.is_empty()
            || !self.nt_sampa_tokens.is_empty()
            || !self.katakana_tokens.is_empty()
            || !self.jeita_tokens.is_empty()
    }
}

/// `GetPronunciationTokens`.
#[allow(clippy::too_many_arguments)]
pub fn get_pronunciation_tokens(
    uniquenames: &UniqueNames,
    default_languages: &[(String, bool)],
    ipa_index: u32,
    ipa_lang_index: u32,
    nt_sampa_index: u32,
    nt_sampa_lang_index: u32,
    katakana_index: u32,
    katakana_lang_index: u32,
    jeita_index: u32,
    jeita_lang_index: u32,
) -> PronunciationTokens {
    let mut t = PronunciationTokens::default();
    let process = |idx: u32, lang_idx: u32, tokens: &mut Vec<String>, langs: &mut Vec<Language>| {
        if idx != 0 {
            OSMWay::process_names_pronunciations(
                uniquenames,
                default_languages,
                idx,
                lang_idx,
                tokens,
                langs,
                false,
                true,
            );
        }
    };
    process(
        ipa_index,
        ipa_lang_index,
        &mut t.ipa_tokens,
        &mut t.ipa_langs,
    );
    process(
        nt_sampa_index,
        nt_sampa_lang_index,
        &mut t.nt_sampa_tokens,
        &mut t.nt_sampa_langs,
    );
    process(
        katakana_index,
        katakana_lang_index,
        &mut t.katakana_tokens,
        &mut t.katakana_langs,
    );
    process(
        jeita_index,
        jeita_lang_index,
        &mut t.jeita_tokens,
        &mut t.jeita_langs,
    );
    t
}

/// `AddLanguage`.
pub fn add_language(index: usize, lang: Language, linguistics: &mut Vec<Vec<u8>>) {
    if lang != Language::None {
        linguistics.push(
            linguistic_header(lang.0, 0, PronunciationAlphabet::None.0, index as u8).to_vec(),
        );
    }
}

/// `AddPronunciationsWithLang`.
#[allow(clippy::too_many_arguments)]
pub fn add_pronunciations_with_lang(
    pronunciations: &mut Vec<Vec<u8>>,
    lang_map: &mut BTreeMap<usize, Language>,
    verbal_type: PronunciationAlphabet,
    pronunciation_tokens: &[String],
    pronunciation_langs: &[Language],
    token_langs: &[Language],
    token_size: usize,
    key: usize,
) {
    let get_pronunciations = |index_map: &BTreeMap<usize, usize>| -> Vec<Vec<u8>> {
        let mut language = Language::None.0;
        let mut length = 0u8;
        let mut alphabet = verbal_type.0;
        let mut name_index = (key as u8) & 0xF;
        let mut out = Vec::new();
        for (i, t) in pronunciation_tokens.iter().enumerate() {
            if !index_map.is_empty() {
                match index_map.get(&i) {
                    Some(&v) => name_index = (v as u8) & 0xF,
                    None => continue,
                }
            }
            if t.is_empty() {
                if pronunciation_langs.is_empty() {
                    continue;
                }
                language = pronunciation_langs[i].0;
                length = 0;
                alphabet = PronunciationAlphabet::None.0;
                out.push(linguistic_header(language, length, alphabet, name_index).to_vec());
            } else {
                alphabet = verbal_type.0;
                length = t.len() as u8;
                language = if pronunciation_langs.is_empty() {
                    Language::None.0
                } else {
                    pronunciation_langs[i].0
                };
                let mut v = linguistic_header(language, length, alphabet, name_index).to_vec();
                v.extend_from_slice(t.as_bytes());
                out.push(v);
            }
            if index_map.is_empty() {
                name_index = (name_index + 1) & 0xF;
            }
        }
        let _ = (language, length, alphabet);
        out
    };

    let mut process = false;
    let mut found = false;
    let mut index_map: BTreeMap<usize, usize> = BTreeMap::new();
    let mut k = key;
    if (pronunciation_langs.is_empty() && token_langs.is_empty())
        || (!pronunciation_langs.is_empty()
            && token_langs.is_empty()
            && pronunciation_langs.len() <= token_size)
    {
        process = true;
    } else {
        for &token_lang in token_langs {
            for (j, &pl) in pronunciation_langs.iter().enumerate() {
                if token_lang == pl {
                    if index_map.contains_key(&j) {
                        continue;
                    }
                    index_map.insert(j, k);
                    k += 1;
                    process = true;
                    found = true;
                    break;
                }
            }
            if !found {
                lang_map.entry(k).or_insert(token_lang);
                k += 1;
            }
            found = false;
        }
    }
    if process {
        pronunciations.extend(get_pronunciations(&index_map));
    }
}

/// `BuildPronunciations`.
pub fn build_pronunciations(
    t: &PronunciationTokens,
    token_langs: &[Language],
    token_size: usize,
    key: usize,
    pronunciations: &mut Vec<Vec<u8>>,
    lang_map: &mut BTreeMap<usize, Language>,
) {
    let sets = [
        (&t.ipa_tokens, &t.ipa_langs, PronunciationAlphabet::Ipa),
        (
            &t.nt_sampa_tokens,
            &t.nt_sampa_langs,
            PronunciationAlphabet::NtSampa,
        ),
        (
            &t.katakana_tokens,
            &t.katakana_langs,
            PronunciationAlphabet::Katakana,
        ),
        (
            &t.jeita_tokens,
            &t.jeita_langs,
            PronunciationAlphabet::Jeita,
        ),
    ];
    for (tokens, langs, alphabet) in sets {
        if !tokens.is_empty() {
            add_pronunciations_with_lang(
                pronunciations,
                lang_map,
                alphabet,
                tokens,
                langs,
                token_langs,
                token_size,
                key,
            );
        }
    }
}

/// `CreateSignInfoList`: exit, guide and guidance view signs of an edge leaving `node` on `way`.
/// Returns whether guide signs or guidance views were added.
#[allow(
    clippy::too_many_arguments,
    clippy::fn_params_excessive_bools,
    clippy::explicit_counter_loop
)]
pub fn create_sign_info_list(
    node: &OSMNode,
    way: &OSMWay,
    pronunciation_map: &LinguisticMap,
    lang_map: &LinguisticMap,
    osmdata: &OSMData,
    default_languages: &[(String, bool)],
    linguistic_node: &Sequence<OSMNodeLinguistic>,
    exit_list: &mut Vec<SignInfo>,
    linguistics: &mut Vec<Vec<u8>>,
    fork: bool,
    forward: bool,
    ramp: bool,
    tc: bool,
) -> bool {
    let mut has_guide = false;
    let mut tokens = PronunciationTokens::default();
    let is_branch_or_toward = tc || (!ramp && !fork);
    let mut sign_type = SignType::ExitNumber;

    let pron_idx = |t: u8, a: u8| pronunciation_map.get(&(t, a)).copied().unwrap_or(0);
    let lang_idx = |t: u8, a: u8| lang_map.get(&(t, a)).copied().unwrap_or(0);
    let ipa = PronunciationAlphabet::Ipa.0;
    let nt_sampa = PronunciationAlphabet::NtSampa.0;
    let katakana = PronunciationAlphabet::Katakana.0;
    let jeita = PronunciationAlphabet::Jeita.0;

    let way_pronunciations = |t: u8, tokens: &mut PronunciationTokens| -> bool {
        *tokens = get_pronunciation_tokens(
            &osmdata.name_offset_map,
            default_languages,
            pron_idx(t, ipa),
            lang_idx(t, ipa),
            pron_idx(t, nt_sampa),
            lang_idx(t, nt_sampa),
            pron_idx(t, katakana),
            lang_idx(t, katakana),
            pron_idx(t, jeita),
            lang_idx(t, jeita),
        );
        tokens.any()
    };

    let add_sign_info = |refs: &[String],
                         sign_langs: &[Language],
                         ty: SignType,
                         is_route_number: bool,
                         phoneme: bool,
                         tokens: &PronunciationTokens,
                         exit_list: &mut Vec<SignInfo>,
                         linguistics: &mut Vec<Vec<u8>>| {
        let mut phoneme_count: u32 = 0;
        let mut add_phoneme = phoneme;
        let mut phoneme_start_index = 0usize;
        let mut key = exit_list.len();
        let mut lmap: BTreeMap<usize, Language> = BTreeMap::new();
        if add_phoneme {
            phoneme_start_index = linguistics.len();
            build_pronunciations(tokens, sign_langs, refs.len(), key, linguistics, &mut lmap);
            phoneme_count = (linguistics.len() - phoneme_start_index) as u32;
            if phoneme_count == 0 {
                add_phoneme = false;
            }
        }
        for (i, r) in refs.iter().enumerate() {
            if !lmap.is_empty() {
                if let Some(&l) = lmap.get(&key) {
                    add_language(key, l, linguistics);
                    phoneme_count = (linguistics.len() - phoneme_start_index) as u32;
                }
            } else if i < sign_langs.len() && !add_phoneme {
                phoneme_start_index = linguistics.len();
                add_language(key, sign_langs[i], linguistics);
                phoneme_count = (linguistics.len() - phoneme_start_index) as u32;
            }
            key += 1;
            if phoneme_count == 0 {
                phoneme_start_index = 0;
            }
            exit_list.push(SignInfo::new(
                ty,
                is_route_number,
                false,
                phoneme_count != 0,
                phoneme_start_index as u32,
                phoneme_count,
                r.clone(),
            ));
        }
    };

    let mut sign_names: Vec<String> = Vec::new();
    let mut sign_langs: Vec<Language> = Vec::new();
    let mut has_phoneme = false;
    let ling_of = |node: &OSMNode| -> OSMNodeLinguistic {
        if node.linguistic_info_index() != 0 {
            linguistic_node.get(node.linguistic_info_index() as usize)
        } else {
            OSMNodeLinguistic::default()
        }
    };
    let process =
        |names: &UniqueNames, idx: u32, lang: u32, sn: &mut Vec<String>, sl: &mut Vec<Language>| {
            OSMWay::process_names_pronunciations(
                names,
                default_languages,
                idx,
                lang,
                sn,
                sl,
                false,
                false,
            );
        };

    // NUMBER
    if way.junction_ref_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.junction_ref_index_,
            way.junction_ref_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        has_phoneme = way_pronunciations(OSMLinguisticType::JunctionRef as u8, &mut tokens);
    } else if node.has_ref() && !fork && ramp {
        let ling = ling_of(node);
        process(
            &osmdata.node_names,
            node.ref_index(),
            ling.ref_lang_index(),
            &mut sign_names,
            &mut sign_langs,
        );
        tokens = get_pronunciation_tokens(
            &osmdata.node_names,
            default_languages,
            ling.ref_pronunciation_ipa_index(),
            ling.ref_pronunciation_ipa_lang_index(),
            ling.ref_pronunciation_nt_sampa_index(),
            ling.ref_pronunciation_nt_sampa_lang_index(),
            ling.ref_pronunciation_katakana_index(),
            ling.ref_pronunciation_katakana_lang_index(),
            ling.ref_pronunciation_jeita_index(),
            ling.ref_pronunciation_jeita_lang_index(),
        );
        has_phoneme = tokens.any();
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        SignType::ExitNumber,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    // BRANCH
    let mut has_branch = false;
    if way.destination_ref_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.destination_ref_index_,
            way.destination_ref_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = if is_branch_or_toward {
            SignType::GuideBranch
        } else {
            SignType::ExitBranch
        };
        has_branch = true;
        has_guide = is_branch_or_toward;
        has_phoneme = way_pronunciations(OSMLinguisticType::DestinationRef as u8, &mut tokens);
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        true,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    if way.destination_street_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.destination_street_index_,
            way.destination_street_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = if is_branch_or_toward {
            SignType::GuideBranch
        } else {
            SignType::ExitBranch
        };
        has_branch = true;
        has_guide = is_branch_or_toward;
        has_phoneme = way_pronunciations(OSMLinguisticType::DestinationStreet as u8, &mut tokens);
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    // TOWARD
    let mut has_toward = false;
    if way.destination_ref_to_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.destination_ref_to_index_,
            way.destination_ref_to_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = if is_branch_or_toward {
            SignType::GuideToward
        } else {
            SignType::ExitToward
        };
        has_toward = true;
        has_guide = is_branch_or_toward;
        has_phoneme = way_pronunciations(OSMLinguisticType::DestinationRefTo as u8, &mut tokens);
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        true,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    if way.destination_street_to_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.destination_street_to_index_,
            way.destination_street_to_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = if is_branch_or_toward {
            SignType::GuideToward
        } else {
            SignType::ExitToward
        };
        has_toward = true;
        has_guide = is_branch_or_toward;
        has_phoneme = way_pronunciations(OSMLinguisticType::DestinationStreetTo as u8, &mut tokens);
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    if way.destination_index_ != 0
        || (forward && way.destination_forward_index_ != 0)
        || (!forward && way.destination_backward_index_ != 0)
    {
        let index = if way.destination_index_ != 0 {
            way.destination_index_
        } else if forward {
            way.destination_forward_index_
        } else {
            way.destination_backward_index_
        };
        let lang_index = if way.destination_lang_index_ != 0 {
            way.destination_lang_index_
        } else if forward {
            way.destination_forward_lang_index_
        } else {
            way.destination_backward_lang_index_
        };
        process(
            &osmdata.name_offset_map,
            index,
            lang_index,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = if is_branch_or_toward {
            SignType::GuideToward
        } else {
            SignType::ExitToward
        };
        has_toward = true;
        has_guide = is_branch_or_toward;
        let td = OSMLinguisticType::Destination as u8;
        let tf = OSMLinguisticType::DestinationForward as u8;
        let tb = OSMLinguisticType::DestinationBackward as u8;
        let pick = |f: &dyn Fn(u8, u8) -> u32, a: u8| -> u32 {
            let i = f(td, a);
            if i != 0 {
                i
            } else if forward {
                f(tf, a)
            } else {
                f(tb, a)
            }
        };
        tokens = get_pronunciation_tokens(
            &osmdata.name_offset_map,
            default_languages,
            pick(&pron_idx, ipa),
            pick(&lang_idx, ipa),
            pick(&pron_idx, nt_sampa),
            pick(&lang_idx, nt_sampa),
            pick(&pron_idx, katakana),
            pick(&lang_idx, katakana),
            pick(&pron_idx, jeita),
            pick(&lang_idx, jeita),
        );
        has_phoneme = tokens.any();
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    // EXIT TO (only without branch or toward info, no pronunciations)
    if !has_branch && !has_toward && node.has_exit_to() && !fork {
        for exit_to in get_tag_tokens(&osmdata.node_names.name(node.exit_to_index()), ';') {
            let tmp = exit_to.to_ascii_lowercase();
            let sign =
                |ty: SignType, text: &str| SignInfo::new(ty, false, false, false, 0, 0, text);
            if tmp.starts_with("to ") {
                exit_list.push(sign(SignType::ExitToward, &exit_to[3..]));
                continue;
            }
            if tmp.starts_with("toward ") {
                exit_list.push(sign(SignType::ExitToward, &exit_to[7..]));
                continue;
            }
            if let Some(found) = tmp.find(" to ")
                && tmp[found + 4..].find(" to ").is_none()
                && !tmp.contains(" toward ")
            {
                exit_list.push(sign(SignType::ExitBranch, &exit_to[..found]));
                exit_list.push(sign(SignType::ExitToward, &exit_to[found + 4..]));
                continue;
            }
            if let Some(found) = tmp.find(" toward ")
                && tmp[found + 8..].find(" toward ").is_none()
                && !tmp.contains(" to ")
            {
                exit_list.push(sign(SignType::ExitBranch, &exit_to[..found]));
                exit_list.push(sign(SignType::ExitToward, &exit_to[found + 8..]));
                continue;
            }
            exit_list.push(sign(SignType::ExitToward, &exit_to));
        }
    }

    // NAME
    if node.has_name() && !node.named_intersection() && !fork && ramp {
        sign_type = SignType::ExitName;
        let ling = ling_of(node);
        process(
            &osmdata.node_names,
            node.name_index(),
            ling.name_lang_index(),
            &mut sign_names,
            &mut sign_langs,
        );
        tokens = get_pronunciation_tokens(
            &osmdata.node_names,
            default_languages,
            ling.name_pronunciation_ipa_index(),
            ling.name_pronunciation_ipa_lang_index(),
            ling.name_pronunciation_nt_sampa_index(),
            ling.name_pronunciation_nt_sampa_lang_index(),
            ling.name_pronunciation_katakana_index(),
            ling.name_pronunciation_katakana_lang_index(),
            ling.name_pronunciation_jeita_index(),
            ling.name_pronunciation_jeita_lang_index(),
        );
        has_phoneme = tokens.any();
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    if way.junction_name_index_ != 0 {
        process(
            &osmdata.name_offset_map,
            way.junction_name_index_,
            way.junction_name_lang_index_,
            &mut sign_names,
            &mut sign_langs,
        );
        sign_type = SignType::ExitName;
        has_phoneme = way_pronunciations(OSMLinguisticType::JunctionName as u8, &mut tokens);
    }
    add_sign_info(
        &sign_names,
        &sign_langs,
        sign_type,
        false,
        has_phoneme,
        &tokens,
        exit_list,
        linguistics,
    );
    sign_names.clear();
    sign_langs.clear();

    // GUIDANCE VIEWS
    let add_views = |index: u32, ty: SignType, base: bool, exit_list: &mut Vec<SignInfo>| {
        for name in get_tag_tokens(&osmdata.name_offset_map.name(index), '|') {
            exit_list.push(SignInfo::new(ty, base, false, false, 0, 0, name));
        }
    };
    let mut has_guidance_view_jct = false;
    if forward && way.fwd_jct_base_index_ > 0 {
        add_views(
            way.fwd_jct_base_index_,
            SignType::GuidanceViewJunction,
            true,
            exit_list,
        );
        has_guidance_view_jct = true;
    } else if !forward && way.bwd_jct_base_index_ > 0 {
        add_views(
            way.bwd_jct_base_index_,
            SignType::GuidanceViewJunction,
            true,
            exit_list,
        );
        has_guidance_view_jct = true;
    }
    if forward && way.fwd_jct_overlay_index_ > 0 {
        add_views(
            way.fwd_jct_overlay_index_,
            SignType::GuidanceViewJunction,
            false,
            exit_list,
        );
        has_guidance_view_jct = true;
    } else if !forward && way.bwd_jct_overlay_index_ > 0 {
        add_views(
            way.bwd_jct_overlay_index_,
            SignType::GuidanceViewJunction,
            false,
            exit_list,
        );
        has_guidance_view_jct = true;
    }
    let mut has_guidance_view_signboard = false;
    if forward && way.fwd_signboard_base_index_ > 0 {
        add_views(
            way.fwd_signboard_base_index_,
            SignType::GuidanceViewSignboard,
            true,
            exit_list,
        );
        has_guidance_view_signboard = true;
    } else if !forward && way.bwd_signboard_base_index_ > 0 {
        add_views(
            way.bwd_signboard_base_index_,
            SignType::GuidanceViewSignboard,
            true,
            exit_list,
        );
        has_guidance_view_signboard = true;
    }

    exit_list.sort_by(SignInfo::cmp_by_type);
    has_guide || has_guidance_view_jct || has_guidance_view_signboard
}

/// Per-thread context of the tile builder.
struct BuildContext<'a> {
    osmdata: &'a OSMData,
    tile_dir: &'a Path,
    ferry_speeds: &'a HashMap<u64, u32>,
    admin_db: Option<&'a (dyn AdminSource + Send + Sync)>,
    tz_db: Option<&'a (dyn AdminSource + Send + Sync)>,
    use_urban_tag: bool,
    use_admin_db: bool,
    keep_all_nodes: bool,
    graph_nodes_only: bool,
    dataset_id: u64,
}

/// Encodes the osm node ids of a shape as the `kOSMNodeIds` tagged value.
fn encode_node_ids(osm_node_ids: &[u64]) -> Vec<u8> {
    let ids = midgard::encoded::encode7int(osm_node_ids);
    let mut v = vec![TaggedValue::OSMNodeIds.0];
    v.extend(midgard::encoded::encode7int(&[ids.len() as u64]));
    v.extend(ids);
    v
}

fn tile_aabb(tiling: &Tiles<PointLL>, id: u32) -> Aabb {
    let b = tiling.tile_bounds_id(id as i32);
    Aabb::new(b.minx(), b.miny(), b.maxx(), b.maxy())
}

fn tz_index(name: &str) -> u32 {
    baldr::datetime::get_tz_db()
        .to_index(name)
        .map_or(0, |i| i as u32)
}

/// `BuildTileSet` for one tile.
#[allow(clippy::too_many_lines, clippy::explicit_counter_loop)]
fn build_tile(
    ctx: &BuildContext<'_>,
    inp: &mut TileInputs,
    tile: (GraphId, usize),
    stats: &mut DataQuality,
) -> Result<()> {
    let osmdata = ctx.osmdata;
    let tiling = &TileHierarchy::levels().last().expect("tile levels").tiles;
    let tile_id = tile.0.tile_base();
    let mut graphtile = GraphTileBuilder::new(ctx.tile_dir, tile_id, false, true)?;
    graphtile
        .header_builder_mut()
        .set_dataset_id(ctx.dataset_id);
    graphtile.header_builder_mut().set_raw_checksum(0);
    let id = tile_id.tileid();
    let base_ll = tiling.base(id as i32);
    graphtile.header_builder_mut().set_base_ll(base_ll);

    let mut admin_polys = PolyMap::new();
    let mut drive_on_right: HashMap<u32, bool> = HashMap::new();
    let mut allow_intersection_names: HashMap<u32, bool> = HashMap::new();
    let mut language_polys: LanguagePolyIndex = Vec::new();
    if let Some(db) = ctx.admin_db {
        let info = get_admin_info(db, &tile_aabb(tiling, id), &mut graphtile)?;
        admin_polys = info.polys;
        drive_on_right = info.drive_on_right;
        allow_intersection_names = info.allow_intersection_names;
        language_polys = info.language_polys;
    }
    let tz_polys = match ctx.tz_db {
        Some(db) => get_time_zones(db, &tile_aabb(tiling, id), &tz_index)?,
        None => PolyMap::new(),
    };

    let mut idx: u32 = 0;
    let mut geo_attribute_cache: HashMap<u32, (f64, u32)> = HashMap::new();
    let mut pronunciation_map: LinguisticMap = BTreeMap::new();
    let mut lang_map: LinguisticMap = BTreeMap::new();
    let mut shape: Vec<PointLL> = Vec::new();
    let mut osm_node_ids: Vec<u64> = Vec::new();
    let mut encoded_node_ids: Vec<u8> = vec![TaggedValue::OSMNodeIds.0];

    let mut node_itr = tile.1;
    let n_nodes = inp.nodes.size();
    while node_itr < n_nodes && inp.nodes.get(node_itr).graph_id.tile_base() == tile_id {
        let bundle = collect_node_edges(node_itr, &inp.nodes, &inp.edges);
        if bundle.node_edges.is_empty() {
            tracing::error!("Node has no edges - skip");
            node_itr += bundle.node_count.max(1);
            continue;
        }
        let node = bundle.node;
        let node_ll = node.latlng();

        let mut admin_index = 0u32;
        let mut dor = false;
        let mut default_languages: Vec<(String, bool)> = Vec::new();
        if ctx.use_admin_db {
            admin_index = if admin_polys.len() == 1 {
                admin_polys.iter().next().map_or(0, |(k, _)| *k)
            } else {
                get_multi_poly_id_with_admins(
                    &admin_polys,
                    node_ll.lng(),
                    node_ll.lat(),
                    &graphtile,
                )
            };
            dor = drive_on_right.get(&admin_index).copied().unwrap_or(false);
            default_languages =
                get_multi_poly_indexes(&language_polys, node_ll.lng(), node_ll.lat());
        }

        let n_edges = bundle.node_edges.len();
        let fork = (n_edges > 2 && bundle.driveforward_count > 1)
            && (bundle.link_count == n_edges
                || (node.type_() == NodeType::MotorWayJunction
                    && (bundle.link_count == 0
                        || (bundle.link_count == bundle.driveforward_count
                            && n_edges == bundle.link_count + 1))));

        let mut n: u32 = 0;
        for &(edge, edge_idx) in &bundle.node_edges {
            let w = inp.ways.get(edge.wayindex_ as usize);
            let forward = edge.sourcenode_ as usize == node_itr;
            let (source, target) = if forward {
                (edge.sourcenode_ as usize, edge.targetnode_ as usize)
            } else {
                (edge.targetnode_ as usize, edge.sourcenode_ as usize)
            };
            if !ctx.use_admin_db {
                dor = w.drive_on_right();
            }
            let mut speed = u32::from(w.speed());
            if forward && w.forward_tagged_speed() {
                speed = u32::from(w.forward_speed());
            } else if !forward && w.backward_tagged_speed() {
                speed = u32::from(w.backward_speed());
            }
            let speed_limit = u32::from(w.speed_limit());
            let directed_truck_speed = if forward {
                w.truck_speed_forward()
            } else {
                w.truck_speed_backward()
            };
            let truck_speed = if w.truck_speed() != 0 && directed_truck_speed != 0 {
                u32::from(w.truck_speed().min(directed_truck_speed))
            } else {
                u32::from(w.truck_speed().max(directed_truck_speed))
            };
            let use_ = w.use_();
            if use_ == Use::Culdesac {
                stats.culdesaccount += 1;
            }
            let restrictions = create_simple_turn_restriction(w.way_id(), target, inp, osmdata);
            if restrictions != 0 {
                stats.simplerestrictions += 1;
                BuildStats::get().increment(Counter::CountSimpleTurnRestrictions);
            }

            let a = &edge;
            let has_signal = a.traffic_signal()
                && ((forward && a.forward_signal())
                    || (!forward && a.backward_signal())
                    || (w.oneway() && !a.forward_signal() && !a.backward_signal()));
            let has_stop = a.stop_sign()
                && ((forward && (!a.direction() || a.forward_stop()))
                    || (!forward && (!a.direction() || a.backward_stop()))
                    || (w.oneway() && !a.forward_stop() && !a.backward_stop()));
            let has_yield = a.yield_sign()
                && ((forward && (!a.direction() || a.forward_yield()))
                    || (!forward && (!a.direction() || a.backward_yield()))
                    || (w.oneway() && !a.forward_yield() && !a.backward_yield()));

            let mut bike_network: u32 = 0;
            for b in osmdata.bike_relations.equal_range(w.way_id()).iter().rev() {
                let network = u32::from(b.bike_network);
                if network & u32::from(K_MCN) != 0 {
                    bike_network |= u32::from(K_MCN);
                } else {
                    bike_network |= network;
                }
            }

            let mut dual_refs = false;
            let mut ref_ = String::new();
            if w.ref_index_ != 0 {
                let iter = osmdata.way_ref.get(&w.way_id());
                let iter_rev = osmdata.way_ref_rev.get(&w.way_id());
                dual_refs = iter.is_some() && iter_rev.is_some();
                if dual_refs && !forward {
                    if let Some(&r) = iter_rev {
                        ref_ = get_ref(
                            &osmdata.name_offset_map.name(w.ref_index_),
                            &osmdata.name_offset_map.name(r),
                        );
                    }
                } else if let Some(&r) = iter {
                    ref_ = get_ref(
                        &osmdata.name_offset_map.name(w.ref_index_),
                        &osmdata.name_offset_map.name(r),
                    );
                }
            }

            pronunciation_map.clear();
            for l in osmdata.pronunciations.equal_range(w.way_id()).iter().rev() {
                pronunciation_map.insert((l.key_type(), l.key_alpha()), l.name_offset_);
            }
            lang_map.clear();
            for l in osmdata.langs.equal_range(w.way_id()).iter().rev() {
                lang_map.insert((l.key_type(), l.key_alpha()), l.name_offset_);
            }

            let src_gid = inp.nodes.get(source).graph_id;
            let tgt_gid = inp.nodes.get(target).graph_id;
            let need_new = (w.ref_left_index_ != 0 && w.ref_right_index_ != 0)
                || (w.name_left_index_ != 0 && w.name_right_index_ != 0)
                || (w.official_name_left_index_ != 0 && w.official_name_right_index_ != 0)
                || (w.alt_name_left_index_ != 0 && w.alt_name_right_index_ != 0)
                || (w.tunnel_name_left_index_ != 0 && w.tunnel_name_right_index_ != 0)
                || dual_refs
                || (w.name_forward_index_ != 0 && w.name_backward_index_ != 0);
            let existing = if need_new {
                None
            } else {
                graphtile.has_edge_info(edge_idx as u32, src_gid, tgt_gid)
            };
            let found: (u32, (f64, u32)) = if let Some(edge_info_offset) = existing {
                let v = geo_attribute_cache
                    .get(&edge_info_offset)
                    .copied()
                    .ok_or_else(|| {
                        MjolnirError::Runtime("GeoAttributes cached object should be there!".into())
                    })?;
                (edge_info_offset, v)
            } else {
                // shape (and osm node ids when kept) of the edge
                shape.clear();
                osm_node_ids.clear();
                let count = edge.llcount() as usize;
                for i in 0..count {
                    let sidx = edge.llindex_ as usize + i;
                    shape.push(inp.edge_shapes.get(sidx).latlng());
                    if ctx.keep_all_nodes || (ctx.graph_nodes_only && (i == 0 || i == count - 1)) {
                        let node_id = inp.edge_node_ids.as_ref().map_or(0, |s| s.get(sidx));
                        if node_id != 0 {
                            osm_node_ids.push(node_id);
                        }
                    }
                }
                if !osm_node_ids.is_empty() {
                    encoded_node_ids = encode_node_ids(&osm_node_ids);
                }

                let mut diff_names = false;
                let mut type_ = DiffType::Right;
                let (mut name_index, mut name_lang_index) = (w.name_index_, w.name_lang_index_);
                if w.name_right_index_ != 0 && forward {
                    (name_index, name_lang_index) = (w.name_right_index_, w.name_right_lang_index_);
                    diff_names = true;
                    type_ = DiffType::Right;
                } else if w.name_left_index_ != 0 && !forward {
                    (name_index, name_lang_index) = (w.name_left_index_, w.name_left_lang_index_);
                    diff_names = true;
                    type_ = DiffType::Left;
                } else if w.name_forward_index_ != 0 && forward {
                    (name_index, name_lang_index) =
                        (w.name_forward_index_, w.name_forward_lang_index_);
                    diff_names = true;
                    type_ = DiffType::Forward;
                } else if w.name_backward_index_ != 0 && !forward {
                    (name_index, name_lang_index) =
                        (w.name_backward_index_, w.name_backward_lang_index_);
                    diff_names = true;
                    type_ = DiffType::Backward;
                }
                let mut pick =
                    |idx: u32, lang: u32, right: (u32, u32), left: (u32, u32)| -> (u32, u32) {
                        if right.0 != 0 && forward {
                            diff_names = true;
                            type_ = DiffType::Right;
                            right
                        } else if left.0 != 0 && !forward {
                            diff_names = true;
                            type_ = DiffType::Left;
                            left
                        } else {
                            (idx, lang)
                        }
                    };
                let (official_name_index, official_name_lang_index) = pick(
                    w.official_name_index_,
                    w.official_name_lang_index_,
                    (
                        w.official_name_right_index_,
                        w.official_name_right_lang_index_,
                    ),
                    (
                        w.official_name_left_index_,
                        w.official_name_left_lang_index_,
                    ),
                );
                let (alt_name_index, alt_name_lang_index) = pick(
                    w.alt_name_index_,
                    w.alt_name_lang_index_,
                    (w.alt_name_right_index_, w.alt_name_right_lang_index_),
                    (w.alt_name_left_index_, w.alt_name_left_lang_index_),
                );
                let (ref_index, ref_lang_index) = pick(
                    w.ref_index_,
                    w.ref_lang_index_,
                    (w.ref_right_index_, w.ref_right_lang_index_),
                    (w.ref_left_index_, w.ref_left_lang_index_),
                );
                let (tunnel_index, tunnel_lang_index) = pick(
                    w.tunnel_name_index_,
                    w.tunnel_name_lang_index_,
                    (w.tunnel_name_right_index_, w.tunnel_name_right_lang_index_),
                    (w.tunnel_name_left_index_, w.tunnel_name_left_lang_index_),
                );

                let mut types: u16 = 0;
                let mut names: Vec<String> = Vec::new();
                let mut tagged_values: Vec<Vec<u8>> = Vec::new();
                let mut linguistics: Vec<Vec<u8>> = Vec::new();
                w.get_names(
                    &ref_,
                    &osmdata.name_offset_map,
                    &pronunciation_map,
                    &lang_map,
                    &default_languages,
                    ref_index,
                    ref_lang_index,
                    name_index,
                    name_lang_index,
                    official_name_index,
                    official_name_lang_index,
                    alt_name_index,
                    alt_name_lang_index,
                    &mut types,
                    &mut names,
                    &mut linguistics,
                    type_,
                    diff_names,
                );
                w.get_tagged_values(
                    &osmdata.name_offset_map,
                    &pronunciation_map,
                    &lang_map,
                    &default_languages,
                    tunnel_index,
                    tunnel_lang_index,
                    names.len(),
                    &mut tagged_values,
                    &mut linguistics,
                    type_,
                    diff_names,
                );
                for c in osmdata
                    .conditional_speeds
                    .equal_range(w.way_id())
                    .iter()
                    .rev()
                {
                    let mut value = vec![TaggedValue::ConditionalSpeedLimits.0];
                    value.extend_from_slice(bytemuck::bytes_of(c));
                    tagged_values.push(value);
                }
                if !osm_node_ids.is_empty() {
                    tagged_values.push(encoded_node_ids.clone());
                }
                if bike_network != 0 {
                    bike_network |= w.bike_network();
                } else {
                    bike_network = w.bike_network();
                }
                let wayid = if w.way_id() > osmdata.max_way_id {
                    0
                } else {
                    w.way_id()
                };
                let names_b: Vec<Vec<u8>> = names.into_iter().map(String::into_bytes).collect();
                let (edge_info_offset, added) = graphtile.add_edge_info(
                    edge_idx as u32,
                    src_gid,
                    tgt_gid,
                    wayid,
                    K_NO_ELEVATION_DATA,
                    bike_network,
                    speed_limit,
                    &shape,
                    &names_b,
                    &tagged_values,
                    &linguistics,
                    types,
                    diff_names || dual_refs,
                );
                if added {
                    stats.edgeinfocount += 1;
                }
                let length = midgard::util::length(&shape);
                let curvature = compute_curvature(&shape);
                let v = *geo_attribute_cache
                    .entry(edge_info_offset)
                    .or_insert((length, curvature));
                (edge_info_offset, v)
            };

            if w.ferry() && w.duration_ != 0 {
                speed = *ctx.ferry_speeds.get(&w.way_id()).ok_or_else(|| {
                    MjolnirError::Runtime(format!("no ferry speed for way {}", w.way_id()))
                })?;
            }

            let de = build_directed_edge(
                &w,
                &DirectedEdgeArgs {
                    endnode: tgt_gid,
                    forward,
                    length: found.1.0,
                    speed,
                    truck_speed,
                    use_,
                    rc: RoadClass(edge.importance() as u8),
                    localidx: n,
                    signal: has_signal,
                    stop_sign: has_stop,
                    yield_sign: has_yield,
                    minor: if has_stop || has_yield {
                        node.minor()
                    } else {
                        false
                    },
                    restrictions,
                    bike_network,
                    reclass_ferry: edge.reclass_ferry(),
                    rc_hierarchy: RoadClass(edge.importance_hierarchy() as u8),
                },
            )?;
            graphtile.directededges().push(de);
            let de_idx = graphtile.directededges().len() - 1;

            // Sign and lane data are added to the tile while the edge is being finalized
            let mut directededge = graphtile.directededges()[de_idx];
            if !w.ferry() {
                directededge.set_leaves_tile(w.has_user_tags());
            } else if w.duration_ != 0 {
                directededge.set_leaves_tile(true);
            }
            directededge.set_edgeinfo_offset(found.0)?;
            directededge.set_curvature(found.1.1);
            if edge.turn_channel() && use_ != Use::Construction {
                directededge.set_use(Use::TurnChannel);
            } else if edge.link()
                && use_ != Use::ServiceArea
                && use_ != Use::RestArea
                && use_ != Use::Construction
            {
                directededge.set_use(Use::Ramp);
            }
            if w.internal()
                && directededge.use_type() != Use::Ramp
                && directededge.use_type() != Use::TurnChannel
            {
                directededge.set_internal(true);
            }

            let mut signs: Vec<SignInfo> = Vec::new();
            let mut sign_linguistics: Vec<Vec<u8>> = Vec::new();
            let has_guide = create_sign_info_list(
                &node,
                &w,
                &pronunciation_map,
                &lang_map,
                osmdata,
                &default_languages,
                &inp.linguistic_node,
                &mut signs,
                &mut sign_linguistics,
                fork,
                forward,
                directededge.use_type() == Use::Ramp,
                directededge.use_type() == Use::TurnChannel,
            );
            if !signs.is_empty()
                && (directededge.forwardaccess() & u32::from(K_AUTO_ACCESS)) != 0
                && ((directededge.link()
                    && !(bundle.link_count == 2 && bundle.driveforward_count == 1))
                    || fork
                    || has_guide)
            {
                graphtile.add_signs_with_linguistics(idx, &signs, &sign_linguistics);
                directededge.set_sign(true);
            }

            let turn_lanes_index = if forward {
                w.fwd_turn_lanes_index_
            } else {
                w.bwd_turn_lanes_index_
            };
            if turn_lanes_index > 0 {
                let tags = osmdata.name_offset_map.name(turn_lanes_index);
                if !tags.is_empty() && !TurnLanes::get_turn_lane_string(&tags).is_empty() {
                    directededge.set_turnlanes(true);
                    graphtile.add_turn_lanes_idx(idx, turn_lanes_index);
                }
            }

            let lcs = osmdata.lane_connectivity_map.equal_range(w.way_id());
            if !lcs.is_empty() {
                let v: std::result::Result<Vec<LaneConnectivity>, baldr::Error> = lcs
                    .iter()
                    .rev()
                    .map(|lc| {
                        LaneConnectivity::new(
                            idx,
                            u64::from(lc.from_way_id),
                            &osmdata.name_offset_map.name(lc.to_lanes_index),
                            &osmdata.name_offset_map.name(lc.from_lanes_index),
                        )
                    })
                    .collect();
                match v {
                    Ok(v) => {
                        graphtile.add_lane_connectivity(v);
                        directededge.set_laneconnectivity(true);
                    }
                    Err(e) => {
                        tracing::debug!(
                            "Failed to import lane connectivity for way: {} : {e}",
                            w.way_id()
                        );
                        BuildStats::get().increment(Counter::FailedLaneConnectivity);
                    }
                }
            }

            if w.forward_tagged_lanes() && w.backward_tagged_lanes() {
                directededge.set_lanecount(if forward {
                    w.forward_lanes()
                } else {
                    w.backward_lanes()
                });
            } else if w.oneway() || w.oneway_reverse() {
                directededge.set_lanecount(w.lanes());
            } else {
                directededge.set_lanecount((w.lanes() / 2).max(1));
            }

            if directededge.forwardaccess() != 0 {
                let ar_modes = add_access_restrictions(
                    idx,
                    w.way_id(),
                    osmdata,
                    directededge.forward(),
                    &mut graphtile,
                );
                if ar_modes != 0 {
                    directededge.set_access_restriction(ar_modes);
                }
            }

            if osmdata.via_set.contains(&w.way_id()) {
                directededge.set_complex_restriction(true);
            }

            let mut target_res = OSMRestriction::new();
            target_res.set_from(w.way_id());
            let by_from = |a: &OSMRestriction, b: &OSMRestriction| a.from() < b.from();
            let mut it = inp.cr_to.find(&target_res, by_from)?.position();
            while it < inp.cr_to.size() {
                let r = inp.cr_to.get(it);
                if r.from() != w.way_id() {
                    break;
                }
                directededge.set_end_restriction(directededge.end_restriction() | r.modes());
                it += 1;
            }
            let mut it = inp.cr_from.find(&target_res, by_from)?.position();
            while it < inp.cr_from.size() {
                let r = inp.cr_from.get(it);
                if r.from() != w.way_id() {
                    break;
                }
                directededge.set_start_restriction(directededge.start_restriction() | r.modes());
                it += 1;
            }

            if forward {
                directededge.set_shoulder(if dor {
                    w.shoulder_right()
                } else {
                    w.shoulder_left()
                });
            } else {
                directededge.set_shoulder(if dor {
                    w.shoulder_left()
                } else {
                    w.shoulder_right()
                });
            }

            let (right_fwd, left_fwd) = if w.bike_forward() && !w.bike_backward() {
                (true, true)
            } else if !w.bike_forward() && w.bike_backward() {
                (false, false)
            } else if w.oneway() {
                let mut r = !w.cyclelane_right_opposite();
                let mut l = !w.cyclelane_left_opposite();
                if w.oneway_reverse() {
                    r = !r;
                    l = !l;
                }
                (r, l)
            } else {
                (
                    if w.cyclelane_right_opposite() {
                        !dor
                    } else {
                        dor
                    },
                    if w.cyclelane_left_opposite() {
                        dor
                    } else {
                        !dor
                    },
                )
            };
            directededge.set_cyclelane(CycleLane::None);
            if forward {
                if right_fwd {
                    directededge.set_cyclelane(w.cyclelane_right());
                }
                if left_fwd && w.cyclelane_left().0 > directededge.cyclelane().0 {
                    directededge.set_cyclelane(w.cyclelane_left());
                }
            } else {
                if !right_fwd {
                    directededge.set_cyclelane(w.cyclelane_right());
                }
                if !left_fwd && w.cyclelane_left().0 > directededge.cyclelane().0 {
                    directededge.set_cyclelane(w.cyclelane_left());
                }
            }

            let u = directededge.use_type();
            if (u == Use::Footway
                || u == Use::Steps
                || u == Use::Ladder
                || u == Use::Sidewalk
                || u == Use::Pedestrian)
                && directededge.classification() != RoadClass::ServiceOther
            {
                directededge.set_classification(RoadClass::ServiceOther);
            }
            graphtile.directededges()[de_idx] = directededge;

            idx += 1;
            n += 1;
        }

        let edge_count = graphtile.directededges().len();
        let mut ni = NodeInfo::new(
            base_ll,
            node_ll,
            node.access(),
            node.type_(),
            node.traffic_signal(),
            node.tagged_access(),
            node.private_access(),
            node.cash_only_toll(),
        );
        ni.set_edge_index((edge_count - n_edges) as u32)?;
        ni.set_edge_count(n_edges as u32);
        if fork {
            ni.set_intersection(IntersectionType::Fork);
        }
        ni.set_admin_index(admin_index as u16);
        if node.stop_sign() != node.yield_sign() {
            let mut info = 0u8;
            if node.minor() {
                info |= K_MINOR;
            }
            if node.stop_sign() {
                info |= K_STOP_SIGN;
            }
            if node.yield_sign() {
                info |= K_YIELD_SIGN;
            }
            ni.set_transition_index(u32::from(info));
        }
        graphtile.nodes().push(ni);
        let node_pos = graphtile.nodes().len() - 1;

        if node.named_intersection()
            && ((admin_index != 0
                && allow_intersection_names
                    .get(&admin_index)
                    .copied()
                    .unwrap_or(false))
                || node.type_() == NodeType::TollBooth
                || node.type_() == NodeType::TollGantry)
        {
            add_node_name_signs(
                osmdata,
                &default_languages,
                &node,
                &inp.linguistic_node,
                &mut graphtile,
                node_pos,
            );
        }

        let tz = if tz_polys.len() == 1 {
            tz_polys.iter().next().map_or(0, |(k, _)| *k)
        } else {
            get_multi_poly_id(&tz_polys, node_ll.lng(), node_ll.lat())
        };
        let ni = &mut graphtile.nodes()[node_pos];
        ni.set_drive_on_right(dor);
        ni.set_timezone(tz)?;
        if ctx.use_urban_tag && node.urban() {
            ni.set_density(K_MAX_DENSITY);
        }

        stats.nodecount += 1;
        stats.directededge_count += n_edges as u32;
        if n_edges < stats.node_counts.len() {
            stats.node_counts[n_edges] += 1;
        }
        node_itr += bundle.node_count;
    }

    graphtile.store_tile_data()?;
    tracing::debug!(
        "Wrote tile {}: {} bytes",
        tile.0,
        graphtile.header_builder().end_offset()
    );
    Ok(())
}

/// Junction / toll names of a named intersection node.
fn add_node_name_signs(
    osmdata: &OSMData,
    default_languages: &[(String, bool)],
    node: &OSMNode,
    linguistic_node: &Sequence<OSMNodeLinguistic>,
    graphtile: &mut GraphTileBuilder,
    node_pos: usize,
) {
    let mut node_names: Vec<String> = Vec::new();
    let mut node_langs: Vec<Language> = Vec::new();
    let ling = if node.linguistic_info_index() != 0 {
        linguistic_node.get(node.linguistic_info_index() as usize)
    } else {
        OSMNodeLinguistic::default()
    };
    OSMWay::process_names_pronunciations(
        &osmdata.node_names,
        default_languages,
        node.name_index(),
        ling.name_lang_index(),
        &mut node_names,
        &mut node_langs,
        false,
        false,
    );
    let mut signs: Vec<SignInfo> = Vec::with_capacity(node_names.len());
    let tokens = get_pronunciation_tokens(
        &osmdata.node_names,
        default_languages,
        ling.name_pronunciation_ipa_index(),
        ling.name_pronunciation_ipa_lang_index(),
        ling.name_pronunciation_nt_sampa_index(),
        ling.name_pronunciation_nt_sampa_lang_index(),
        ling.name_pronunciation_katakana_index(),
        ling.name_pronunciation_katakana_lang_index(),
        ling.name_pronunciation_jeita_index(),
        ling.name_pronunciation_jeita_lang_index(),
    );
    let mut linguistics: Vec<Vec<u8>> = Vec::new();
    let mut lang_map: BTreeMap<usize, Language> = BTreeMap::new();
    let mut phoneme_count = 0u32;
    let mut phoneme_start_index = 0usize;
    let mut key = signs.len();
    let mut add_phoneme = tokens.any();
    if add_phoneme {
        build_pronunciations(
            &tokens,
            &node_langs,
            signs.len(),
            key,
            &mut linguistics,
            &mut lang_map,
        );
        phoneme_count = linguistics.len() as u32;
        if phoneme_count == 0 {
            add_phoneme = false;
        }
    }
    for (i, name) in node_names.iter().enumerate() {
        if !lang_map.is_empty() {
            if let Some(&l) = lang_map.get(&i) {
                add_language(i, l, &mut linguistics);
            }
        } else if i < node_langs.len() && !add_phoneme {
            phoneme_start_index = linguistics.len();
            add_language(key, node_langs[i], &mut linguistics);
            phoneme_count = (linguistics.len() - phoneme_start_index) as u32;
            key += 1;
        }
        let sign_type =
            if node.type_() == NodeType::TollBooth || node.type_() == NodeType::TollGantry {
                SignType::TollName
            } else {
                SignType::JunctionName
            };
        signs.push(SignInfo::new(
            sign_type,
            false,
            false,
            phoneme_count != 0,
            phoneme_start_index as u32,
            phoneme_count,
            name.clone(),
        ));
    }
    if !signs.is_empty() {
        graphtile.nodes()[node_pos].set_named_intersection(true);
        graphtile.add_signs_with_linguistics(node_pos as u32, &signs, &linguistics);
    }
}

#[allow(clippy::too_many_arguments)]
fn open_inputs(
    ways_file: &Path,
    edge_shapes_file: &Path,
    edge_node_ids_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
    cr_from_file: &Path,
    cr_to_file: &Path,
    linguistic_node_file: &Path,
    keep_node_ids: bool,
) -> Result<TileInputs> {
    Ok(TileInputs {
        ways: Sequence::open(&p(ways_file), false)?,
        edge_shapes: Sequence::open(&p(edge_shapes_file), false)?,
        edge_node_ids: if keep_node_ids {
            Some(Sequence::open(&p(edge_node_ids_file), false)?)
        } else {
            None
        },
        edges: Sequence::open(&p(edges_file), false)?,
        nodes: Sequence::open(&p(nodes_file), false)?,
        cr_from: Sequence::open(&p(cr_from_file), false)?,
        cr_to: Sequence::open(&p(cr_to_file), false)?,
        linguistic_node: Sequence::open(&p(linguistic_node_file), false)?,
    })
}

/// `GraphBuilder::BuildEdges`: construct the edges and nodes and sort them into tiles. Returns
/// the first node index of every tile.
pub fn build_edges(
    config: &Config,
    ways_file: &Path,
    way_nodes_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
) -> Result<BTreeMap<GraphId, usize>> {
    let levels = TileHierarchy::levels();
    let level = levels.last().expect("tile levels");
    let tiling = &level.tiles;
    let lvl = level.level;
    construct_edges(
        ways_file,
        way_nodes_file,
        nodes_file,
        edges_file,
        &|node: &OSMNode| TileHierarchy::get_graph_id(&node.latlng(), lvl),
        &|node: &OSMNode| get_sort_key(node, tiling),
        config.get_or("mjolnir.data_processing.infer_turn_channels", true),
    )?;
    let concurrency = config
        .get_or::<u32>("mjolnir.concurrency", hardware_concurrency())
        .max(1);
    sort_graph(nodes_file, edges_file, concurrency)
}

/// `GraphBuilder::Build`: reclassify links and ferry connections, then build the local level
/// tiles.
#[allow(clippy::too_many_arguments)]
pub fn build(
    config: &Config,
    osmdata: &OSMData,
    ways_file: &Path,
    way_nodes_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
    edge_shapes_file: &Path,
    edge_node_ids_file: &Path,
    cr_from_file: &Path,
    cr_to_file: &Path,
    linguistic_node_file: &Path,
    tiles: &BTreeMap<GraphId, usize>,
) -> Result<()> {
    let concurrency = config
        .get_or::<u32>("mjolnir.concurrency", hardware_concurrency())
        .max(1);
    let keep_all = config.get_or("mjolnir.keep_all_osm_node_ids", false);
    let keep_graph = config.get_or("mjolnir.keep_osm_node_ids", false);
    build_edge_shapes(
        way_nodes_file,
        edge_shapes_file,
        edge_node_ids_file,
        keep_all || keep_graph,
    )?;

    let reclassify = config.get_or("mjolnir.reclassify_links", true);
    let infer_turn_channels = config.get_or("mjolnir.data_processing.infer_turn_channels", true);
    if reclassify || infer_turn_channels {
        reclassify_links(
            ways_file,
            nodes_file,
            edges_file,
            edge_shapes_file,
            osmdata,
            reclassify,
            infer_turn_channels,
        )?;
    } else {
        tracing::warn!("Not reclassifying link graph edges or inferring turn channels");
    }
    if config.get_or("mjolnir.hierarchy", true) {
        reclassify_ferry_connections(ways_file, edge_shapes_file, nodes_file, edges_file)?;
    } else {
        tracing::warn!("Not reclassifying ferry connections since no hierarches are being created");
    }

    let mut stats =
        DataQuality::new(config.get_or::<String>("mjolnir.data_quality_dir", String::new()));
    let tile_dir: String = config.get("mjolnir.tile_dir")?;
    build_local_tiles(
        concurrency,
        osmdata,
        ways_file,
        way_nodes_file,
        edge_shapes_file,
        edge_node_ids_file,
        nodes_file,
        edges_file,
        cr_from_file,
        cr_to_file,
        linguistic_node_file,
        tiles,
        Path::new(&tile_dir),
        &mut stats,
        config,
    )?;
    stats.log_statistics();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build_local_tiles(
    thread_count: u32,
    osmdata: &OSMData,
    ways_file: &Path,
    way_nodes_file: &Path,
    edge_shapes_file: &Path,
    edge_node_ids_file: &Path,
    nodes_file: &Path,
    edges_file: &Path,
    cr_from_file: &Path,
    cr_to_file: &Path,
    linguistic_node_file: &Path,
    tiles: &BTreeMap<GraphId, usize>,
    tile_dir: &Path,
    stats: &mut DataQuality,
    pt_full: &Config,
) -> Result<()> {
    let ferry_speeds = compute_ferry_speeds(ways_file, way_nodes_file)?;
    tracing::info!(
        "Building {} tiles with {thread_count} threads...",
        tiles.len()
    );
    let pt = pt_full.get_child("mjolnir")?;

    let use_admin_db = pt.get_or("data_processing.use_admin_db", true);
    let admin_path: Option<String> = pt.get_optional("admin");
    let admin_db = match (&admin_path, use_admin_db) {
        (Some(path), true) => {
            let db = open_admin_source(Path::new(path));
            if db.is_none() {
                tracing::warn!("Admin db {path} not found. Not saving admin information.");
            }
            db
        }
        (None, true) => {
            tracing::warn!("Admin db not found. Not saving admin information.");
            None
        }
        _ => None,
    };
    let tz_path: Option<String> = pt.get_optional("timezone");
    let tz_db = if let Some(path) = &tz_path {
        let db = open_admin_source(Path::new(path));
        if db.is_none() {
            tracing::warn!("Time zone db {path} not found.  Not saving time zone information.");
        }
        db
    } else {
        tracing::warn!("Time zone db not found.  Not saving time zone information.");
        None
    };
    let keep_all_nodes = pt.get_or("keep_all_osm_node_ids", false);
    let graph_nodes_only = pt.get_or("keep_osm_node_ids", false);
    let ctx = BuildContext {
        osmdata,
        tile_dir,
        ferry_speeds: &ferry_speeds,
        admin_db: admin_db.as_deref(),
        tz_db: tz_db.as_deref(),
        use_urban_tag: pt.get_or("data_processing.use_urban_tag", false),
        use_admin_db,
        keep_all_nodes,
        graph_nodes_only,
        dataset_id: pt.get_or("dataset_id", osmdata.max_changeset_id_),
    };
    let work: Vec<(GraphId, usize)> = tiles.iter().map(|(k, v)| (*k, *v)).collect();
    let results: Mutex<Vec<DataQuality>> = Mutex::new(Vec::new());
    let first_error: Mutex<Option<(usize, MjolnirError)>> = Mutex::new(None);
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(thread_count as usize)
        .build()
        .map_err(|e| MjolnirError::Runtime(e.to_string()))?;
    pool.install(|| {
        work.par_iter().enumerate().for_each_init(
            || {
                let inputs = open_inputs(
                    ways_file,
                    edge_shapes_file,
                    edge_node_ids_file,
                    nodes_file,
                    edges_file,
                    cr_from_file,
                    cr_to_file,
                    linguistic_node_file,
                    keep_all_nodes || graph_nodes_only,
                );
                (inputs, DataQuality::new(""))
            },
            |(inputs, local), (i, tile)| {
                let res = match inputs {
                    Ok(inp) => build_tile(&ctx, inp, *tile, local),
                    Err(e) => Err(MjolnirError::Runtime(e.to_string())),
                };
                match res {
                    Ok(()) => {
                        let mut r = results.lock().expect("results lock");
                        r.push(std::mem::replace(local, DataQuality::new("")));
                    }
                    Err(e) => {
                        tracing::error!("Failed tile {}: {e}", tile.0);
                        let mut fe = first_error.lock().expect("error lock");
                        if fe.as_ref().is_none_or(|(j, _)| i < *j) {
                            *fe = Some((i, e));
                        }
                    }
                }
            },
        );
    });
    if let Some((_, e)) = first_error.into_inner().expect("error lock") {
        return Err(e);
    }
    tracing::info!("Finished");
    for s in results.into_inner().expect("results lock") {
        stats.add_statistics(&s);
    }
    stats.log_issues();
    Ok(())
}
