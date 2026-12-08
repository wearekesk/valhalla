//! PBF reading on `osmpbf`: blobs are read in file order, decoded on the rayon pool in batches
//! and returned as owned objects in file order (libosmium's `osmium::io::Reader` equivalent).

use osmpbf::{BlobDecode, BlobReader, Element, RelMemberType};
use rayon::prelude::*;

use crate::error::{MjolnirError, Result};
use crate::tags::{TagTransform, Tags};

/// Blobs decoded per parallel batch; with one batch in flight while the previous one is consumed,
/// about twice this many are held decoded at once.
const BATCH_BLOBS: usize = 16;

/// The OSM entity kinds a pass reads (`osmium::osm_entity_bits`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Entity {
    Node,
    Way,
    Relation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemberType {
    Node,
    Way,
    Relation,
}

/// A node with its location in libosmium's fixed-point 1e-7 degrees.
pub(crate) struct OwnedNode {
    pub(crate) id: u64,
    pub(crate) lat7: i32,
    pub(crate) lon7: i32,
    pub(crate) changeset: u64,
    pub(crate) tags: Tags,
}

impl OwnedNode {
    /// `osmium::Location::lon()`.
    pub(crate) fn lon(&self) -> f64 {
        f64::from(self.lon7) / 1e7
    }

    /// `osmium::Location::lat()`.
    pub(crate) fn lat(&self) -> f64 {
        f64::from(self.lat7) / 1e7
    }
}

pub(crate) struct OwnedWay {
    pub(crate) id: u64,
    pub(crate) nodes: Vec<u64>,
    pub(crate) changeset: u64,
    /// The raw tag keys in file order (the closed-area check looks at the raw tags).
    pub(crate) raw_keys: Vec<String>,
    pub(crate) tags: Tags,
}

impl OwnedWay {
    pub(crate) fn raw_keys_any(&self, keys: &[&str]) -> bool {
        self.raw_keys.iter().any(|k| keys.contains(&k.as_str()))
    }
}

pub(crate) struct OwnedMember {
    pub(crate) member_type: MemberType,
    pub(crate) id: u64,
    pub(crate) role: String,
}

pub(crate) struct OwnedRelation {
    pub(crate) id: u64,
    pub(crate) changeset: u64,
    pub(crate) tags: Tags,
    pub(crate) members: Vec<OwnedMember>,
    /// The relation tags already run through the transform on the rayon pool.
    pub(crate) transformed: Option<Tags>,
}

pub(crate) enum Owned {
    Node(OwnedNode),
    Way(OwnedWay),
    Relation(OwnedRelation),
}

/// libosmium's `changeset_id_type` is `uint32_t`.
fn changeset(c: Option<i64>) -> u64 {
    u64::from(c.unwrap_or(0) as u32)
}

fn tags_of<'a>(it: impl Iterator<Item = (&'a str, &'a str)>) -> Tags {
    // `lua_rawset` in tag order: a repeated key keeps the last value
    let mut t = Tags::new();
    for (k, v) in it {
        t.insert(k.to_string(), v.to_string());
    }
    t
}

fn decode_blob(
    blob: &osmpbf::Blob,
    entity: Entity,
    relation_transform: Option<&dyn TagTransform>,
) -> Result<Vec<Owned>> {
    let mut out = Vec::new();
    let block = match blob.decode().map_err(pbf_err)? {
        BlobDecode::OsmData(block) => block,
        BlobDecode::OsmHeader(_) | BlobDecode::Unknown(_) => return Ok(out),
    };
    for element in block.elements() {
        match (entity, element) {
            (Entity::Node, Element::Node(n)) => out.push(Owned::Node(OwnedNode {
                id: n.id() as u64,
                lat7: n.decimicro_lat(),
                lon7: n.decimicro_lon(),
                changeset: changeset(n.info().changeset()),
                tags: tags_of(n.tags()),
            })),
            (Entity::Node, Element::DenseNode(n)) => out.push(Owned::Node(OwnedNode {
                id: n.id() as u64,
                lat7: n.decimicro_lat(),
                lon7: n.decimicro_lon(),
                changeset: changeset(n.info().map(osmpbf::DenseNodeInfo::changeset)),
                tags: tags_of(n.tags()),
            })),
            (Entity::Way, Element::Way(w)) => out.push(Owned::Way(OwnedWay {
                id: w.id() as u64,
                nodes: w.refs().map(|r| r as u64).collect(),
                changeset: changeset(w.info().changeset()),
                raw_keys: w.tags().map(|(k, _)| k.to_string()).collect(),
                tags: tags_of(w.tags()),
            })),
            (Entity::Relation, Element::Relation(r)) => {
                let tags = tags_of(r.tags());
                let transformed = match relation_transform {
                    Some(t) if !tags.is_empty() => Some(t.relation(&tags)),
                    _ => None,
                };
                out.push(Owned::Relation(OwnedRelation {
                    id: r.id() as u64,
                    changeset: changeset(r.info().changeset()),
                    members: r
                        .members()
                        .map(|m| OwnedMember {
                            member_type: match m.member_type {
                                RelMemberType::Node => MemberType::Node,
                                RelMemberType::Way => MemberType::Way,
                                RelMemberType::Relation => MemberType::Relation,
                            },
                            id: m.member_id as u64,
                            role: m.role().unwrap_or("").to_string(),
                        })
                        .collect(),
                    tags,
                    transformed,
                }));
            }
            _ => {}
        }
    }
    Ok(out)
}

