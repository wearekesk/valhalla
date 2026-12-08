//! Port of `src/mjolnir/pbfgraphparser.cc`: the three passes over the OSM PBF input (ways,
//! relations, nodes, plus the pedestrian-area way pass) that produce the `.bin` intermediates.
//!
//! The tag transform is a [`TagTransform`] (no Lua). PBF blobs are decoded in parallel with rayon
//! in batches, and the decoded objects are then fed to the single-threaded C++-equivalent state
//! machine in file order, so the output does not depend on the thread count.

mod names;
mod num;
pub(crate) mod reader;
mod strings;
mod way_handlers;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use baldr::complex_restriction::K_MAX_VIAS_PER_RESTRICTION;
use baldr::graphconstants::{
    K_AUTO_ACCESS, K_BICYCLE_ACCESS, K_BUS_ACCESS, K_EMERGENCY_ACCESS, K_MOPED_ACCESS,
    K_MOTORCYCLE_ACCESS, K_PEDESTRIAN_ACCESS, K_TAXI_ACCESS, K_TRUCK_ACCESS, K_WHEELCHAIR_ACCESS,
    NodeType, PronunciationAlphabet, RestrictionType, RoadClass, Surface, Use,
};
use baldr::tile_hierarchy::TileHierarchy;
use config::Config;
use prost::Message;
use tracing::{debug, info};

use crate::error::{MjolnirError, Result};
use crate::osmaccess::OSMAccess;
use crate::osmdata::{
    OSMAreaMember, OSMBSSNode, OSMBike, OSMData, OSMLaneConnectivity, OSMWayNode,
};
use crate::osmlinguistic::{OSMLinguistic, OSMLinguisticType as LingType};
use crate::osmnode::OSMNode;
use crate::osmnodelinguistic::OSMNodeLinguistic;
use crate::osmrestriction::OSMRestriction;
use crate::osmway::OSMWay;
use crate::seq::Sequence;
use crate::tags::graph::DefaultTransform;
use crate::tags::{TagTransform, Tags};
use crate::timeparsing::get_time_range;
use crate::util::{get_tag_tokens, get_tag_tokens_str};

use reader::{MemberType, OwnedNode, OwnedRelation, OwnedWay};
use strings::ParserStrings;

const IPA: u8 = PronunciationAlphabet::Ipa.0;
const NT_SAMPA: u8 = PronunciationAlphabet::NtSampa.0;
const KATAKANA: u8 = PronunciationAlphabet::Katakana.0;
const JEITA: u8 = PronunciationAlphabet::Jeita.0;
/// The four alphabets in `PronunciationAlphabet` order (`kIpa` .. `kNtSampa`).
const ALPHABETS: [u8; 4] = [IPA, KATAKANA, JEITA, NT_SAMPA];

fn lt(t: LingType) -> u8 {
    t as u8
}

/// The parser options read from the `mjolnir` config subtree.
#[derive(Debug, Clone)]
struct ParserConfig {
    include_platforms: bool,
    include_driveways: bool,
    include_construction: bool,
    pedestrian_areas: bool,
    infer_internal_intersections: bool,
    infer_turn_channels: bool,
    use_direction_on_ways: bool,
    allow_alt_name: bool,
    use_urban_tag: bool,
    use_rest_area: bool,
    use_admin_db: bool,
}

impl ParserConfig {
    fn new(pt: &Config) -> Self {
        Self {
            include_platforms: pt.get_or("include_platforms", false),
            include_driveways: pt.get_or("include_driveways", true),
            include_construction: pt.get_or("include_construction", false),
            pedestrian_areas: pt.get_or("pedestrian_areas", false),
            infer_internal_intersections: pt
                .get_or("data_processing.infer_internal_intersections", true),
            infer_turn_channels: pt.get_or("data_processing.infer_turn_channels", true),
            use_direction_on_ways: pt.get_or("data_processing.use_direction_on_ways", false),
            allow_alt_name: pt.get_or("data_processing.allow_alt_name", false),
            use_urban_tag: pt.get_or("data_processing.use_urban_tag", false),
            use_rest_area: pt.get_or("data_processing.use_rest_area", false),
            use_admin_db: pt.get_or("data_processing.use_admin_db", true),
        }
    }
}

/// The tag transform the parsers use for a `mjolnir` config subtree: the built-in graph.lua port,
/// with its tables optionally overridden. A Lua script cannot be used.
pub fn transform_from_config(pt: &Config) -> Result<DefaultTransform> {
    if let Some(name) = pt.get_optional::<String>("graph_lua_name") {
        return Err(MjolnirError::Runtime(format!(
            "mjolnir.graph_lua_name is set ({name}), but Lua tag transforms are not supported: \
             override the tag tables with mjolnir.tag_transform_tables (a TOML file) or implement \
             the mjolnir::tags::TagTransform trait"
        )));
    }
    match pt.get_optional::<String>("tag_transform_tables") {
        Some(path) => DefaultTransform::from_toml_path(&path),
        None => Ok(DefaultTransform::new()),
    }
}

fn concurrency(pt: &Config) -> usize {
    let hw = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    pt.get_or::<usize>("concurrency", hw).max(1)
}

/// Culdesac labelling for loop roads (C++ `culdesac_processor`).
#[derive(Default)]
struct CuldesacProcessor {
    node_to_loop_way: HashMap<u64, Vec<u64>>,
    loops_meta: HashMap<u64, LoopMeta>,
}

struct LoopMeta {
    way_index: usize,
    node_ids_of_intersections: HashSet<u64>,
}

impl CuldesacProcessor {
    fn add_candidate(&mut self, osm_way_id: u64, osm_way_index: usize, osm_node_ids: &[u64]) {
        self.loops_meta.entry(osm_way_id).or_insert(LoopMeta {
            way_index: osm_way_index,
            node_ids_of_intersections: HashSet::new(),
        });
        for &n in osm_node_ids {
            self.node_to_loop_way.entry(n).or_default().push(osm_way_id);
        }
    }

    fn clarify_and_fix(
        &mut self,
        way_nodes: &mut Sequence<OSMWayNode>,
        ways: &mut Sequence<OSMWay>,
    ) -> Result<()> {
        way_nodes.flush()?;
        ways.flush()?;
        let mut number_of_nodes = 0usize;
        let mut count_node = 0usize;
        let mut osm_way = OSMWay::default();
        for i in 0..way_nodes.size() {
            let way_node = way_nodes.get(i);
            if number_of_nodes == count_node {
                osm_way = ways.get(way_node.way_index as usize);
                number_of_nodes = osm_way.node_count() as usize;
                count_node = 0;
            }
            if let Some(loops) = self.node_to_loop_way.get(&way_node.node.osmid_) {
                for loop_way_id in loops {
                    if osm_way.way_id() != *loop_way_id
                        && osm_way.use_() == Use::Road
                        && let Some(meta) = self.loops_meta.get_mut(loop_way_id)
                    {
                        meta.node_ids_of_intersections.insert(way_node.node.osmid_);
                    }
                }
            }
            count_node += 1;
        }

        let mut number_of_culdesac = 0usize;
        for meta in self.loops_meta.values() {
            if meta.node_ids_of_intersections.len() <= 1 {
                let mut way = ways.get(meta.way_index);
                way.set_use(Use::Culdesac);
                ways.set(meta.way_index, way);
                number_of_culdesac += 1;
            }
        }
        info!(
            "Added {number_of_culdesac} culdesac roundabouts from {} candidates.",
            self.loops_meta.len()
        );
        Ok(())
    }
}

/// The output sequences the parser writes to (C++ `graph_parser::reset`).
#[derive(Default)]
struct Outputs {
    ways: Option<Sequence<OSMWay>>,
    way_nodes: Option<Sequence<OSMWayNode>>,
    access: Option<Sequence<OSMAccess>>,
    complex_restrictions_from: Option<Sequence<OSMRestriction>>,
    complex_restrictions_to: Option<Sequence<OSMRestriction>>,
    bss_nodes: Option<Sequence<OSMBSSNode>>,
    node_linguistics: Option<Sequence<OSMNodeLinguistic>>,
}

impl Outputs {
    fn flush(&mut self) -> Result<()> {
        if let Some(s) = self.ways.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.way_nodes.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.access.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.complex_restrictions_from.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.complex_restrictions_to.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.bss_nodes.as_mut() {
            s.flush()?;
        }
        if let Some(s) = self.node_linguistics.as_mut() {
            s.flush()?;
        }
        Ok(())
    }
}

fn missing(name: &str) -> MjolnirError {
    MjolnirError::Runtime(format!("graph_parser: the {name} sequence is not open"))
}

/// The C++ `graph_parser`.
struct GraphParser<'a> {
    cfg: ParserConfig,
    highway_cutoff_rc: RoadClass,
    transform: &'a dyn TagTransform,
    osmdata: &'a mut OSMData,
    out: Outputs,

    way: OSMWay,
    osmid: u64,
    osm_access: OSMAccess,
    s: ParserStrings,
    default_speed: f32,
    max_speed: f32,
    average_speed: f32,
    advisory_speed: f32,
    has_default_speed: bool,
    has_max_speed: bool,
    has_average_speed: bool,
    has_advisory_speed: bool,
    has_surface: bool,
    has_surface_tag: bool,
    has_tracktype_tag: bool,
    pronunciation_map: BTreeMap<(u8, u8), u32>,
    lang_map: BTreeMap<(u8, u8), u32>,
    has_user_tags: bool,
    has_pronunciation_tags: bool,

    current_way_node_index: usize,
    last_node: u64,
    last_way: u64,
    last_relation: u64,
    loop_nodes: HashMap<u64, usize>,
    culdesac: CuldesacProcessor,

    empty_node_tags: Rc<Tags>,
    empty_relation_tags: Tags,
}

impl<'a> GraphParser<'a> {
    fn new(pt: &Config, transform: &'a dyn TagTransform, osmdata: &'a mut OSMData) -> Self {
        let mut highway_cutoff_rc = RoadClass::Primary;
        for level in TileHierarchy::levels() {
            if level.name == "highway" {
                highway_cutoff_rc = level.importance;
            }
        }
        let empty = Tags::new();
        Self {
            cfg: ParserConfig::new(pt),
            highway_cutoff_rc,
            transform,
            osmdata,
            out: Outputs::default(),
            way: OSMWay::default(),
            osmid: 0,
            osm_access: OSMAccess::default(),
            s: ParserStrings::default(),
            default_speed: 0.0,
            max_speed: 0.0,
            average_speed: 0.0,
            advisory_speed: 0.0,
            has_default_speed: false,
            has_max_speed: false,
            has_average_speed: false,
            has_advisory_speed: false,
            has_surface: true,
            has_surface_tag: true,
            has_tracktype_tag: true,
            pronunciation_map: BTreeMap::new(),
            lang_map: BTreeMap::new(),
            has_user_tags: false,
            has_pronunciation_tags: false,
            current_way_node_index: 0,
            last_node: 0,
            last_way: 0,
            last_relation: 0,
            loop_nodes: HashMap::new(),
            culdesac: CuldesacProcessor::default(),
            empty_node_tags: Rc::new(transform.node(&empty)),
            empty_relation_tags: transform.relation(&empty),
        }
    }

    /// `graph_parser::reset`: replaces every output sequence (flushing the old ones first).
    fn reset(&mut self, out: Outputs) -> Result<()> {
        self.out.flush()?;
        self.out = out;
        if let Some(ling) = self.out.node_linguistics.as_mut() {
            // push empty struct at index 0
            ling.push_back(OSMNodeLinguistic::default())?;
            self.osmdata.node_linguistic_count += 1;
        }
        Ok(())
    }

    fn reset_counters(&mut self) {
        self.current_way_node_index = 0;
        self.last_node = 0;
        self.last_way = 0;
        self.last_relation = 0;
    }

    fn changeset(&mut self, changeset_id: u64) {
        self.osmdata.max_changeset_id_ = self.osmdata.max_changeset_id_.max(changeset_id);
    }

    fn get_pronunciation_index(&self, t: u8, alpha: u8) -> u32 {
        self.pronunciation_map
            .get(&(t, alpha))
            .copied()
            .unwrap_or(0)
    }

    fn get_lang_index(&self, t: u8, alpha: u8) -> u32 {
        self.lang_map.get(&(t, alpha)).copied().unwrap_or(0)
    }

    fn name_of(&self, index: u32) -> String {
        self.osmdata.name_offset_map.name(index).to_string()
    }

    // ---------------------------------------------------------------------------------------
    // bike share stations

