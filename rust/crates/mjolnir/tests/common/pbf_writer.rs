//! A minimal OSM PBF writer for tests (uncompressed blobs, plain nodes, one group per kind).

#![allow(
    dead_code,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]

use std::collections::HashMap;

pub type Tags = Vec<(String, String)>;

pub struct Node {
    pub id: i64,
    pub lon: f64,
    pub lat: f64,
    pub tags: Tags,
}

pub struct Way {
    pub id: i64,
    pub nodes: Vec<i64>,
    pub tags: Tags,
}

#[derive(Clone, Copy)]
pub enum MemberType {
    Node = 0,
    Way = 1,
    Relation = 2,
}

pub struct Member {
    pub member_type: MemberType,
    pub id: i64,
    pub role: String,
}

pub struct Relation {
    pub id: i64,
    pub members: Vec<Member>,
    pub tags: Tags,
}

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn key(out: &mut Vec<u8>, field: u32, wire: u32) {
    varint(out, u64::from((field << 3) | wire));
}

fn bytes_field(out: &mut Vec<u8>, field: u32, b: &[u8]) {
    key(out, field, 2);
    varint(out, b.len() as u64);
    out.extend_from_slice(b);
}

fn int_field(out: &mut Vec<u8>, field: u32, v: u64) {
    key(out, field, 0);
    varint(out, v);
}

fn packed(out: &mut Vec<u8>, field: u32, vals: impl IntoIterator<Item = u64>) {
    let mut buf = Vec::new();
    for v in vals {
        varint(&mut buf, v);
    }
    bytes_field(out, field, &buf);
}

#[derive(Default)]
struct StringTable {
    strings: Vec<String>,
    index: HashMap<String, u32>,
}

impl StringTable {
    fn new() -> Self {
        let mut t = StringTable::default();
        t.id("");
        t
    }
    fn id(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.index.get(s) {
            return i;
        }
        let i = self.strings.len() as u32;
        self.strings.push(s.to_string());
        self.index.insert(s.to_string(), i);
        i
    }
}

fn blob(out: &mut Vec<u8>, kind: &str, data: &[u8]) {
    let mut blob = Vec::new();
    bytes_field(&mut blob, 1, data);
    int_field(&mut blob, 2, data.len() as u64);
    let mut header = Vec::new();
    bytes_field(&mut header, 1, kind.as_bytes());
    int_field(&mut header, 3, blob.len() as u64);
    out.extend_from_slice(&(header.len() as u32).to_be_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&blob);
}

fn tags_of(t: &mut StringTable, out: &mut Vec<u8>, tags: &Tags) {
    if tags.is_empty() {
        return;
    }
    let keys: Vec<u64> = tags.iter().map(|(k, _)| u64::from(t.id(k))).collect();
    let vals: Vec<u64> = tags.iter().map(|(_, v)| u64::from(t.id(v))).collect();
    packed(out, 2, keys);
    packed(out, 3, vals);
}

fn block(table: &StringTable, group: &[u8]) -> Vec<u8> {
    let mut st = Vec::new();
    for s in &table.strings {
        bytes_field(&mut st, 1, s.as_bytes());
    }
    let mut pb = Vec::new();
    bytes_field(&mut pb, 1, &st);
    bytes_field(&mut pb, 2, group);
    pb
}

/// Write the entities to `path` as an OSM PBF (header, then one data blob each for nodes, ways
/// and relations, each sorted by id).
pub fn write(path: &std::path::Path, nodes: &[Node], ways: &[Way], relations: &[Relation]) {
    let mut out = Vec::new();
    let mut header = Vec::new();
    bytes_field(&mut header, 4, b"OsmSchema-V0.6");
    blob(&mut out, "OSMHeader", &header);

    // nodes
    let mut t = StringTable::new();
    let mut group = Vec::new();
    for n in nodes {
        let mut m = Vec::new();
        int_field(&mut m, 1, zigzag(n.id));
        tags_of(&mut t, &mut m, &n.tags);
        int_field(&mut m, 8, zigzag((n.lat * 1e7).round() as i64));
        int_field(&mut m, 9, zigzag((n.lon * 1e7).round() as i64));
        bytes_field(&mut group, 1, &m);
    }
    blob(&mut out, "OSMData", &block(&t, &group));

    // ways
    let mut t = StringTable::new();
    let mut group = Vec::new();
    for w in ways {
        let mut m = Vec::new();
        int_field(&mut m, 1, w.id as u64);
        tags_of(&mut t, &mut m, &w.tags);
        let mut prev = 0i64;
        packed(
            &mut m,
            8,
            w.nodes.iter().map(|&r| {
                let d = r - prev;
                prev = r;
                zigzag(d)
            }),
        );
        bytes_field(&mut group, 3, &m);
    }
    blob(&mut out, "OSMData", &block(&t, &group));

    // relations
    let mut t = StringTable::new();
    let mut group = Vec::new();
    for r in relations {
        let mut m = Vec::new();
        int_field(&mut m, 1, r.id as u64);
        tags_of(&mut t, &mut m, &r.tags);
        let roles: Vec<u64> = r
            .members
            .iter()
            .map(|mb| u64::from(t.id(&mb.role)))
            .collect();
        packed(&mut m, 8, roles);
        let mut prev = 0i64;
        packed(
            &mut m,
            9,
            r.members.iter().map(|mb| {
                let d = mb.id - prev;
                prev = mb.id;
                zigzag(d)
            }),
        );
        packed(&mut m, 10, r.members.iter().map(|mb| mb.member_type as u64));
        bytes_field(&mut group, 4, &m);
    }
    blob(&mut out, "OSMData", &block(&t, &group));

    std::fs::write(path, out).expect("write pbf");
}