#[allow(clippy::needless_pass_by_value)] // used as `map_err(pbf_err)`
fn pbf_err(e: osmpbf::Error) -> MjolnirError {
    MjolnirError::Runtime(format!("PBF read error: {e}"))
}

/// Reads `file`, decoding batches of blobs in parallel (with `map` applied to each decoded batch
/// on the pool), and calls `f` with every resulting item in file order.
pub(crate) fn for_each_batch<T, M, F>(
    file: &str,
    entity: Entity,
    relation_transform: Option<&dyn TagTransform>,
    map: M,
    mut f: F,
) -> Result<()>
where
    T: Send,
    M: Fn(Owned) -> Option<T> + Sync,
    F: FnMut(T) -> Result<()>,
{
    for_each_blob(file, entity, relation_transform, map, |items| {
        for item in items {
            f(item)?;
        }
        Ok(())
    })
}

/// [`for_each_batch`] with `f` borrowing each item; the consumed items are freed on the pool
/// instead of on the consuming thread.
pub(crate) fn for_each_batch_ref<T, M, F>(
    file: &str,
    entity: Entity,
    relation_transform: Option<&dyn TagTransform>,
    map: M,
    mut f: F,
) -> Result<()>
where
    T: Send + 'static,
    M: Fn(Owned) -> Option<T> + Sync,
    F: FnMut(&T) -> Result<()>,
{
    for_each_blob(file, entity, relation_transform, map, |items| {
        for item in &items {
            f(item)?;
        }
        rayon::spawn(move || drop(items));
        Ok(())
    })
}

/// Calls `f` with the mapped items of every blob in file order. A producer thread reads and
/// decodes the next batch while `f` consumes the current one.
fn for_each_blob<T, M, F>(
    file: &str,
    entity: Entity,
    relation_transform: Option<&dyn TagTransform>,
    map: M,
    mut f: F,
) -> Result<()>
where
    T: Send,
    M: Fn(Owned) -> Option<T> + Sync,
    F: FnMut(Vec<T>) -> Result<()>,
{
    let mut reader = BlobReader::from_path(file)
        .map_err(|e| MjolnirError::Runtime(format!("Failed to open PBF file {file}: {e}")))?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Vec<Result<Vec<T>>>>>(0);
    std::thread::scope(|scope| {
        let map = &map;
        scope.spawn(move || {
            loop {
                let mut blobs = Vec::with_capacity(BATCH_BLOBS);
                for _ in 0..BATCH_BLOBS {
                    match reader.next() {
                        Some(Ok(b)) => blobs.push(b),
                        Some(Err(e)) => {
                            let _ = tx.send(Err(pbf_err(e)));
                            return;
                        }
                        None => break,
                    }
                }
                if blobs.is_empty() {
                    return;
                }
                let decoded: Vec<Result<Vec<T>>> = blobs
                    .par_iter()
                    .map(|b| {
                        Ok(decode_blob(b, entity, relation_transform)?
                            .into_iter()
                            .filter_map(map)
                            .collect())
                    })
                    .collect();
                drop(blobs);
                if tx.send(Ok(decoded)).is_err() {
                    return;
                }
            }
        });
        for decoded in rx {
            for items in decoded? {
                f(items?)?;
            }
        }
        Ok(())
    })
}
