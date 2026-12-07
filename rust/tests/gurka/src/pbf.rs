//! OSM PBF output laid out the way libosmium's `pbf_output_format` writes it with default
//! options: a zlib-compressed `OSMHeader` blob, then `OSMData` blobs of at most 8000 objects of
//! one type each, nodes as `DenseNodes`, full metadata (version, timestamp, changeset, uid, user).

use std::collections::HashMap;
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use prost::Message;

#[allow(clippy::all, clippy::pedantic)]
pub mod osmpbf {
    include!(concat!(env!("OUT_DIR"), "/osmpbf.rs"));
}

/// libosmium `max_entities_per_block`.
const MAX_ENTITIES_PER_BLOCK: usize = 8000;

pub type Tags = Vec<(String, String)>;

/// `osmium::item_type` order: nodes sort before ways before relations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemType {
    Node,
    Way,
    Relation,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub item_type: ItemType,
    pub id: i64,
    pub role: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Object {
    /// Coordinates in osmium fixed point (1e-7 degrees).
    Node {
        lon7: i32,
        lat7: i32,
    },
    Way {
        refs: Vec<i64>,
    },
    Relation {
        members: Vec<Member>,
    },
}

/// One OSM object with its metadata (`uid` and `user` are always 0 / empty).
#[derive(Debug, Clone, PartialEq)]
pub struct OsmObject {
    pub id: i64,
    pub version: i32,
    pub timestamp: i64,
    pub changeset: i64,
    pub tags: Tags,
    pub object: Object,
}

impl OsmObject {
    #[must_use]
    pub fn item_type(&self) -> ItemType {
        match self.object {
            Object::Node { .. } => ItemType::Node,
            Object::Way { .. } => ItemType::Way,
            Object::Relation { .. } => ItemType::Relation,
        }
    }
}

/// `osmium::Location::double_to_fix`.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn double_to_fix(c: f64) -> i32 {
    (c * 10_000_000.0).round() as i32
}

#[derive(Default)]
struct StringTable {
    strings: Vec<Vec<u8>>,
    index: HashMap<String, u32>,
}

impl StringTable {
    fn new() -> Self {
        let mut t = Self::default();
        t.add("");
        t
    }

    #[allow(clippy::cast_possible_truncation)]
    fn add(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.index.get(s) {
            return i;
        }
        let i = self.strings.len() as u32;
        self.strings.push(s.as_bytes().to_vec());
        self.index.insert(s.to_owned(), i);
        i
    }
}

fn write_blob(out: &mut impl Write, kind: &str, raw: &[u8]) -> std::io::Result<()> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(raw)?;
    let blob = osmpbf::Blob {
        raw_size: Some(i32::try_from(raw.len()).map_err(std::io::Error::other)?),
        data: Some(osmpbf::blob::Data::ZlibData(z.finish()?)),
    };
    let blob_bytes = blob.encode_to_vec();
    let header = osmpbf::BlobHeader {
        r#type: kind.to_owned(),
        indexdata: None,
        datasize: i32::try_from(blob_bytes.len()).map_err(std::io::Error::other)?,
    };
    let header_bytes = header.encode_to_vec();
    out.write_all(
        &u32::try_from(header_bytes.len())
            .map_err(std::io::Error::other)?
            .to_be_bytes(),
    )?;
    out.write_all(&header_bytes)?;
    out.write_all(&blob_bytes)
}

fn info(o: &OsmObject, st: &mut StringTable) -> osmpbf::Info {
    osmpbf::Info {
        version: Some(o.version),
        timestamp: Some(o.timestamp),
        changeset: Some(o.changeset),
        uid: Some(0),
        user_sid: Some(st.add("")),
        visible: None,
    }
}

fn keys_vals(tags: &Tags, st: &mut StringTable) -> (Vec<u32>, Vec<u32>) {
    tags.iter().map(|(k, v)| (st.add(k), st.add(v))).unzip()
}