    fn bss_node(&mut self, node: &OwnedNode) -> Result<()> {
        let osmid = node.id;
        if osmid < self.last_node {
            return Err(MjolnirError::Runtime("Detected unsorted input data".into()));
        }
        self.last_node = osmid;

        let empty = Rc::clone(&self.empty_node_tags);
        let transformed;
        let tags: &Tags = if node.tags.is_empty() {
            &empty
        } else {
            transformed = self.transform.node(&node.tags);
            &transformed
        };

        if tags.get("amenity").map(String::as_str) != Some("bicycle_rental") {
            return Ok(());
        }

        let mut n = OSMNode::new(osmid);
        n.set_latlng(node.lon(), node.lat());
        n.set_type(NodeType::BikeShare);
        let mut bss_info = proto::BikeShareStationInfo::default();
        for (k, v) in tags {
            match k.as_str() {
                "name" => bss_info.name.clone_from(v),
                "network" => bss_info.network.clone_from(v),
                "ref" => bss_info.r#ref.clone_from(v),
                "capacity" => {
                    let capacity = num::strtoul(v);
                    if capacity > 0 {
                        bss_info.capacity = capacity as u32;
                    }
                }
                "operator" => bss_info.operator.clone_from(v),
                _ => {}
            }
        }
        let buffer = bss_info.encode_to_vec();
        // the C++ stores the serialized protobuf bytes as a std::string in UniqueNames
        let bss_info_index = self.osmdata.node_names.index_bytes(&buffer);
        self.osmdata.node_name_count += 1;

        self.out
            .bss_nodes
            .as_mut()
            .ok_or_else(|| missing("bss_nodes"))?
            .push_back(OSMBSSNode::new(n, bss_info_index))?;
        Ok(())
    }

    // ---------------------------------------------------------------------------------------
    // nodes

    fn way_node_at(&self, i: usize) -> Result<OSMWayNode> {
        Ok(self
            .out
            .way_nodes
            .as_ref()
            .ok_or_else(|| missing("way_nodes"))?
            .get(i))
    }

    fn way_nodes_size(&self) -> usize {
        self.out.way_nodes.as_ref().map_or(0, Sequence::size)
    }

