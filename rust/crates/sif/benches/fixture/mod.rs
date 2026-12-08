//! Real edges for the costing benchmarks and the allocation test: every tile of the utrecht
//! fixture, and for each in-tile node every (inbound edge, outbound edge) pair.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use baldr::graph_reader::{GraphTilePtr, LimitedGraphReader};
use baldr::{ConditionalEvaluator, ConditionalTime, GraphId, GraphTile};
use bytes::Bytes;
use proto::Options;
use proto::costing::Type;
use serde_json::Value;
use sif::{Cost, CostFactory, Costing, EdgeLabel, InternalTurn, TravelMode, parse_costing_options};

pub struct NeverActive;
impl ConditionalEvaluator for NeverActive {
    fn is_conditional_active(&self, _: &ConditionalTime, _: u64, _: u32) -> bool {
        false
    }
}

pub struct Tiles(pub HashMap<GraphId, GraphTilePtr>);

impl LimitedGraphReader for Tiles {
    fn get_graph_tile(&self, graphid: GraphId) -> Option<GraphTilePtr> {
        self.0.get(&graphid.tile_base()).cloned()
    }
}

/// One transition: `pred` arrives at `node` of `tile`, `edge` leaves it.
pub struct Pair {
    pub tile: GraphId,
    pub node: u32,
    pub edge: u32,
    pub pred: EdgeLabel,
}

pub fn fixture_dir() -> PathBuf {
    std::env::var_os("VALHALLA_FIXTURES_DIR")
        .map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures"),
            PathBuf::from,
        )
        .join("test/data/utrecht_tiles")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("utrecht_tiles fixture") {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "gph") {
            out.push(p);
        }
    }
}

pub fn load_tiles() -> Tiles {
    let root = fixture_dir();
    let mut files = Vec::new();
    collect(&root, &mut files);
    let mut map = HashMap::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap().to_str().unwrap().to_string();
        let id = GraphId::from_tile_path(&rel).expect("tile path");
        let tile = GraphTile::new(id, Bytes::from(std::fs::read(&f).unwrap())).unwrap();
        map.insert(id, Arc::new(tile));
    }
    Tiles(map)
}

pub fn costing(t: Type) -> Costing {
    let mut options = Options {
        costing_type: t as i32,
        ..Options::default()
    };
    let mut warnings = Vec::new();
    parse_costing_options(
        &Value::Null,
        "/costing_options",
        &mut options,
        &mut warnings,
    )
    .unwrap();
    CostFactory::new(Arc::new(NeverActive))
        .create_model(&options.costings[&(t as i32)])
        .unwrap()
}

/// Transitions inside the largest level-2 tile, in edge order.
pub fn pairs(tiles: &Tiles, mode: TravelMode) -> (GraphTilePtr, Vec<Pair>) {
    let tile = tiles
        .0
        .values()
        .filter(|t| t.id().level() == 2)
        .max_by_key(|t| t.directed_edges().len())
        .unwrap()
        .clone();
    let id = tile.id();
    let mut out = Vec::new();
    for (i, pred_edge) in tile.directed_edges().iter().enumerate() {
        let end = pred_edge.endnode();
        if end.tile_base() != id {
            continue;
        }
        let node = tile.node(end.id() as usize).unwrap();
        let pred = EdgeLabel::new(
            0,
            GraphId::new(id.tileid(), id.level(), i as u32),
            pred_edge,
            Cost::new(10.0, 10.0),
            10.0,
            mode,
            100,
            0,
            false,
            false,
            InternalTurn::NoTurn,
            0,
            false,
            false,
            0,
        );
        for j in 0..node.edge_count() {
            out.push(Pair {
                tile: id,
                node: end.id(),
                edge: node.edge_index() + j,
                pred,
            });
        }
    }
    (tile, out)
}