#[allow(clippy::cast_possible_wrap)]
fn encode_block(objects: &[&OsmObject]) -> Vec<u8> {
    let mut st = StringTable::new();
    let mut group = osmpbf::PrimitiveGroup::default();
    match objects[0].item_type() {
        ItemType::Node => {
            let mut dense = osmpbf::DenseNodes::default();
            let mut di = osmpbf::DenseInfo::default();
            let (mut id, mut lat, mut lon, mut ts, mut cs, mut sid) =
                (0i64, 0i64, 0i64, 0i64, 0i64, 0i32);
            for o in objects {
                let Object::Node { lon7, lat7 } = o.object else {
                    unreachable!("node block")
                };
                dense.id.push(o.id - id);
                id = o.id;
                dense.lat.push(i64::from(lat7) - lat);
                lat = i64::from(lat7);
                dense.lon.push(i64::from(lon7) - lon);
                lon = i64::from(lon7);
                di.version.push(o.version);
                di.timestamp.push(o.timestamp - ts);
                ts = o.timestamp;
                di.changeset.push(o.changeset - cs);
                cs = o.changeset;
                di.uid.push(0);
                let user = st.add("") as i32;
                di.user_sid.push(user - sid);
                sid = user;
                for (k, v) in &o.tags {
                    dense.keys_vals.push(st.add(k) as i32);
                    dense.keys_vals.push(st.add(v) as i32);
                }
                dense.keys_vals.push(0);
            }
            dense.denseinfo = Some(di);
            group.dense = Some(dense);
        }
        ItemType::Way => {
            for o in objects {
                let Object::Way { refs } = &o.object else {
                    unreachable!("way block")
                };
                let (keys, vals) = keys_vals(&o.tags, &mut st);
                let mut prev = 0i64;
                let refs = refs
                    .iter()
                    .map(|r| {
                        let d = r - prev;
                        prev = *r;
                        d
                    })
                    .collect();
                group.ways.push(osmpbf::Way {
                    id: o.id,
                    keys,
                    vals,
                    info: Some(info(o, &mut st)),
                    refs,
                    lat: Vec::new(),
                    lon: Vec::new(),
                });
            }
        }
        ItemType::Relation => {
            for o in objects {
                let Object::Relation { members } = &o.object else {
                    unreachable!("relation block")
                };
                let (keys, vals) = keys_vals(&o.tags, &mut st);
                let mut prev = 0i64;
                let mut rel = osmpbf::Relation {
                    id: o.id,
                    keys,
                    vals,
                    info: Some(info(o, &mut st)),
                    ..osmpbf::Relation::default()
                };
                for m in members {
                    rel.roles_sid.push(st.add(&m.role) as i32);
                    rel.memids.push(m.id - prev);
                    prev = m.id;
                    rel.types.push(match m.item_type {
                        ItemType::Node => osmpbf::relation::MemberType::Node,
                        ItemType::Way => osmpbf::relation::MemberType::Way,
                        ItemType::Relation => osmpbf::relation::MemberType::Relation,
                    } as i32);
                }
                group.relations.push(rel);
            }
        }
    }
    osmpbf::PrimitiveBlock {
        stringtable: osmpbf::StringTable { s: st.strings },
        primitivegroup: vec![group],
        granularity: None,
        lat_offset: None,
        lon_offset: None,
        date_granularity: None,
    }
    .encode_to_vec()
}

/// Writes `objects` in the given order to `filename`, overwriting it.
///
/// # Errors
/// I/O failures.
pub fn write_pbf(filename: &str, generator: &str, objects: &[OsmObject]) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(filename)?);
    let header = osmpbf::HeaderBlock {
        bbox: None,
        required_features: vec!["OsmSchema-V0.6".to_owned(), "DenseNodes".to_owned()],
        optional_features: Vec::new(),
        writingprogram: Some(generator.to_owned()),
        source: None,
        osmosis_replication_timestamp: None,
        osmosis_replication_sequence_number: None,
        osmosis_replication_base_url: None,
    };
    write_blob(&mut out, "OSMHeader", &header.encode_to_vec())?;

    let mut start = 0;
    while start < objects.len() {
        let kind = objects[start].item_type();
        let mut end = start;
        while end < objects.len()
            && end - start < MAX_ENTITIES_PER_BLOCK
            && objects[end].item_type() == kind
        {
            end += 1;
        }
        let block: Vec<&OsmObject> = objects[start..end].iter().collect();
        write_blob(&mut out, "OSMData", &encode_block(&block))?;
        start = end;
    }
    out.flush()
}