    fn node(&mut self, node: &OwnedNode) -> Result<()> {
        self.changeset(node.changeset);

        let osmid = node.id;
        if osmid < self.last_node {
            return Err(MjolnirError::Runtime("Detected unsorted input data".into()));
        }
        self.last_node = osmid;

        if self.current_way_node_index >= self.way_nodes_size() {
            return Ok(());
        }

        if osmid > self.way_node_at(self.current_way_node_index)?.node.osmid_ {
            let target = OSMWayNode {
                node: OSMNode::new(osmid),
                ..OSMWayNode::default()
            };
            let start = self.current_way_node_index;
            self.current_way_node_index = self
                .out
                .way_nodes
                .as_mut()
                .ok_or_else(|| missing("way_nodes"))?
                .find_first_of(&target, |a, b| a.node.osmid_ <= b.node.osmid_, start)?;
        }

        if self.current_way_node_index >= self.way_nodes_size()
            || osmid < self.way_node_at(self.current_way_node_index)?.node.osmid_
        {
            return Ok(());
        }

        let empty = Rc::clone(&self.empty_node_tags);
        let transformed;
        let tags: &Tags = if node.tags.is_empty() {
            &empty
        } else {
            transformed = self.transform.node(&node.tags);
            &transformed
        };

        let get = |k: &str| tags.get(k).map(String::as_str);
        let is_highway_junction = get("highway") == Some("motorway_junction");
        let maybe_named_junction = matches!(get("junction"), Some("named" | "yes"));
        let mut named_junction = false;
        let is_barrier_toll_booth = get("barrier") == Some("toll_booth");
        let is_highway_toll_gantry = get("highway") == Some("toll_gantry");
        let is_toll_node = is_barrier_toll_booth || is_highway_toll_gantry;
        let mut named_toll_node = false;

        let mut n = OSMNode::default();
        let mut linguistics = OSMNodeLinguistic::default();
        n.set_id(osmid);
        n.set_latlng(node.lon(), node.lat());
        let mut intersection = false;
        if is_highway_junction {
            n.set_type(NodeType::MotorWayJunction);
        }
        self.s.reset_for_node();

        for (key, value) in tags {
            let key = key.as_str();
            let is_lang_pronunciation = key.contains(":pronunciation");
            let has_tag = !value.is_empty();
            let mut set_type = |n: &mut OSMNode, t: NodeType, edge_count: &mut u64| {
                *edge_count += u64::from(!intersection);
                intersection = true;
                n.set_type(t);
            };
            match key {
                "highway" => {
                    n.set_traffic_signal(value == "traffic_signals");
                    n.set_stop_sign(value == "stop");
                    n.set_yield_sign(value == "give_way");
                }
                "forward_signal" => n.set_forward_signal(value == "true"),
                "backward_signal" => n.set_backward_signal(value == "true"),
                "forward_stop" => {
                    n.set_forward_stop(value == "true");
                    n.set_direction(true);
                }
                "backward_stop" => {
                    n.set_backward_stop(value == "true");
                    n.set_direction(true);
                }
                "forward_yield" => {
                    n.set_forward_yield(value == "true");
                    n.set_direction(true);
                }
                "backward_yield" => {
                    n.set_backward_yield(value == "true");
                    n.set_direction(true);
                }
                "stop" | "give_way" => n.set_minor(value == "minor"),
                "urban" if self.cfg.use_urban_tag => n.set_urban(value == "true"),
                "exit_to" if is_highway_junction && has_tag => {
                    let i = self.osmdata.node_names.index(value);
                    n.set_exit_to_index(i)?;
                    self.osmdata.node_exit_to_count += 1;
                }
                "ref" if is_highway_junction && has_tag => {
                    self.s.r#ref.clone_from(value);
                    self.osmdata.node_ref_count += 1;
                }
                "name"
                    if (is_highway_junction || maybe_named_junction || is_toll_node) && has_tag =>
                {
                    self.s.name.clone_from(value);
                    self.osmdata.node_name_count += 1;
                    named_junction = maybe_named_junction;
                    named_toll_node = is_toll_node;
                }
                "name:pronunciation" => self.s.name_ipa.clone_from(value),
                "name:pronunciation:nt-sampa" => self.s.name_nt_sampa.clone_from(value),
                "name:pronunciation:katakana" => self.s.name_katakana.clone_from(value),
                "name:pronunciation:jeita" => self.s.name_jeita.clone_from(value),
                "ref:pronunciation" => self.s.ref_ipa.clone_from(value),
                "ref:pronunciation:nt-sampa" => self.s.ref_nt_sampa.clone_from(value),
                "ref:pronunciation:katakana" => self.s.ref_katakana.clone_from(value),
                "ref:pronunciation:jeita" => self.s.ref_jeita.clone_from(value),
                "amenity" if value == "parking" => {
                    set_type(&mut n, NodeType::Parking, &mut self.osmdata.edge_count);
                }
                "gate" if value == "true" => {
                    set_type(&mut n, NodeType::Gate, &mut self.osmdata.edge_count);
                }
                "bollard" if value == "true" => {
                    set_type(&mut n, NodeType::Bollard, &mut self.osmdata.edge_count);
                }
                "toll_booth" if value == "true" => {
                    set_type(&mut n, NodeType::TollBooth, &mut self.osmdata.edge_count);
                }
                "border_control" if value == "true" => {
                    set_type(
                        &mut n,
                        NodeType::BorderControl,
                        &mut self.osmdata.edge_count,
                    );
                }
                "cash_only_toll" if value == "true" => {
                    set_type(&mut n, NodeType::TollBooth, &mut self.osmdata.edge_count);
                    n.set_cash_only_toll(true);
                }
                "toll_gantry" if value == "true" => {
                    set_type(&mut n, NodeType::TollGantry, &mut self.osmdata.edge_count);
                }
                "sump_buster" if value == "true" => {
                    set_type(&mut n, NodeType::SumpBuster, &mut self.osmdata.edge_count);
                }
                "building_entrance" if value == "true" => {
                    set_type(
                        &mut n,
                        NodeType::BuildingEntrance,
                        &mut self.osmdata.edge_count,
                    );
                }
                "elevator" if value == "true" => {
                    set_type(&mut n, NodeType::Elevator, &mut self.osmdata.edge_count);
                }
                "access_mask" => {
                    // the C++ lets std::invalid_argument escape here and abort the parse
                    let v = num::to_int(value).map_err(MjolnirError::Runtime)?;
                    n.set_access(v as u32);
                }
                "tagged_access" => {
                    let v = num::to_int(value).map_err(MjolnirError::Runtime)?;
                    n.set_tagged_access(v != 0);
                }
                "private" => n.set_private_access(value == "true"),
                _ if !is_lang_pronunciation => {
                    if key.starts_with("name:")
                        && (is_highway_junction || maybe_named_junction || is_toll_node)
                        && has_tag
                    {
                        if names::process_name_tag(
                            key,
                            value,
                            &mut self.s.name_w_lang,
                            &mut self.s.language,
                            false,
                        ) {
                            self.has_pronunciation_tags = true;
                        }
                        self.osmdata.node_name_count += 1;
                        named_junction = maybe_named_junction;
                    } else if key.starts_with("ref:") {
                        if names::process_name_tag(
                            key,
                            value,
                            &mut self.s.ref_w_lang,
                            &mut self.s.ref_language,
                            false,
                        ) {
                            self.has_pronunciation_tags = true;
                        }
                        self.osmdata.node_ref_count += 1;
                    }
                }
                _ => {
                    let alphabet = alphabet_of(key);
                    if key.starts_with("name:") {
                        self.process_pronunciation_tag(
                            LingType::NodeName,
                            alphabet,
                            key,
                            value,
                            Some(&mut linguistics),
                        );
                    } else if key.starts_with("ref:") {
                        self.process_pronunciation_tag(
                            LingType::NodeRef,
                            alphabet,
                            key,
                            value,
                            Some(&mut linguistics),
                        );
                    }
                }
            }
        }

        // begin name logic
        names::process_name(
            self.cfg.use_admin_db,
            &self.s.name_w_lang,
            &mut self.s.name,
            &mut self.s.language,
        );
        n.set_name_index(self.osmdata.node_names.index(&self.s.name))?;
        linguistics.set_name_lang_index(self.osmdata.node_names.index(&self.s.language));

        // begin ref logic
        names::process_name(
            self.cfg.use_admin_db,
            &self.s.ref_w_lang,
            &mut self.s.r#ref,
            &mut self.s.ref_language,
        );
        n.set_ref_index(self.osmdata.node_names.index(&self.s.r#ref))?;
        linguistics.set_ref_lang_index(self.osmdata.node_names.index(&self.s.ref_language));

        for (t, alpha, field) in [
            (LingType::NodeName, IPA, StrField::NameIpa),
            (LingType::NodeName, KATAKANA, StrField::NameKatakana),
            (LingType::NodeName, JEITA, StrField::NameJeita),
            (LingType::NodeName, NT_SAMPA, StrField::NameNtSampa),
            (LingType::NodeRef, IPA, StrField::RefIpa),
            (LingType::NodeRef, KATAKANA, StrField::RefKatakana),
            (LingType::NodeRef, JEITA, StrField::RefJeita),
            (LingType::NodeRef, NT_SAMPA, StrField::RefNtSampa),
        ] {
            let mut v = std::mem::take(field.get_mut(&mut self.s));
            self.process_pronunciation_name(t, alpha, &mut v, Some(&mut linguistics));
            *field.get_mut(&mut self.s) = v;
        }

        if !linguistics.is_empty() {
            n.set_linguistic_info_index(self.osmdata.node_linguistic_count as u32)?;
            self.out
                .node_linguistics
                .as_mut()
                .ok_or_else(|| missing("node_linguistics"))?
                .push_back(linguistics)?;
            self.osmdata.node_linguistic_count += 1;
        }

        n.set_named_intersection(named_junction || named_toll_node);

        let mut way_node = self.way_node_at(self.current_way_node_index)?;
        intersection = intersection || way_node.node.intersection();

        let size = self.way_nodes_size();
        if !intersection
            && self.current_way_node_index < size - 1
            && osmid
                == self
                    .way_node_at(self.current_way_node_index + 1)?
                    .node
                    .osmid_
        {
            intersection = true;
        }

        if intersection {
            n.set_intersection(true);
            self.osmdata.node_count += 1;
        }

        while self.current_way_node_index < size {
            way_node = self.way_node_at(self.current_way_node_index)?;
            if way_node.node.osmid_ != osmid {
                break;
            }
            // we need to keep the duplicate flag that way parsing set
            n.set_flat_loop(way_node.node.flat_loop());
            way_node.node = n;
            let idx = self.current_way_node_index;
            self.out
                .way_nodes
                .as_mut()
                .ok_or_else(|| missing("way_nodes"))?
                .set(idx, way_node);
            self.current_way_node_index += 1;
            self.osmdata.edge_count += u64::from(intersection);
        }
        self.osmdata.osm_node_count += 1;
        if self.osmdata.osm_node_count.is_multiple_of(5_000_000) {
            debug!("Processed {} nodes on ways", self.osmdata.osm_node_count);
        }
        self.osmdata.edge_count = self
            .osmdata
            .edge_count
            .wrapping_sub(u64::from(intersection));
        Ok(())
    }

    // ---------------------------------------------------------------------------------------
    // ways

    /// `graph_parser::transform_way`: runs on the rayon pool.
    fn transform_way(
        transform: &dyn TagTransform,
        empty_way_tags: &Tags,
        way: OwnedWay,
    ) -> Option<Way> {
        if way.nodes.len() < 2 {
            return None;
        }
        if way.nodes[0] == way.nodes[way.nodes.len() - 1]
            && way.raw_keys_any(&["building", "landuse", "leisure", "natural"])
        {
            return None;
        }
        let tags = if way.tags.is_empty() {
            empty_way_tags.clone()
        } else {
            transform.way(&way.tags)
        };
        if tags.is_empty() {
            return None;
        }
        Some(Way {
            osmid: way.id,
            nodes: way.nodes,
            tags,
            changeset_id: way.changeset,
        })
    }

    fn process_way(&mut self, w: &Way) -> Result<()> {
        self.changeset(w.changeset_id);
        self.osmid = w.osmid;
        if self.osmid < self.last_way {
            return Err(MjolnirError::Runtime("Detected unsorted input data".into()));
        }
        self.last_way = self.osmid;

        let nodes = &w.nodes;
        let tags = &w.tags;
        let tag = |k: &str| tags.get(k).map(String::as_str);

        if !self.cfg.pedestrian_areas && tag("pedestrian_area") == Some("true") {
            return Ok(());
        }

        // a non-numeric `use` throws std::invalid_argument, which is logged and ignored
        if let Some(use_value) = tag("use") {
            match num::to_int(use_value) {
                Ok(u) => {
                    let u = Use(u as u8);
                    if !self.cfg.include_driveways
                        && u == Use::Driveway
                        && tag("private") == Some("true")
                    {
                        return Ok(());
                    }
                    if !self.cfg.include_construction && u == Use::Construction {
                        return Ok(());
                    }
                    if !self.cfg.include_platforms && u == Use::Platform {
                        return Ok(());
                    }
                }
                Err(_) => {
                    if !self.cfg.include_driveways
                        || !self.cfg.include_construction
                        || !self.cfg.include_platforms
                    {
                        info!("invalid_argument thrown for way id: {}", self.osmid);
                    }
                }
            }
        }

        // Add the refs to the reference list and mark the nodes that care about when processing
        self.loop_nodes.clear();
        let ways_size = self
            .out
            .ways
            .as_ref()
            .ok_or_else(|| missing("ways"))?
            .size();
        let way_nodes = self
            .out
            .way_nodes
            .as_mut()
            .ok_or_else(|| missing("way_nodes"))?;
        let way_node_index = way_nodes.size();
        for (i, &node) in nodes.iter().enumerate() {
            let mut osm_node = OSMNode::new(node);
            let (first_index, inserted) = if let Some(&idx) = self.loop_nodes.get(&node) {
                (idx, false)
            } else {
                self.loop_nodes.insert(node, i);
                (i, true)
            };
            let flattening =
                first_index > 0 && i < nodes.len() - 1 && nodes[i + 1] == nodes[first_index - 1];
            let unflattening =
                i > 0 && first_index < nodes.len() - 1 && nodes[i - 1] == nodes[first_index + 1];
            osm_node.set_flat_loop(flattening || unflattening);
            osm_node.set_intersection(i == 0 || i == nodes.len() - 1);

            way_nodes.push_back(OSMWayNode {
                node: osm_node,
                way_index: ways_size as u32,
                way_shape_node_index: i as u32,
            })?;

            if !inserted {
                // We'll make an intersection in the middle of the loop
                let mid = way_node_index + (i + first_index) / 2;
                let mut wn = way_nodes.get(mid);
                wn.node.set_intersection(true);
                way_nodes.set(mid, wn);
                self.loop_nodes.insert(node, i);
            }
        }
        self.osmdata.osm_way_count += 1;
        self.osmdata.osm_way_node_count += nodes.len() as u64;

        self.default_speed = 0.0;
        self.max_speed = 0.0;
        self.average_speed = 0.0;
        self.advisory_speed = 0.0;
        self.has_default_speed = false;
        self.has_max_speed = false;
        self.has_average_speed = false;
        self.has_advisory_speed = false;
        self.has_surface = true;
        self.s.reset_for_way();

        self.way = OSMWay::new(self.osmid);
        self.way.set_node_count(nodes.len() as u32);
        self.osm_access = OSMAccess::new(self.osmid);
        self.pronunciation_map.clear();
        self.lang_map.clear();
        self.has_user_tags = false;
        self.has_pronunciation_tags = false;

        self.has_surface_tag = tags.contains_key("surface");
        if !self.has_surface_tag {
            self.has_surface = false;
        }
        self.has_tracktype_tag = tags.contains_key("tracktype");

        self.way.set_drive_on_right(true); // default

        for (key, value) in tags {
            self.way_tag(key, value);
        }

        if !self.cfg.use_direction_on_ways {
            let right = lt(LingType::RefRight);
            let left = lt(LingType::RefLeft);
            let r = lt(LingType::Ref);
            for alpha in [IPA, KATAKANA, JEITA, NT_SAMPA] {
                if self.get_pronunciation_index(right, alpha) != 0
                    && self.get_pronunciation_index(left, alpha) != 0
                {
                    let v = self.name_of(self.get_pronunciation_index(r, alpha));
                    match alpha {
                        IPA => self.s.ref_ipa = v,
                        KATAKANA => self.s.ref_katakana = v,
                        JEITA => self.s.ref_jeita = v,
                        _ => self.s.ref_nt_sampa = v,
                    }
                    self.pronunciation_map.insert((r, alpha), 0);
                }
            }
        }

        if self.cfg.use_rest_area
            && self.s.service == "rest_area"
            && self.way.use_() != Use::Construction
        {
            if self.s.amenity == "yes" {
                self.way.set_use(Use::ServiceArea);
            } else {
                self.way.set_use(Use::RestArea);
            }
        }

        if self.cfg.use_direction_on_ways {
            if !self.s.r#ref.is_empty() {
                self.s.r#ref = names::merge_direction(&self.s.r#ref, &self.s.direction);
            }
            if !self.s.int_ref.is_empty() {
                self.s.int_ref = names::merge_direction(&self.s.int_ref, &self.s.int_direction);
            }
            for (alpha, int_ref) in [
                (IPA, false),
                (IPA, true),
                (KATAKANA, false),
                (KATAKANA, true),
                (NT_SAMPA, false),
                (NT_SAMPA, true),
                (JEITA, false),
                (JEITA, true),
            ] {
                let (r, d) = self.ref_direction_pronunciation(alpha, int_ref);
                if !r.is_empty() {
                    let merged = names::merge_direction(&r, &d);
                    let t = if int_ref {
                        lt(LingType::IntRef)
                    } else {
                        lt(LingType::Ref)
                    };
                    let i = self.osmdata.name_offset_map.index(&merged);
                    self.pronunciation_map.insert((t, alpha), i);
                }
            }
        }

        // add int_refs to the end of the refs for now.  makes sure that we don't add dups.
        if !self.s.int_ref.is_empty() {
            let tmp = names::append_missing_tokens(&self.s.r#ref, &self.s.int_ref);
            if !tmp.is_empty() {
                self.s.r#ref = tmp;
            }
            self.way.set_int_ref_index(0);
        }

        self.merge_ref_pronunciations();

        self.process_mtb_and_surface(tags);
        self.process_speeds();

        // ferries / auto trains need to be set to highway cut off in config.
        if self.way.ferry() || self.way.rail() {
            self.way.set_road_class(self.highway_cutoff_rc);
        }

        // Delete the name from from name field if it exists in the ref.
        if !self.s.name.is_empty() && !self.s.r#ref.is_empty() {
            let refs = get_tag_tokens(&self.s.r#ref, ';');
            let mut tmp = String::new();
            for name in get_tag_tokens(&self.s.name, ';') {
                if !refs.contains(&name) {
                    if !tmp.is_empty() {
                        tmp.push(';');
                    }
                    tmp.push_str(&name);
                }
            }
            self.s.name = tmp;
        }

        // edge case.  name = name:<lg> and we contain a -  or /
        if self.s.name == self.s.name_w_lang
            && !self.s.name.is_empty()
            && get_tag_tokens(&self.s.language, ';').len() == 1
        {
            let names = if self.s.name_w_lang.contains(" - ") {
                Some(get_tag_tokens_str(&self.s.name_w_lang, " - "))
            } else if self.s.name_w_lang.contains(" / ") {
                Some(get_tag_tokens_str(&self.s.name_w_lang, " / "))
            } else {
                None
            };
            if let Some(names) = names {
                let mut tmp = String::new();
                let mut l = String::new();
                for name in &names {
                    if !tmp.is_empty() {
                        tmp.push(';');
                        l.push(';');
                    }
                    tmp.push_str(name);
                    l.push_str(&self.s.language);
                }
                if !tmp.is_empty() {
                    self.s.name.clone_from(&tmp);
                    self.s.name_w_lang = tmp;
                    self.s.language = l;
                }
            }
        }

        self.finish_way_names();
        self.finish_way_pronunciations();

        // Infer cul-de-sac if a road edge is a loop and is low classification.
        if !self.way.roundabout()
            && self.loop_nodes.len() != nodes.len()
            && self.way.use_() == Use::Road
            && self.way.road_class() > RoadClass::Tertiary
        {
            self.culdesac
                .add_candidate(self.way.way_id(), ways_size, nodes);
        }

        if self.has_user_tags {
            self.way.set_has_user_tags(true);
            self.out
                .access
                .as_mut()
                .ok_or_else(|| missing("access"))?
                .push_back(self.osm_access)?;
        }

        if self.has_pronunciation_tags {
            self.way.set_has_pronunciation_tags(true);
            for (&(t, a), &offset) in &self.pronunciation_map {
                if offset != 0 {
                    self.osmdata
                        .pronunciations
                        .insert(self.osmid, OSMLinguistic::new(t, a, offset));
                }
            }
            for (&(t, a), &offset) in &self.lang_map {
                if offset != 0 {
                    self.osmdata
                        .langs
                        .insert(self.osmid, OSMLinguistic::new(t, a, offset));
                }
            }
        }

        let way = self.way;
        self.out
            .ways
            .as_mut()
            .ok_or_else(|| missing("ways"))?
            .push_back(way)?;
        Ok(())
    }

    fn ref_direction_pronunciation(&self, alpha: u8, int_ref: bool) -> (String, String) {
        let s = &self.s;
        let (r, d) = match (alpha, int_ref) {
            (IPA, true) => (&s.int_ref_ipa, &s.int_direction_pronunciation),
            (KATAKANA, true) => (&s.int_ref_katakana, &s.int_direction_pronunciation_katakana),
            (NT_SAMPA, true) => (&s.int_ref_nt_sampa, &s.int_direction_pronunciation_nt_sampa),
            (_, true) => (&s.int_ref_jeita, &s.int_direction_pronunciation_jeita),
            (IPA, false) => (&s.ref_ipa, &s.direction_pronunciation),
            (KATAKANA, false) => (&s.ref_katakana, &s.direction_pronunciation_katakana),
            (NT_SAMPA, false) => (&s.ref_nt_sampa, &s.direction_pronunciation_nt_sampa),
            (_, false) => (&s.ref_jeita, &s.direction_pronunciation_jeita),
        };
        (r.clone(), d.clone())
    }

    /// `MergeRefPronunciations`.
    fn merge_ref_pronunciations(&mut self) {
        for alpha in ALPHABETS {
            let int_t = lt(LingType::IntRef);
            let ref_t = lt(LingType::Ref);
            let index = self.get_pronunciation_index(int_t, alpha);
            if index == 0 {
                continue;
            }
            let base = self.name_of(self.get_pronunciation_index(ref_t, alpha));
            let tmp = names::append_missing_tokens(&base, &self.name_of(index));
            if !tmp.is_empty() {
                let i = self.osmdata.name_offset_map.index(&tmp);
                self.pronunciation_map.insert((ref_t, alpha), i);
            }
            self.pronunciation_map.insert((int_t, alpha), 0);
        }
    }

    fn process_mtb_and_surface(&mut self, tags: &Tags) {
        let mtb_scale = tags.get("mtb:scale");
        let has_mtb_scale = mtb_scale.is_some();
        if let Some(v) = mtb_scale {
            if num::try_to_int(v).is_some_and(|s| s >= 0) {
                let scale = num::try_to_int(v).unwrap_or(0) as u32;
                if scale == 0 {
                    self.way.set_surface(Surface::Dirt);
                } else if scale == 1 {
                    self.way.set_surface(Surface::Gravel);
                } else {
                    self.way.set_surface(Surface::Path);
                }
                self.has_surface = true;
                let access = scale < baldr::graphconstants::K_MAX_MTB_SCALE;
                if access && !self.way.oneway_reverse() && self.way.use_() != Use::Construction {
                    self.way.set_bike_forward(true);
                }
                if access && !self.way.oneway() && self.way.use_() != Use::Construction {
                    self.way.set_bike_backward(true);
                }
            } else {
                debug!("Cannot parse int for mtb:scale value: {v}");
            }
        }

        let mtb_uphill_scale = tags.get("mtb:scale:uphill");
        let has_mtb_uphill_scale = mtb_uphill_scale.is_some();
        if let Some(v) = mtb_uphill_scale {
            if num::try_to_int(v).is_some_and(|s| s >= 0) {
                let scale = num::try_to_int(v).unwrap_or(0) as u32;
                if !has_mtb_scale {
                    if scale < 2 {
                        self.way.set_surface(Surface::Gravel);
                    } else {
                        self.way.set_surface(Surface::Path);
                    }
                    self.has_surface = true;
                }
                let access = scale < baldr::graphconstants::K_MAX_MTB_UPHILL_SCALE;
                if access && !self.way.oneway_reverse() && self.way.use_() != Use::Construction {
                    self.way.set_bike_forward(true);
                }
                if access && !self.way.oneway() && self.way.use_() != Use::Construction {
                    self.way.set_bike_backward(true);
                }
            } else {
                debug!("Cannot parse int for mtb:uphill:scale value: {v}");
            }
        }

        let has_mtb_imba = tags.contains_key("mtb:scale:imba");
        if has_mtb_imba
            && !has_mtb_scale
            && !has_mtb_uphill_scale
            && self.way.use_() != Use::Construction
        {
            if !self.way.oneway_reverse() {
                self.way.set_bike_forward(true);
            }
            if !self.way.oneway() {
                self.way.set_bike_backward(true);
            }
        }

        let has_mtb_desc = tags.contains_key("mtb:description");
        if has_mtb_desc
            && !has_mtb_scale
            && !has_mtb_uphill_scale
            && !has_mtb_imba
            && self.way.use_() != Use::Construction
        {
            if !self.way.oneway_reverse() {
                self.way.set_bike_forward(true);
            }
            if !self.way.oneway() {
                self.way.set_bike_backward(true);
            }
        }

        if !self.has_surface {
            if tags.contains_key("sac_scale") {
                self.way.set_surface(Surface::Path);
            } else {
                let rc = self.way.road_class();
                if rc == RoadClass::Motorway
                    || rc == RoadClass::Trunk
                    || rc == RoadClass::Primary
                    || rc == RoadClass::Secondary
                    || rc == RoadClass::Tertiary
                    || rc == RoadClass::Unclassified
                    || rc == RoadClass::Residential
                {
                    self.way.set_surface(Surface::PavedSmooth);
                } else {
                    let u = self.way.use_();
                    let surface = if [
                        Use::Footway,
                        Use::Pedestrian,
                        Use::Sidewalk,
                        Use::Path,
                        Use::Bridleway,
                    ]
                    .contains(&u)
                    {
                        Surface::Compacted
                    } else if u == Use::Track {
                        Surface::Dirt
                    } else if [
                        Use::Road,
                        Use::ParkingAisle,
                        Use::Driveway,
                        Use::Alley,
                        Use::EmergencyAccess,
                        Use::DriveThru,
                        Use::LivingStreet,
                        Use::ServiceRoad,
                        Use::CycleStreet,
                    ]
                    .contains(&u)
                    {
                        Surface::PavedSmooth
                    } else {
                        // Cycleway, Steps and everything else
                        Surface::Paved
                    };
                    self.way.set_surface(surface);
                }
            }
        }
    }

    fn process_speeds(&mut self) {
        if self.has_average_speed {
            self.way.set_speed(self.average_speed);
        } else if self.has_advisory_speed {
            self.way.set_speed(self.advisory_speed);
        } else if self.has_max_speed
            && self.max_speed != f32::from(baldr::graphconstants::K_UNLIMITED_SPEED_LIMIT)
        {
            self.way.set_speed(self.max_speed);
        } else if self.has_default_speed
            && !self.way.forward_tagged_speed()
            && !self.way.backward_tagged_speed()
        {
            self.way.set_speed(self.default_speed);
        }

        if self.has_max_speed {
            self.way.set_speed_limit(self.max_speed);
        }

        if self.way.forward_tagged_speed() && !self.way.backward_tagged_speed() {
            if self.way.oneway() {
                self.way.set_speed(self.default_speed);
            } else {
                self.way
                    .set_backward_speed(f32::from(self.way.forward_speed()));
                self.way.set_backward_tagged_speed(true);
            }
        } else if !self.way.forward_tagged_speed() && self.way.backward_tagged_speed() {
            if self.way.oneway() {
                self.way.set_speed(self.default_speed);
            } else {
                self.way
                    .set_forward_speed(f32::from(self.way.backward_speed()));
                self.way.set_forward_tagged_speed(true);
            }
        }
    }

    /// The name / ref / destination index assignment at the end of `graph_parser::way`.
    fn finish_way_names(&mut self) {
        let adm = self.cfg.use_admin_db;
        macro_rules! idx {
            ($field:ident) => {
                self.osmdata.name_offset_map.index(&self.s.$field)
            };
        }
        macro_rules! group {
            ($w_lang:ident, $name:ident, $lang:ident, $set:ident, $set_lang:ident;
             $( $lr_w_lang:ident, $lr_name:ident, $lr_lang:ident, $lr_set:ident, $lr_set_lang:ident );*) => {{
                let l = self.s.$lang.clone();
                names::process_name(adm, &self.s.$w_lang, &mut self.s.$name, &mut self.s.$lang);
                let i = idx!($name);
                self.way.$set(i);
                let i = idx!($lang);
                self.way.$set_lang(i);
                $(
                    names::process_lrfb_name(
                        adm,
                        &self.s.$lr_w_lang,
                        &self.s.$w_lang,
                        &l,
                        &mut self.s.$lr_name,
                        &mut self.s.$lr_lang,
                    );
                    let i = idx!($lr_name);
                    self.way.$lr_set(i);
                    let i = idx!($lr_lang);
                    self.way.$lr_set_lang(i);
                )*
            }};
        }
        group!(name_w_lang, name, language, set_name_index, set_name_lang_index;
            name_left_w_lang, name_left, lang_left, set_name_left_index, set_name_left_lang_index;
            name_right_w_lang, name_right, lang_right, set_name_right_index, set_name_right_lang_index;
            name_forward_w_lang, name_forward, lang_forward, set_name_forward_index, set_name_forward_lang_index;
            name_backward_w_lang, name_backward, lang_backward, set_name_backward_index, set_name_backward_lang_index);
        group!(official_name_w_lang, official_name, official_language, set_official_name_index, set_official_name_lang_index;
            official_name_left_w_lang, official_name_left, official_lang_left, set_official_name_left_index, set_official_name_left_lang_index;
            official_name_right_w_lang, official_name_right, official_lang_right, set_official_name_right_index, set_official_name_right_lang_index);
        group!(alt_name_w_lang, alt_name, alt_language, set_alt_name_index, set_alt_name_lang_index;
            alt_name_left_w_lang, alt_name_left, alt_lang_left, set_alt_name_left_index, set_alt_name_left_lang_index;
            alt_name_right_w_lang, alt_name_right, alt_lang_right, set_alt_name_right_index, set_alt_name_right_lang_index);
        group!(ref_w_lang, r#ref, ref_language, set_ref_index, set_ref_lang_index;
            ref_left_w_lang, ref_left, ref_lang_left, set_ref_left_index, set_ref_left_lang_index;
            ref_right_w_lang, ref_right, ref_lang_right, set_ref_right_index, set_ref_right_lang_index);
        group!(int_ref_w_lang, int_ref, int_ref_language, set_int_ref_index, set_int_ref_lang_index;
            int_ref_left_w_lang, int_ref_left, int_ref_lang_left, set_int_ref_left_index, set_int_ref_left_lang_index;
            int_ref_right_w_lang, int_ref_right, int_ref_lang_right, set_int_ref_right_index, set_int_ref_right_lang_index);
        group!(tunnel_name_w_lang, tunnel_name, tunnel_language, set_tunnel_name_index, set_tunnel_name_lang_index;
            tunnel_name_left_w_lang, tunnel_name_left, tunnel_lang_left, set_tunnel_name_left_index, set_tunnel_name_left_lang_index;
            tunnel_name_right_w_lang, tunnel_name_right, tunnel_lang_right, set_tunnel_name_right_index, set_tunnel_name_right_lang_index);
    }

    fn finish_way_pronunciations(&mut self) {
        use StrField as F;
        // (type, the type's own pronunciations, then the LRFB variants)
        let groups: [(LingType, [F; 4], &[(LingType, [F; 4])]); 5] = [
            (
                LingType::Name,
                [F::NameIpa, F::NameKatakana, F::NameJeita, F::NameNtSampa],
                &[
                    (
                        LingType::NameLeft,
                        [
                            F::NameLeftIpa,
                            F::NameLeftKatakana,
                            F::NameLeftJeita,
                            F::NameLeftNtSampa,
                        ],
                    ),
                    (
                        LingType::NameRight,
                        [
                            F::NameRightIpa,
                            F::NameRightKatakana,
                            F::NameRightJeita,
                            F::NameRightNtSampa,
                        ],
                    ),
                    (
                        LingType::NameBackward,
                        [
                            F::NameBackwardIpa,
                            F::NameBackwardKatakana,
                            F::NameBackwardJeita,
                            F::NameBackwardNtSampa,
                        ],
                    ),
                    (
                        LingType::NameForward,
                        [
                            F::NameForwardIpa,
                            F::NameForwardKatakana,
                            F::NameForwardJeita,
                            F::NameForwardNtSampa,
                        ],
                    ),
                ],
            ),
            (
                LingType::AltName,
                [
                    F::AltNameIpa,
                    F::AltNameKatakana,
                    F::AltNameJeita,
                    F::AltNameNtSampa,
                ],
                &[
                    (
                        LingType::AltNameLeft,
                        [
                            F::AltNameLeftIpa,
                            F::AltNameLeftKatakana,
                            F::AltNameLeftJeita,
                            F::AltNameLeftNtSampa,
                        ],
                    ),
                    (
                        LingType::AltNameRight,
                        [
                            F::AltNameRightIpa,
                            F::AltNameRightKatakana,
                            F::AltNameRightJeita,
                            F::AltNameRightNtSampa,
                        ],
                    ),
                ],
            ),
            (
                LingType::OfficialName,
                [
                    F::OfficialNameIpa,
                    F::OfficialNameKatakana,
                    F::OfficialNameJeita,
                    F::OfficialNameNtSampa,
                ],
                &[
                    (
                        LingType::OfficialNameLeft,
                        [
                            F::OfficialNameLeftIpa,
                            F::OfficialNameLeftKatakana,
                            F::OfficialNameLeftJeita,
                            F::OfficialNameLeftNtSampa,
                        ],
                    ),
                    (
                        LingType::OfficialNameRight,
                        [
                            F::OfficialNameRightIpa,
                            F::OfficialNameRightKatakana,
                            F::OfficialNameRightJeita,
                            F::OfficialNameRightNtSampa,
                        ],
                    ),
                ],
            ),
            (
                LingType::TunnelName,
                [
                    F::TunnelNameIpa,
                    F::TunnelNameKatakana,
                    F::TunnelNameJeita,
                    F::TunnelNameNtSampa,
                ],
                &[
                    (
                        LingType::TunnelNameLeft,
                        [
                            F::TunnelNameLeftIpa,
                            F::TunnelNameLeftKatakana,
                            F::TunnelNameLeftJeita,
                            F::TunnelNameLeftNtSampa,
                        ],
                    ),
                    (
                        LingType::TunnelNameRight,
                        [
                            F::TunnelNameRightIpa,
                            F::TunnelNameRightKatakana,
                            F::TunnelNameRightJeita,
                            F::TunnelNameRightNtSampa,
                        ],
                    ),
                ],
            ),
            (
                LingType::Ref,
                [F::RefIpa, F::RefKatakana, F::RefJeita, F::RefNtSampa],
                &[
                    (
                        LingType::RefLeft,
                        [
                            F::RefLeftIpa,
                            F::RefLeftKatakana,
                            F::RefLeftJeita,
                            F::RefLeftNtSampa,
                        ],
                    ),
                    (
                        LingType::RefRight,
                        [
                            F::RefRightIpa,
                            F::RefRightKatakana,
                            F::RefRightJeita,
                            F::RefRightNtSampa,
                        ],
                    ),
                ],
            ),
        ];

        // the C++ passes the *name* katakana language (`katakana_lang`) for the forward katakana
        // destination below; keep that
        let mut name_katakana_lang = String::new();
        for (t, own, lrfb) in groups {
            // snapshot of the type's pronunciation and language before ProcessPronunciationName
            let base: Vec<(String, String)> = ALPHABETS
                .iter()
                .map(|&a| {
                    (
                        self.name_of(self.get_pronunciation_index(lt(t), a)),
                        self.name_of(self.get_lang_index(lt(t), a)),
                    )
                })
                .collect();
            if t == LingType::Name {
                name_katakana_lang.clone_from(&base[1].1);
            }
            if t != LingType::Ref || !self.cfg.use_direction_on_ways {
                for (k, &a) in ALPHABETS.iter().enumerate() {
                    self.ppn(t, a, own[k]);
                }
            }
            for &(lt_type, fields) in lrfb {
                for (k, &a) in ALPHABETS.iter().enumerate() {
                    let v = fields[k].get_mut(&mut self.s).clone();
                    self.process_pronunciation_lrfb_name(&base[k].0, &base[k].1, &v, lt_type, a);
                }
            }
        }

        // begin destination logic
        let adm = self.cfg.use_admin_db;
        macro_rules! dest {
            ($w_lang:ident, $name:ident, $lang:ident, $set:ident, $set_lang:ident) => {{
                names::process_name(adm, &self.s.$w_lang, &mut self.s.$name, &mut self.s.$lang);
                let i = self.osmdata.name_offset_map.index(&self.s.$name);
                self.way.$set(i);
                let i = self.osmdata.name_offset_map.index(&self.s.$lang);
                self.way.$set_lang(i);
            }};
        }
        dest!(
            destination_w_lang,
            destination,
            destination_language,
            set_destination_index,
            set_destination_lang_index
        );
        dest!(
            destination_forward_w_lang,
            destination_forward,
            destination_forward_language,
            set_destination_forward_index,
            set_destination_forward_lang_index
        );
        dest!(
            destination_backward_w_lang,
            destination_backward,
            destination_backward_language,
            set_destination_backward_index,
            set_destination_backward_lang_index
        );
        dest!(
            junction_ref_w_lang,
            junction_ref,
            junction_ref_language,
            set_junction_ref_index,
            set_junction_ref_lang_index
        );
        dest!(
            junction_name_w_lang,
            junction_name,
            junction_name_language,
            set_junction_name_index,
            set_junction_name_lang_index
        );
        dest!(
            destination_ref_w_lang,
            destination_ref,
            destination_ref_language,
            set_destination_ref_index,
            set_destination_ref_lang_index
        );
        dest!(
            destination_ref_to_w_lang,
            destination_ref_to,
            destination_ref_to_language,
            set_destination_ref_to_index,
            set_destination_ref_to_lang_index
        );
        dest!(
            destination_street_to_w_lang,
            destination_street_to,
            destination_street_to_language,
            set_destination_street_to_index,
            set_destination_street_to_lang_index
        );
        dest!(
            destination_street_w_lang,
            destination_street,
            destination_street_language,
            set_destination_street_index,
            set_destination_street_lang_index
        );

        let t = lt(LingType::Destination);
        let dest_base: Vec<(String, String)> = ALPHABETS
            .iter()
            .map(|&a| {
                (
                    self.name_of(self.get_pronunciation_index(t, a)),
                    self.name_of(self.get_lang_index(t, a)),
                )
            })
            .collect();
        for (k, &a) in ALPHABETS.iter().enumerate() {
            let f = [
                F::DestinationIpa,
                F::DestinationKatakana,
                F::DestinationJeita,
                F::DestinationNtSampa,
            ][k];
            self.ppn(LingType::Destination, a, f);
        }
        for (lt_type, fields) in [
            (
                LingType::DestinationForward,
                [
                    F::DestinationForwardIpa,
                    F::DestinationForwardKatakana,
                    F::DestinationForwardJeita,
                    F::DestinationForwardNtSampa,
                ],
            ),
            (
                LingType::DestinationBackward,
                [
                    F::DestinationBackwardIpa,
                    F::DestinationBackwardKatakana,
                    F::DestinationBackwardJeita,
                    F::DestinationBackwardNtSampa,
                ],
            ),
        ] {
            for (k, &a) in ALPHABETS.iter().enumerate() {
                if fields[k].get_mut(&mut self.s).is_empty() {
                    self.ppn(lt_type, a, fields[k]);
                } else {
                    let lang = if lt_type == LingType::DestinationForward && a == KATAKANA {
                        name_katakana_lang.clone()
                    } else {
                        dest_base[k].1.clone()
                    };
                    let v = fields[k].get_mut(&mut self.s).clone();
                    self.process_pronunciation_lrfb_name(&dest_base[k].0, &lang, &v, lt_type, a);
                }
            }
        }
        for (lt_type, fields) in [
            (
                LingType::DestinationRef,
                [
                    F::DestinationRefIpa,
                    F::DestinationRefKatakana,
                    F::DestinationRefJeita,
                    F::DestinationRefNtSampa,
                ],
            ),
            (
                LingType::DestinationRefTo,
                [
                    F::DestinationRefToIpa,
                    F::DestinationRefToKatakana,
                    F::DestinationRefToJeita,
                    F::DestinationRefToNtSampa,
                ],
            ),
            (
                LingType::DestinationStreet,
                [
                    F::DestinationStreetIpa,
                    F::DestinationStreetKatakana,
                    F::DestinationStreetJeita,
                    F::DestinationStreetNtSampa,
                ],
            ),
            (
                LingType::DestinationStreetTo,
                [
                    F::DestinationStreetToIpa,
                    F::DestinationStreetToKatakana,
                    F::DestinationStreetToJeita,
                    F::DestinationStreetToNtSampa,
                ],
            ),
            (
                LingType::JunctionRef,
                [
                    F::JunctionRefIpa,
                    F::JunctionRefKatakana,
                    F::JunctionRefJeita,
                    F::JunctionRefNtSampa,
                ],
            ),
            (
                LingType::JunctionName,
                [
                    F::JunctionNameIpa,
                    F::JunctionNameKatakana,
                    F::JunctionNameJeita,
                    F::JunctionNameNtSampa,
                ],
            ),
        ] {
            for (k, &a) in ALPHABETS.iter().enumerate() {
                self.ppn(lt_type, a, fields[k]);
            }
        }
    }

    /// `ProcessPronunciationName` on one of the parser's string members.
    fn ppn(&mut self, t: LingType, alpha: u8, field: StrField) {
        let mut v = std::mem::take(field.get_mut(&mut self.s));
        self.process_pronunciation_name(t, alpha, &mut v, None);
        *field.get_mut(&mut self.s) = v;
    }

    // ---------------------------------------------------------------------------------------
    // pronunciations

    fn ling_indices(ling: &OSMNodeLinguistic, t: LingType, alpha: u8) -> (u32, u32) {
        match (t, alpha) {
            (LingType::NodeName, IPA) => (
                ling.name_pronunciation_ipa_index(),
                ling.name_pronunciation_ipa_lang_index(),
            ),
            (LingType::NodeName, KATAKANA) => (
                ling.name_pronunciation_katakana_index(),
                ling.name_pronunciation_katakana_lang_index(),
            ),
            (LingType::NodeName, JEITA) => (
                ling.name_pronunciation_jeita_index(),
                ling.name_pronunciation_jeita_lang_index(),
            ),
            (LingType::NodeName, NT_SAMPA) => (
                ling.name_pronunciation_nt_sampa_index(),
                ling.name_pronunciation_nt_sampa_lang_index(),
            ),
            (LingType::NodeRef, IPA) => (
                ling.ref_pronunciation_ipa_index(),
                ling.ref_pronunciation_ipa_lang_index(),
            ),
            (LingType::NodeRef, KATAKANA) => (
                ling.ref_pronunciation_katakana_index(),
                ling.ref_pronunciation_katakana_lang_index(),
            ),
            (LingType::NodeRef, JEITA) => (
                ling.ref_pronunciation_jeita_index(),
                ling.ref_pronunciation_jeita_lang_index(),
            ),
            (LingType::NodeRef, NT_SAMPA) => (
                ling.ref_pronunciation_nt_sampa_index(),
                ling.ref_pronunciation_nt_sampa_lang_index(),
            ),
            _ => (0, 0),
        }
    }

    /// Looks up the current pronunciation/language strings for `(t, alpha)`, from the node
    /// linguistics (node names) or the way maps (way names).
    fn current_pronunciation(
        &self,
        t: LingType,
        alpha: u8,
        linguistics: Option<&OSMNodeLinguistic>,
    ) -> (String, String) {
        let (name, lang) = match linguistics {
            Some(l) => Self::ling_indices(l, t, alpha),
            None => (
                self.get_pronunciation_index(lt(t), alpha),
                self.get_lang_index(lt(t), alpha),
            ),
        };
        let lookup = |i: u32| -> String {
            if i == 0 {
                String::new()
            } else if linguistics.is_some() {
                self.osmdata.node_names.name(i).to_string()
            } else {
                self.name_of(i)
            }
        };
        (lookup(name), lookup(lang))
    }

    /// `ProcessPronunciationTag`.
    fn process_pronunciation_tag(
        &mut self,
        t: LingType,
        alpha: u8,
        key: &str,
        value: &str,
        linguistics: Option<&mut OSMNodeLinguistic>,
    ) {
        let (mut name_w_lang, mut language) =
            self.current_pronunciation(t, alpha, linguistics.as_deref());
        if names::process_name_tag(key, value, &mut name_w_lang, &mut language, true) {
            self.has_pronunciation_tags = true;
        }
        self.save_pronunciation_data(lt(t), alpha, &name_w_lang, &language, linguistics);
    }

    /// `ProcessLeftRightPronunciationTag`.
    fn process_left_right_pronunciation_tag(
        &mut self,
        t: LingType,
        alpha: u8,
        key: &str,
        value: &str,
    ) {
        let (mut name_w_lang, mut language) = self.current_pronunciation(t, alpha, None);
        if names::process_left_right_name_tag(
            self.cfg.use_admin_db,
            key,
            value,
            &mut name_w_lang,
            &mut language,
            true,
        ) {
            self.has_pronunciation_tags = true;
        }
        self.save_pronunciation_data(lt(t), alpha, &name_w_lang, &language, None);
    }

    /// `SavePronunciationData`.
    fn save_pronunciation_data(
        &mut self,
        t: u8,
        alpha: u8,
        pronunciation: &str,
        language: &str,
        linguistics: Option<&mut OSMNodeLinguistic>,
    ) {
        if pronunciation.is_empty() {
            return;
        }
        self.has_pronunciation_tags = true;
        if let Some(l) = linguistics {
            let p = self.osmdata.node_names.index(pronunciation);
            let g = self.osmdata.node_names.index(language);
            if t == lt(LingType::NodeName) {
                match alpha {
                    IPA => {
                        l.set_name_pronunciation_ipa_index(p);
                        l.set_name_pronunciation_ipa_lang_index(g);
                    }
                    KATAKANA => {
                        l.set_name_pronunciation_katakana_index(p);
                        l.set_name_pronunciation_katakana_lang_index(g);
                    }
                    JEITA => {
                        l.set_name_pronunciation_jeita_index(p);
                        l.set_name_pronunciation_jeita_lang_index(g);
                    }
                    NT_SAMPA => {
                        l.set_name_pronunciation_nt_sampa_index(p);
                        l.set_name_pronunciation_nt_sampa_lang_index(g);
                    }
                    _ => {}
                }
            } else if t == lt(LingType::NodeRef) {
                match alpha {
                    IPA => {
                        l.set_ref_pronunciation_ipa_index(p);
                        l.set_ref_pronunciation_ipa_lang_index(g);
                    }
                    KATAKANA => {
                        l.set_ref_pronunciation_katakana_index(p);
                        l.set_ref_pronunciation_katakana_lang_index(g);
                    }
                    JEITA => {
                        l.set_ref_pronunciation_jeita_index(p);
                        l.set_ref_pronunciation_jeita_lang_index(g);
                    }
                    NT_SAMPA => {
                        l.set_ref_pronunciation_nt_sampa_index(p);
                        l.set_ref_pronunciation_nt_sampa_lang_index(g);
                    }
                    _ => {}
                }
            }
        } else {
            let p = self.osmdata.name_offset_map.index(pronunciation);
            self.pronunciation_map.insert((t, alpha), p);
            let g = self.osmdata.name_offset_map.index(language);
            self.lang_map.insert((t, alpha), g);
        }
    }

    /// `ProcessPronunciationName`.
    fn process_pronunciation_name(
        &mut self,
        t: LingType,
        alpha: u8,
        name_w_pronunciation: &mut String,
        linguistics: Option<&mut OSMNodeLinguistic>,
    ) {
        let (name_pronunciation_w_lang, mut language) =
            self.current_pronunciation(t, alpha, linguistics.as_deref());
        names::process_name(
            self.cfg.use_admin_db,
            &name_pronunciation_w_lang,
            name_w_pronunciation,
            &mut language,
        );
        let pron = name_w_pronunciation.clone();
        self.save_pronunciation_data(lt(t), alpha, &pron, &language, linguistics);
    }

    /// `ProcessPronunciationLRFBName`.
    fn process_pronunciation_lrfb_name(
        &mut self,
        pronunciation_name: &str,
        pronunciation_lang: &str,
        name_lr_fb: &str,
        t: LingType,
        alpha: u8,
    ) {
        let name_lr_fb_w_lang = self.name_of(self.get_pronunciation_index(lt(t), alpha));
        let mut name = name_lr_fb.to_string();
        let mut lang = self.name_of(self.get_lang_index(lt(t), alpha));
        names::process_lrfb_name(
            self.cfg.use_admin_db,
            &name_lr_fb_w_lang,
            pronunciation_name,
            pronunciation_lang,
            &mut name,
            &mut lang,
        );
        self.save_pronunciation_data(lt(t), alpha, &name, &lang, None);
    }

    // ---------------------------------------------------------------------------------------
    // relations

    fn relation(&mut self, relation: &OwnedRelation) -> Result<()> {
        self.changeset(relation.changeset);
        let osmid = relation.id;
        if osmid < self.last_relation {
            return Err(MjolnirError::Runtime("Detected unsorted input data".into()));
        }
        self.last_relation = osmid;

        let tags = if relation.tags.is_empty() {
            self.empty_relation_tags.clone()
        } else {
            relation
                .transformed
                .clone()
                .unwrap_or_else(|| self.transform.relation(&relation.tags))
        };
        if tags.is_empty() {
            return Ok(());
        }

        let mut restriction = OSMRestriction::default();
        let mut to_restriction = OSMRestriction::default();
        let mut from_way_id: u64 = 0;
        let (mut is_restriction, mut is_type_restriction, mut has_restriction) =
            (false, false, false);
        let (mut is_road, mut is_route, mut is_bicycle, mut is_connectivity) =
            (false, false, false, false);
        let (mut is_multipolygon, mut is_pedestrian, mut is_area) = (false, false, false);
        let (mut is_conditional, mut is_probable, mut has_multiple_times) = (false, false, false);
        let mut bike_network_mask: u32 = 0;
        let (mut network, mut r#ref, mut name, mut except) =
            (String::new(), String::new(), String::new(), String::new());
        let (mut from_lanes, mut from, mut to_lanes, mut to) =
            (String::new(), String::new(), String::new(), String::new());
        let (mut condition, mut direction) = (String::new(), String::new());
        let (mut hour_start, mut hour_end, mut day_start, mut day_end) =
            (String::new(), String::new(), String::new(), String::new());
        let mut modes: u32 = 0;

        // a std::invalid_argument escaping the C++ tag loop aborts the whole parse
        let to_int = |v: &str| num::to_int(v).map_err(MjolnirError::Runtime);

        for (k, v) in &tags {
            match k.as_str() {
                "type" => match v.as_str() {
                    "restriction" => is_restriction = true,
                    "route" => is_route = true,
                    "connectivity" => is_connectivity = true,
                    "multipolygon" => is_multipolygon = true,
                    _ => {}
                },
                "route" => match v.as_str() {
                    "road" => is_road = true,
                    "bicycle" | "mtb" => is_bicycle = true,
                    _ => {}
                },
                "restriction:conditional" => {
                    is_conditional = true;
                    condition.clone_from(v);
                }
                "restriction:probable" => {
                    let prob_tok = get_tag_tokens(v, '=');
                    if prob_tok.len() == 2 {
                        let p = to_int(&prob_tok[1])?;
                        if p > 0 {
                            is_probable = true;
                            restriction.set_probability(p as u8);
                        } else {
                            return Ok(());
                        }
                    }
                }
                "direction" => direction.clone_from(v),
                "network" => network.clone_from(v),
                "ref" => r#ref.clone_from(v),
                "name" => name.clone_from(v),
                "except" => except.clone_from(v),
                "restriction"
                | "restriction:motorcar"
                | "restriction:motorcycle"
                | "restriction:taxi"
                | "restriction:bus"
                | "restriction:bicycle"
                | "restriction:hgv"
                | "restriction:hazmat"
                | "restriction:emergency"
                | "restriction:foot"
                    if !v.is_empty() =>
                {
                    is_restriction = true;
                    if k != "restriction" {
                        is_type_restriction = true;
                    }
                    modes |= u32::from(match k.as_str() {
                        "restriction:motorcar" => K_AUTO_ACCESS | K_MOPED_ACCESS,
                        "restriction:motorcycle" => K_MOTORCYCLE_ACCESS,
                        "restriction:taxi" => K_TAXI_ACCESS,
                        "restriction:bus" => K_BUS_ACCESS,
                        "restriction:bicycle" => K_BICYCLE_ACCESS,
                        "restriction:hgv" | "restriction:hazmat" => K_TRUCK_ACCESS,
                        "restriction:emergency" => K_EMERGENCY_ACCESS,
                        "restriction:foot" => K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS,
                        _ => 0,
                    });
                    let t = RestrictionType(to_int(v)? as u8);
                    if [
                        RestrictionType::NoLeftTurn,
                        RestrictionType::NoRightTurn,
                        RestrictionType::NoStraightOn,
                        RestrictionType::NoUTurn,
                        RestrictionType::OnlyRightTurn,
                        RestrictionType::OnlyLeftTurn,
                        RestrictionType::OnlyStraightOn,
                        RestrictionType::NoEntry,
                        RestrictionType::NoExit,
                        RestrictionType::NoTurn,
                    ]
                    .contains(&t)
                    {
                        has_restriction = true;
                        restriction.set_type(t);
                    } else {
                        return Ok(());
                    }
                }
                "hour_on" => {
                    if !v.contains(':') {
                        return Ok(());
                    }
                    if v.contains(';') {
                        has_multiple_times = true;
                    }
                    is_conditional = true;
                    hour_start.clone_from(v);
                }
                "hour_off" => {
                    if !v.contains(':') {
                        return Ok(());
                    }
                    if v.contains(';') {
                        has_multiple_times = true;
                    }
                    is_conditional = true;
                    hour_end.clone_from(v);
                }
                "day_on" => {
                    is_conditional = true;
                    day_start.clone_from(v);
                }
                "day_off" => {
                    is_conditional = true;
                    day_end.clone_from(v);
                }
                "bike_network_mask" => bike_network_mask = to_int(v)? as u32,
                "to:lanes" => to_lanes.clone_from(v),
                "from:lanes" => from_lanes.clone_from(v),
                "to" => to.clone_from(v),
                "from" => from.clone_from(v),
                "highway" => {
                    if v == "pedestrian" {
                        is_pedestrian = true;
                    }
                }
                "area" if v == "yes" => {
                    is_area = true;
                }
                _ => {}
            }
        }

        if is_probable {
            let t = restriction.type_();
            if t == RestrictionType::OnlyRightTurn
                || t == RestrictionType::OnlyLeftTurn
                || t == RestrictionType::OnlyStraightOn
            {
                restriction.set_type(RestrictionType::OnlyProbable);
            } else {
                restriction.set_type(RestrictionType::NoProbable);
            }
        }

        let mut net = get_tag_tokens(&network, ':');
        let mut special_network = false;
        if net.len() == 3 {
            let value = net[2].to_lowercase();
            special_network = matches!(
                value.as_str(),
                "turnpike"
                    | "tp"
                    | "fm"
                    | "rm"
                    | "loop"
                    | "spur"
                    | "truck"
                    | "business"
                    | "bypass"
                    | "belt"
                    | "alternate"
                    | "alt"
                    | "toll"
                    | "cr"
                    | "byway"
                    | "scenic"
                    | "connector"
                    | "county"
            );
        }

        let members = &relation.members;

        if is_bicycle && is_route && !network.is_empty() {
            let name_index = self.osmdata.name_offset_map.index(&name);
            let ref_index = self.osmdata.name_offset_map.index(&r#ref);
            if bike_network_mask == 0 {
                return Ok(());
            }
            let bike = OSMBike::new(bike_network_mask as u8, name_index, ref_index);
            for m in members {
                self.osmdata.bike_relations.insert(m.id, bike);
            }
        } else if is_road
            && is_route
            && !network.is_empty()
            && ((net.len() == 2 && !r#ref.is_empty())
                || (net.len() == 3 && net[0] == "US" && special_network))
        {
            if net.len() == 3 && net[2] == "Turnpike" {
                net[2] = "TP".to_string();
            }
            let reference = if net.len() == 2 && !r#ref.is_empty() {
                if r#ref.len() == 4 && net[1].len() == 2 {
                    // NJTP
                    if format!("{}TP", net[1]) == r#ref {
                        r#ref.clone()
                    } else {
                        return Ok(());
                    }
                } else {
                    format!("{} {}", net[1], r#ref)
                }
            } else if special_network && !r#ref.is_empty() {
                format!("{} {}", net[2], r#ref)
            } else {
                format!("{}{}", net[1], net[2])
            };

            let mut bfound = false;
            for m in members {
                if m.role.is_empty() || m.role == "forward" || m.role == "backward" {
                    continue;
                }
                direction.clone_from(&m.role);
                self.osmdata
                    .add_to_name_map(m.id, &direction, &reference, true);
                bfound = true;
            }
            if !direction.is_empty() && !bfound {
                for m in members {
                    if m.role == "forward" {
                        self.osmdata
                            .add_to_name_map(m.id, &direction, &reference, true);
                    } else if m.role == "backward" {
                        self.osmdata
                            .add_to_name_map(m.id, &direction, &reference, false);
                    }
                }
            }
        } else if is_connectivity
            && (!to_lanes.is_empty() || !to.is_empty())
            && (!from_lanes.is_empty() || !from.is_empty())
        {
            let mut from_way: u32 = 0;
            let mut to_way: u32 = 0;
            for m in members {
                if m.role == "from" && m.member_type == MemberType::Way {
                    from_way = m.id as u32;
                } else if m.role == "to" && m.member_type == MemberType::Way {
                    to_way = m.id as u32;
                }
            }
            if from_way != 0 && to_way != 0 {
                let to_idx = self
                    .osmdata
                    .name_offset_map
                    .index(std::cmp::max(&to, &to_lanes));
                let from_idx = self
                    .osmdata
                    .name_offset_map
                    .index(std::cmp::max(&from, &from_lanes));
                self.osmdata.lane_connectivity_map.insert(
                    u64::from(to_way),
                    OSMLaneConnectivity {
                        to_way_id: to_way,
                        from_way_id: from_way,
                        to_lanes_index: to_idx,
                        from_lanes_index: from_idx,
                    },
                );
            }
        } else if is_restriction && has_restriction {
            let mut vias: Vec<u64> = Vec::new();
            for m in members {
                if m.role == "from" && m.member_type == MemberType::Way {
                    from_way_id = m.id;
                } else if m.role == "to" && m.member_type == MemberType::Way {
                    if restriction.to() == 0 {
                        restriction.set_to(m.id);
                    }
                } else if m.role == "via" && m.member_type == MemberType::Node {
                    if !vias.is_empty() {
                        from_way_id = 0;
                        break;
                    }
                    restriction.set_via(m.id);
                } else if m.role == "via" && m.member_type == MemberType::Way {
                    if restriction.via() != 0 {
                        from_way_id = 0;
                        break;
                    }
                    vias.push(m.id);
                    self.osmdata.via_set.insert(m.id);
                }
            }

            if vias.len() > K_MAX_VIAS_PER_RESTRICTION {
                info!("skipping restriction with vias > the max allowed.  OSMID: {osmid}");
                from_way_id = 0;
            }

            if from_way_id != 0
                && (restriction.via() != 0 || !vias.is_empty())
                && restriction.to() != 0
            {
                if !is_type_restriction {
                    modes = u32::from(
                        K_AUTO_ACCESS
                            | K_MOPED_ACCESS
                            | K_TAXI_ACCESS
                            | K_BUS_ACCESS
                            | K_BICYCLE_ACCESS
                            | K_TRUCK_ACCESS
                            | K_EMERGENCY_ACCESS
                            | K_MOTORCYCLE_ACCESS,
                    );
                    for t in get_tag_tokens(&except, ';') {
                        let remove = match t.as_str() {
                            "motorcar" => K_AUTO_ACCESS | K_MOPED_ACCESS,
                            "motorcycle" => K_MOTORCYCLE_ACCESS,
                            "psv" => K_TAXI_ACCESS | K_BUS_ACCESS,
                            "taxi" => K_TAXI_ACCESS,
                            "bus" => K_BUS_ACCESS,
                            "bicycle" => K_BICYCLE_ACCESS,
                            "hgv" => K_TRUCK_ACCESS,
                            "emergency" => K_EMERGENCY_ACCESS,
                            "foot" => K_PEDESTRIAN_ACCESS | K_WHEELCHAIR_ACCESS,
                            _ => 0,
                        };
                        modes &= !u32::from(remove);
                    }
                }

                if vias.is_empty()
                    && (is_type_restriction || is_conditional || is_probable || !except.is_empty())
                {
                    restriction.set_via(0);
                    vias.push(restriction.to());
                    self.osmdata.via_set.insert(restriction.to());

                    if is_conditional {
                        restriction.set_modes(modes);
                        if condition.is_empty() {
                            if !day_start.is_empty() && !day_end.is_empty() {
                                condition = format!("{day_start}-{day_end}");
                            }
                            if has_multiple_times {
                                let hour_on = get_tag_tokens(&hour_start, ';');
                                let hour_off = get_tag_tokens(&hour_end, ';');
                                if hour_on.len() > 1 && hour_on.len() == hour_off.len() {
                                    let mut hours = String::new();
                                    for (on, off) in hour_on.iter().zip(hour_off.iter()) {
                                        if !hours.is_empty() {
                                            hours.push(',');
                                        }
                                        hours.push_str(on);
                                        hours.push('-');
                                        hours.push_str(off);
                                    }
                                    condition.push(' ');
                                    condition.push_str(&hours);
                                } else {
                                    return Ok(());
                                }
                            } else if !hour_start.is_empty() && !hour_end.is_empty() {
                                condition.push(' ');
                                condition.push_str(&hour_start);
                                condition.push('-');
                                condition.push_str(&hour_end);
                            }
                        }

                        let values = get_time_range(&condition);
                        if values.is_empty() {
                            return Ok(());
                        }
                        restriction.set_from(from_way_id);
                        restriction.set_vias(&vias);
                        to_restriction.set_from(restriction.to());
                        to_restriction.set_to(from_way_id);
                        to_restriction.set_modes(restriction.modes());
                        self.out
                            .complex_restrictions_to
                            .as_mut()
                            .ok_or_else(|| missing("complex_restrictions_to"))?
                            .push_back(to_restriction)?;
                        let from_seq = self
                            .out
                            .complex_restrictions_from
                            .as_mut()
                            .ok_or_else(|| missing("complex_restrictions_from"))?;
                        for v in values {
                            restriction.set_time_domain(v);
                            from_seq.push_back(restriction)?;
                        }
                        return Ok(());
                    }
                }

                restriction.set_modes(modes);

                if vias.is_empty() {
                    self.osmdata.restrictions.insert(from_way_id, restriction);
                } else {
                    self.osmdata.via_set.insert(from_way_id);
                    self.osmdata.via_set.insert(restriction.to());
                    restriction.set_from(from_way_id);
                    restriction.set_vias(&vias);
                    to_restriction.set_from(restriction.to());
                    to_restriction.set_to(from_way_id);
                    to_restriction.set_modes(restriction.modes());
                    self.out
                        .complex_restrictions_to
                        .as_mut()
                        .ok_or_else(|| missing("complex_restrictions_to"))?
                        .push_back(to_restriction)?;
                    self.out
                        .complex_restrictions_from
                        .as_mut()
                        .ok_or_else(|| missing("complex_restrictions_from"))?
                        .push_back(restriction)?;
                }
            }
        } else if is_multipolygon && is_pedestrian && is_area && self.cfg.pedestrian_areas {
            for m in members {
                if m.member_type != MemberType::Way {
                    continue;
                }
                let is_outer = match m.role.as_str() {
                    "outer" => true,
                    "inner" => false,
                    _ => continue,
                };
                self.osmdata
                    .area_relations
                    .insert(osmid, OSMAreaMember::new(m.id, is_outer));
            }
        }
        Ok(())
    }
}

fn open_seq<T: bytemuck::Pod + Send + Sync>(file: &str, create: bool) -> Result<Sequence<T>> {
    Ok(Sequence::open(file, create)?)
}

/// Port of `PBFGraphParser`. `pt` is the `mjolnir` config subtree, as in C++.
pub struct PBFGraphParser;

impl PBFGraphParser {
    /// `ParseWays` with the built-in tag transform (see [`transform_from_config`]).
    pub fn parse_ways(
        pt: &Config,
        input_files: &[String],
        ways_file: &str,
        way_nodes_file: &str,
        access_file: &str,
    ) -> Result<OSMData> {
        let transform = transform_from_config(pt)?;
        Self::parse_ways_with(
            pt,
            &transform,
            input_files,
            ways_file,
            way_nodes_file,
            access_file,
        )
    }

    /// `ParseWays`: writes `ways.bin`, `way_nodes.bin` (unsorted, no coordinates yet) and
    /// `access.bin` (sorted by way id).
    pub fn parse_ways_with(
        pt: &Config,
        transform: &dyn TagTransform,
        input_files: &[String],
        ways_file: &str,
        way_nodes_file: &str,
        access_file: &str,
    ) -> Result<OSMData> {
        let mut osmdata = OSMData::default();
        let concurrency = concurrency(pt);
        let last_way;
        {
            let mut parser = GraphParser::new(pt, transform, &mut osmdata);
            info!("Parsing files for ways: {}", input_files.join(", "));
            parser.reset(Outputs {
                ways: Some(open_seq(ways_file, true)?),
                way_nodes: Some(open_seq(way_nodes_file, true)?),
                access: Some(open_seq(access_file, true)?),
                ..Outputs::default()
            })?;
            info!("Parsing ways...");
            let empty_way_tags = transform.way(&Tags::new());
            for file in input_files {
                parser.reset_counters();
                reader::for_each_batch_ref(
                    file,
                    reader::Entity::Way,
                    None,
                    |o| match o {
                        reader::Owned::Way(w) => {
                            GraphParser::transform_way(transform, &empty_way_tags, w)
                        }
                        _ => None,
                    },
                    |w| parser.process_way(w),
                )?;
            }

            info!("Clarifying and fixing cul-de-sacs...");
            let mut culdesac = std::mem::take(&mut parser.culdesac);
            {
                let out = &mut parser.out;
                let (Some(way_nodes), Some(ways)) = (out.way_nodes.as_mut(), out.ways.as_mut())
                else {
                    return Err(missing("ways"));
                };
                culdesac.clarify_and_fix(way_nodes, ways)?;
            }
            last_way = parser.last_way;
            parser.reset(Outputs::default())?;
        }
        info!(
            "Finished with {} routable ways containing {} nodes",
            osmdata.osm_way_count, osmdata.osm_way_node_count
        );
        osmdata.max_way_id = last_way;

        info!("Sorting osm access tags by way id...");
        {
            let mut access: Sequence<OSMAccess> = open_seq(access_file, false)?;
            access.sort(
                |a, b| a.way_id() < b.way_id(),
                concurrency,
                Sequence::<OSMAccess>::default_sort_buffer_size(),
            )?;
        }
        info!("Finished");
        osmdata.initialized = true;
        Ok(osmdata)
    }

    /// `ParseRelations` with the built-in tag transform.
    pub fn parse_relations(
        pt: &Config,
        input_files: &[String],
        complex_restriction_from_file: &str,
        complex_restriction_to_file: &str,
        osmdata: &mut OSMData,
    ) -> Result<()> {
        let transform = transform_from_config(pt)?;
        Self::parse_relations_with(
            pt,
            &transform,
            input_files,
            complex_restriction_from_file,
            complex_restriction_to_file,
            osmdata,
        )
    }

    /// `ParseRelations`: fills the relation parts of `osmdata` and writes the complex
    /// restriction files (each sorted with `OSMRestriction::operator<`).
    pub fn parse_relations_with(
        pt: &Config,
        transform: &dyn TagTransform,
        input_files: &[String],
        complex_restriction_from_file: &str,
        complex_restriction_to_file: &str,
        osmdata: &mut OSMData,
    ) -> Result<()> {
        if !osmdata.initialized {
            osmdata.read_from_temp_files(&pt.get::<String>("tile_dir")?)?;
        }
        {
            let mut parser = GraphParser::new(pt, transform, osmdata);
            info!("Parsing files for relations: {}", input_files.join(", "));
            parser.reset(Outputs {
                complex_restrictions_from: Some(open_seq(complex_restriction_from_file, true)?),
                complex_restrictions_to: Some(open_seq(complex_restriction_to_file, true)?),
                ..Outputs::default()
            })?;
            info!("Parsing relations...");
            for file in input_files {
                parser.reset_counters();
                reader::for_each_batch_ref(
                    file,
                    reader::Entity::Relation,
                    Some(transform),
                    |o| match o {
                        reader::Owned::Relation(r) => Some(r),
                        _ => None,
                    },
                    |r| parser.relation(r),
                )?;
            }
            parser.reset(Outputs::default())?;
        }
        info!(
            "Finished with {} simple turn restrictions",
            osmdata.restrictions.len()
        );
        info!(
            "Finished with {} lane connections",
            osmdata.lane_connectivity_map.len()
        );

        let concurrency = concurrency(pt);
        info!("Sorting complex restrictions by from id...");
        for file in [complex_restriction_from_file, complex_restriction_to_file] {
            let mut seq: Sequence<OSMRestriction> = open_seq(file, false)?;
            seq.sort(
                |a, b| a < b,
                concurrency,
                Sequence::<OSMRestriction>::default_sort_buffer_size(),
            )?;
        }
        info!("Finished");
        Ok(())
    }

    /// `ParseAreaWays`: appends the member ways of pedestrian area relations (as area ways) to
    /// the ways and way nodes files.
    pub fn parse_area_ways(
        pt: &Config,
        input_files: &[String],
        ways_file: &str,
        way_nodes_file: &str,
        osmdata: &mut OSMData,
    ) -> Result<()> {
        if !osmdata.initialized {
            osmdata.read_from_temp_files(&pt.get::<String>("tile_dir")?)?;
        }
        if osmdata.area_relations.is_empty() {
            return Ok(());
        }
        let needed_way_ids: HashSet<u64> = osmdata
            .area_relations
            .iter()
            .map(|(_, m)| m.way_id)
            .collect();
        info!(
            "Parsing area ways... looking for {} ways",
            needed_way_ids.len()
        );

        let mut ways: Sequence<OSMWay> = open_seq(ways_file, false)?;
        let mut way_nodes: Sequence<OSMWayNode> = open_seq(way_nodes_file, false)?;
        let mut found: u32 = 0;
        for file in input_files {
            reader::for_each_batch(
                file,
                reader::Entity::Way,
                None,
                |o| match o {
                    reader::Owned::Way(w) if needed_way_ids.contains(&w.id) => Some(w),
                    _ => None,
                },
                |w| {
                    if w.nodes.len() < 2 {
                        return Ok(());
                    }
                    let way_index = ways.size() as u32;
                    for (i, &n) in w.nodes.iter().enumerate() {
                        let mut osm_node = OSMNode::new(n);
                        osm_node.set_intersection(i == 0 || i == w.nodes.len() - 1);
                        way_nodes.push_back(OSMWayNode {
                            node: osm_node,
                            way_index,
                            way_shape_node_index: i as u32,
                        })?;
                    }
                    let mut way = OSMWay::new(w.id);
                    way.set_node_count(w.nodes.len() as u32);
                    way.set_area(true);
                    ways.push_back(way)?;
                    found += 1;
                    Ok(())
                },
            )?;
        }
        ways.flush()?;
        way_nodes.flush()?;
        info!(
            "Finished parsing area ways, found {found} of {}",
            needed_way_ids.len()
        );
        Ok(())
    }

    /// `ParseNodes` with the built-in tag transform.
    pub fn parse_nodes(
        pt: &Config,
        input_files: &[String],
        way_nodes_file: &str,
        bss_nodes_file: &str,
        linguistic_node_file: &str,
        osmdata: &mut OSMData,
    ) -> Result<()> {
        let transform = transform_from_config(pt)?;
        Self::parse_nodes_with(
            pt,
            &transform,
            input_files,
            way_nodes_file,
            bss_nodes_file,
            linguistic_node_file,
            osmdata,
        )
    }

    /// `ParseNodes`: optionally writes `bss_nodes.bin`, fills the node data into
    /// `way_nodes.bin` (then sorted by way index and shape index) and writes the node
    /// linguistics file.
    pub fn parse_nodes_with(
        pt: &Config,
        transform: &dyn TagTransform,
        input_files: &[String],
        way_nodes_file: &str,
        bss_nodes_file: &str,
        linguistic_node_file: &str,
        osmdata: &mut OSMData,
    ) -> Result<()> {
        if !osmdata.initialized {
            osmdata.read_from_temp_files(&pt.get::<String>("tile_dir")?)?;
        }
        let concurrency = concurrency(pt);
        let max_osm_id;
        {
            let mut parser = GraphParser::new(pt, transform, osmdata);
            info!("Parsing files for nodes: {}", input_files.join(", "));

            if pt.get_or("import_bike_share_stations", false) {
                info!("Parsing bss nodes...");
                let mut create = true;
                for file in input_files {
                    parser.reset_counters();
                    parser.reset(Outputs {
                        bss_nodes: Some(open_seq(bss_nodes_file, create)?),
                        ..Outputs::default()
                    })?;
                    create = false;
                    reader::for_each_batch_ref(
                        file,
                        reader::Entity::Node,
                        None,
                        |o| match o {
                            reader::Owned::Node(n) => Some(n),
                            _ => None,
                        },
                        |n| parser.bss_node(n),
                    )?;
                }
                parser.reset(Outputs::default())?;
                let count = open_seq::<OSMBSSNode>(bss_nodes_file, false)?.size();
                info!("Found {count} bss nodes...");
            }
            parser.reset(Outputs::default())?;

            info!("Sorting osm way node references by node id...");
            {
                let mut way_nodes: Sequence<OSMWayNode> = open_seq(way_nodes_file, false)?;
                way_nodes.sort(
                    |a, b| a.node.osmid_ < b.node.osmid_,
                    concurrency,
                    Sequence::<OSMWayNode>::default_sort_buffer_size(),
                )?;
            }

            info!("Parsing nodes...");
            let mut create = true;
            for file in input_files {
                parser.reset(Outputs {
                    way_nodes: Some(open_seq(way_nodes_file, false)?),
                    node_linguistics: Some(open_seq(linguistic_node_file, create)?),
                    ..Outputs::default()
                })?;
                create = false;
                parser.reset_counters();
                reader::for_each_batch_ref(
                    file,
                    reader::Entity::Node,
                    None,
                    |o| match o {
                        reader::Owned::Node(n) => Some(n),
                        _ => None,
                    },
                    |n| parser.node(n),
                )?;
            }
            max_osm_id = parser.last_node;
            parser.reset(Outputs::default())?;
        }
        info!(
            "Finished with {} nodes contained in routable ways",
            osmdata.osm_node_count
        );

        info!("Sorting osm way node references by way index and node shape index...");
        {
            let mut way_nodes: Sequence<OSMWayNode> = open_seq(way_nodes_file, false)?;
            way_nodes.sort(
                |a, b| {
                    if a.way_index == b.way_index {
                        a.way_shape_node_index < b.way_shape_node_index
                    } else {
                        a.way_index < b.way_index
                    }
                },
                concurrency,
                Sequence::<OSMWayNode>::default_sort_buffer_size(),
            )?;
        }

        osmdata.max_node_id = max_osm_id;
        if osmdata.max_changeset_id_ == 0 {
            osmdata.max_changeset_id_ = max_osm_id;
            info!("Finished: max_osm_id {}", osmdata.max_changeset_id_);
        } else {
            info!("Finished: changeset id {}", osmdata.max_changeset_id_);
        }
        info!(
            "Number of nodes with refs (exits) = {}",
            osmdata.node_ref_count
        );
        info!(
            "Number of nodes with exit_to = {}",
            osmdata.node_exit_to_count
        );
        info!("Number of nodes with names = {}", osmdata.node_name_count);
        info!(
            "Number of nodes with linguistics = {}",
            osmdata.node_linguistic_count
        );
        info!("Number of way refs = {}", osmdata.way_ref.len());
        info!("Number of reverse way refs = {}", osmdata.way_ref_rev.len());
        info!(
            "Unique Node Strings (names, refs, etc.) = {}",
            osmdata.node_names.size()
        );
        info!(
            "Unique Strings (names, refs, etc.) = {}",
            osmdata.name_offset_map.size()
        );
        Ok(())
    }
}

/// The C++ `graph_parser::Way`: a way whose tags were transformed.
struct Way {
    osmid: u64,
    nodes: Vec<u64>,
    tags: Tags,
    changeset_id: u64,
}

/// The pronunciation key's alphabet (`:nt-sampa`, `:katakana`, `:jeita`, else IPA).
fn alphabet_of(key: &str) -> u8 {
    if key.contains(":nt-sampa") {
        NT_SAMPA
    } else if key.contains(":katakana") {
        KATAKANA
    } else if key.contains(":jeita") {
        JEITA
    } else {
        IPA
    }
}

/// Which `ParserStrings` member a pronunciation string lives in.
#[derive(Clone, Copy, Debug)]
enum StrField {
    NameIpa,
    NameKatakana,
    NameJeita,
    NameNtSampa,
    NameLeftIpa,
    NameLeftKatakana,
    NameLeftJeita,
    NameLeftNtSampa,
    NameRightIpa,
    NameRightKatakana,
    NameRightJeita,
    NameRightNtSampa,
    NameForwardIpa,
    NameForwardKatakana,
    NameForwardJeita,
    NameForwardNtSampa,
    NameBackwardIpa,
    NameBackwardKatakana,
    NameBackwardJeita,
    NameBackwardNtSampa,
    AltNameIpa,
    AltNameKatakana,
    AltNameJeita,
    AltNameNtSampa,
    AltNameLeftIpa,
    AltNameLeftKatakana,
    AltNameLeftJeita,
    AltNameLeftNtSampa,
    AltNameRightIpa,
    AltNameRightKatakana,
    AltNameRightJeita,
    AltNameRightNtSampa,
    OfficialNameIpa,
    OfficialNameKatakana,
    OfficialNameJeita,
    OfficialNameNtSampa,
    OfficialNameLeftIpa,
    OfficialNameLeftKatakana,
    OfficialNameLeftJeita,
    OfficialNameLeftNtSampa,
    OfficialNameRightIpa,
    OfficialNameRightKatakana,
    OfficialNameRightJeita,
    OfficialNameRightNtSampa,
    TunnelNameIpa,
    TunnelNameKatakana,
    TunnelNameJeita,
    TunnelNameNtSampa,
    TunnelNameLeftIpa,
    TunnelNameLeftKatakana,
    TunnelNameLeftJeita,
    TunnelNameLeftNtSampa,
    TunnelNameRightIpa,
    TunnelNameRightKatakana,
    TunnelNameRightJeita,
    TunnelNameRightNtSampa,
    RefIpa,
    RefKatakana,
    RefJeita,
    RefNtSampa,
    RefLeftIpa,
    RefLeftKatakana,
    RefLeftJeita,
    RefLeftNtSampa,
    RefRightIpa,
    RefRightKatakana,
    RefRightJeita,
    RefRightNtSampa,
    DestinationIpa,
    DestinationKatakana,
    DestinationJeita,
    DestinationNtSampa,
    DestinationForwardIpa,
    DestinationForwardKatakana,
    DestinationForwardJeita,
    DestinationForwardNtSampa,
    DestinationBackwardIpa,
    DestinationBackwardKatakana,
    DestinationBackwardJeita,
    DestinationBackwardNtSampa,
    DestinationRefIpa,
    DestinationRefKatakana,
    DestinationRefJeita,
    DestinationRefNtSampa,
    DestinationRefToIpa,
    DestinationRefToKatakana,
    DestinationRefToJeita,
    DestinationRefToNtSampa,
    DestinationStreetIpa,
    DestinationStreetKatakana,
    DestinationStreetJeita,
    DestinationStreetNtSampa,
    DestinationStreetToIpa,
    DestinationStreetToKatakana,
    DestinationStreetToJeita,
    DestinationStreetToNtSampa,
    JunctionRefIpa,
    JunctionRefKatakana,
    JunctionRefJeita,
    JunctionRefNtSampa,
    JunctionNameIpa,
    JunctionNameKatakana,
    JunctionNameJeita,
    JunctionNameNtSampa,
}

impl StrField {
    fn get_mut(self, s: &mut ParserStrings) -> &mut String {
        match self {
            StrField::NameIpa => &mut s.name_ipa,
            StrField::NameKatakana => &mut s.name_katakana,
            StrField::NameJeita => &mut s.name_jeita,
            StrField::NameNtSampa => &mut s.name_nt_sampa,
            StrField::NameLeftIpa => &mut s.name_left_ipa,
            StrField::NameLeftKatakana => &mut s.name_left_katakana,
            StrField::NameLeftJeita => &mut s.name_left_jeita,
            StrField::NameLeftNtSampa => &mut s.name_left_nt_sampa,
            StrField::NameRightIpa => &mut s.name_right_ipa,
            StrField::NameRightKatakana => &mut s.name_right_katakana,
            StrField::NameRightJeita => &mut s.name_right_jeita,
            StrField::NameRightNtSampa => &mut s.name_right_nt_sampa,
            StrField::NameForwardIpa => &mut s.name_forward_ipa,
            StrField::NameForwardKatakana => &mut s.name_forward_katakana,
            StrField::NameForwardJeita => &mut s.name_forward_jeita,
            StrField::NameForwardNtSampa => &mut s.name_forward_nt_sampa,
            StrField::NameBackwardIpa => &mut s.name_backward_ipa,
            StrField::NameBackwardKatakana => &mut s.name_backward_katakana,
            StrField::NameBackwardJeita => &mut s.name_backward_jeita,
            StrField::NameBackwardNtSampa => &mut s.name_backward_nt_sampa,
            StrField::AltNameIpa => &mut s.alt_name_ipa,
            StrField::AltNameKatakana => &mut s.alt_name_katakana,
            StrField::AltNameJeita => &mut s.alt_name_jeita,
            StrField::AltNameNtSampa => &mut s.alt_name_nt_sampa,
            StrField::AltNameLeftIpa => &mut s.alt_name_left_ipa,
            StrField::AltNameLeftKatakana => &mut s.alt_name_left_katakana,
            StrField::AltNameLeftJeita => &mut s.alt_name_left_jeita,
            StrField::AltNameLeftNtSampa => &mut s.alt_name_left_nt_sampa,
            StrField::AltNameRightIpa => &mut s.alt_name_right_ipa,
            StrField::AltNameRightKatakana => &mut s.alt_name_right_katakana,
            StrField::AltNameRightJeita => &mut s.alt_name_right_jeita,
            StrField::AltNameRightNtSampa => &mut s.alt_name_right_nt_sampa,
            StrField::OfficialNameIpa => &mut s.official_name_ipa,
            StrField::OfficialNameKatakana => &mut s.official_name_katakana,
            StrField::OfficialNameJeita => &mut s.official_name_jeita,
            StrField::OfficialNameNtSampa => &mut s.official_name_nt_sampa,
            StrField::OfficialNameLeftIpa => &mut s.official_name_left_ipa,
            StrField::OfficialNameLeftKatakana => &mut s.official_name_left_katakana,
            StrField::OfficialNameLeftJeita => &mut s.official_name_left_jeita,
            StrField::OfficialNameLeftNtSampa => &mut s.official_name_left_nt_sampa,
            StrField::OfficialNameRightIpa => &mut s.official_name_right_ipa,
            StrField::OfficialNameRightKatakana => &mut s.official_name_right_katakana,
            StrField::OfficialNameRightJeita => &mut s.official_name_right_jeita,
            StrField::OfficialNameRightNtSampa => &mut s.official_name_right_nt_sampa,
            StrField::TunnelNameIpa => &mut s.tunnel_name_ipa,
            StrField::TunnelNameKatakana => &mut s.tunnel_name_katakana,
            StrField::TunnelNameJeita => &mut s.tunnel_name_jeita,
            StrField::TunnelNameNtSampa => &mut s.tunnel_name_nt_sampa,
            StrField::TunnelNameLeftIpa => &mut s.tunnel_name_left_ipa,
            StrField::TunnelNameLeftKatakana => &mut s.tunnel_name_left_katakana,
            StrField::TunnelNameLeftJeita => &mut s.tunnel_name_left_jeita,
            StrField::TunnelNameLeftNtSampa => &mut s.tunnel_name_left_nt_sampa,
            StrField::TunnelNameRightIpa => &mut s.tunnel_name_right_ipa,
            StrField::TunnelNameRightKatakana => &mut s.tunnel_name_right_katakana,
            StrField::TunnelNameRightJeita => &mut s.tunnel_name_right_jeita,
            StrField::TunnelNameRightNtSampa => &mut s.tunnel_name_right_nt_sampa,
            StrField::RefIpa => &mut s.ref_ipa,
            StrField::RefKatakana => &mut s.ref_katakana,
            StrField::RefJeita => &mut s.ref_jeita,
            StrField::RefNtSampa => &mut s.ref_nt_sampa,
            StrField::RefLeftIpa => &mut s.ref_left_ipa,
            StrField::RefLeftKatakana => &mut s.ref_left_katakana,
            StrField::RefLeftJeita => &mut s.ref_left_jeita,
            StrField::RefLeftNtSampa => &mut s.ref_left_nt_sampa,
            StrField::RefRightIpa => &mut s.ref_right_ipa,
            StrField::RefRightKatakana => &mut s.ref_right_katakana,
            StrField::RefRightJeita => &mut s.ref_right_jeita,
            StrField::RefRightNtSampa => &mut s.ref_right_nt_sampa,
            StrField::DestinationIpa => &mut s.destination_ipa,
            StrField::DestinationKatakana => &mut s.destination_katakana,
            StrField::DestinationJeita => &mut s.destination_jeita,
            StrField::DestinationNtSampa => &mut s.destination_nt_sampa,
            StrField::DestinationForwardIpa => &mut s.destination_forward_ipa,
            StrField::DestinationForwardKatakana => &mut s.destination_forward_katakana,
            StrField::DestinationForwardJeita => &mut s.destination_forward_jeita,
            StrField::DestinationForwardNtSampa => &mut s.destination_forward_nt_sampa,
            StrField::DestinationBackwardIpa => &mut s.destination_backward_ipa,
            StrField::DestinationBackwardKatakana => &mut s.destination_backward_katakana,
            StrField::DestinationBackwardJeita => &mut s.destination_backward_jeita,
            StrField::DestinationBackwardNtSampa => &mut s.destination_backward_nt_sampa,
            StrField::DestinationRefIpa => &mut s.destination_ref_ipa,
            StrField::DestinationRefKatakana => &mut s.destination_ref_katakana,
            StrField::DestinationRefJeita => &mut s.destination_ref_jeita,
            StrField::DestinationRefNtSampa => &mut s.destination_ref_nt_sampa,
            StrField::DestinationRefToIpa => &mut s.destination_ref_to_ipa,
            StrField::DestinationRefToKatakana => &mut s.destination_ref_to_katakana,
            StrField::DestinationRefToJeita => &mut s.destination_ref_to_jeita,
            StrField::DestinationRefToNtSampa => &mut s.destination_ref_to_nt_sampa,
            StrField::DestinationStreetIpa => &mut s.destination_street_ipa,
            StrField::DestinationStreetKatakana => &mut s.destination_street_katakana,
            StrField::DestinationStreetJeita => &mut s.destination_street_jeita,
            StrField::DestinationStreetNtSampa => &mut s.destination_street_nt_sampa,
            StrField::DestinationStreetToIpa => &mut s.destination_street_to_ipa,
            StrField::DestinationStreetToKatakana => &mut s.destination_street_to_katakana,
            StrField::DestinationStreetToJeita => &mut s.destination_street_to_jeita,
            StrField::DestinationStreetToNtSampa => &mut s.destination_street_to_nt_sampa,
            StrField::JunctionRefIpa => &mut s.junction_ref_ipa,
            StrField::JunctionRefKatakana => &mut s.junction_ref_katakana,
            StrField::JunctionRefJeita => &mut s.junction_ref_jeita,
            StrField::JunctionRefNtSampa => &mut s.junction_ref_nt_sampa,
            StrField::JunctionNameIpa => &mut s.junction_name_ipa,
            StrField::JunctionNameKatakana => &mut s.junction_name_katakana,
            StrField::JunctionNameJeita => &mut s.junction_name_jeita,
            StrField::JunctionNameNtSampa => &mut s.junction_name_nt_sampa,
        }
    }
}
