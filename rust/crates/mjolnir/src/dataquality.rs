//! Port of `valhalla/mjolnir/dataquality.h` / `src/mjolnir/dataquality.cc`.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;
use std::path::PathBuf;

use baldr::GraphId;

/// `DataIssueType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataIssueType {
    DuplicateWays = 0,
    UnconnectedLinkEdge = 1,
    IncompatibleLinkUse = 2,
}

/// `DuplicateWay`, ordered by descending edge count.
#[derive(Debug, Clone, Copy)]
pub struct DuplicateWay {
    pub wayid1: u64,
    pub wayid2: u64,
    pub edgecount: u32,
}

/// Statistics and data quality issues collected while building tiles.
#[derive(Debug, Clone)]
pub struct DataQuality {
    pub nodecount: u32,
    pub directededge_count: u32,
    pub edgeinfocount: u32,
    pub simplerestrictions: u32,
    pub timedrestrictions: u32,
    pub culdesaccount: u32,
    pub forward_restrictions_count: u32,
    pub reverse_restrictions_count: u32,
    pub node_counts: [u32; 128],
    unconnectedlinks: HashSet<u32>,
    incompatiblelinkuse: HashSet<u32>,
    duplicateways: BTreeMap<(u32, u32), u32>,
    output_dir: PathBuf,
}

impl DataQuality {
    pub fn new(output_dir: impl Into<PathBuf>) -> Self {
        let output_dir = output_dir.into();
        if !output_dir.as_os_str().is_empty() && !output_dir.exists() {
            let _ = std::fs::create_dir_all(&output_dir);
        }
        Self {
            nodecount: 0,
            directededge_count: 0,
            edgeinfocount: 0,
            simplerestrictions: 0,
            timedrestrictions: 0,
            culdesaccount: 0,
            forward_restrictions_count: 0,
            reverse_restrictions_count: 0,
            node_counts: [0; 128],
            unconnectedlinks: HashSet::new(),
            incompatiblelinkuse: HashSet::new(),
            duplicateways: BTreeMap::new(),
            output_dir,
        }
    }

    /// `AddStatistics`.
    pub fn add_statistics(&mut self, stats: &DataQuality) {
        self.nodecount += stats.nodecount;
        self.directededge_count += stats.directededge_count;
        self.edgeinfocount += stats.edgeinfocount;
        self.simplerestrictions += stats.simplerestrictions;
        self.timedrestrictions += stats.timedrestrictions;
        self.culdesaccount += stats.culdesaccount;
        for i in 0..128 {
            self.node_counts[i] += stats.node_counts[i];
        }
    }

    /// `AddIssue` (way ids are truncated to the `uint32_t` keys of the C++ containers).
    pub fn add_issue(
        &mut self,
        issuetype: DataIssueType,
        _graphid: GraphId,
        wayid1: u64,
        wayid2: u64,
    ) {
        match issuetype {
            DataIssueType::DuplicateWays => {
                *self
                    .duplicateways
                    .entry((wayid1 as u32, wayid2 as u32))
                    .or_insert(0) += 1;
            }
            DataIssueType::UnconnectedLinkEdge => {
                self.unconnectedlinks.insert(wayid1 as u32);
            }
            DataIssueType::IncompatibleLinkUse => {
                self.incompatiblelinkuse.insert(wayid1 as u32);
            }
        }
    }

    /// `LogStatistics`.
    pub fn log_statistics(&self) {
        tracing::info!("Node Count = {}", self.nodecount);
        tracing::info!("Directed Edge Count = {}", self.directededge_count);
        tracing::info!("EdgeInfo Count = {}", self.edgeinfocount);
        tracing::debug!("Simple Restriction Count = {}", self.simplerestrictions);
        tracing::debug!("Timed  Restriction Count = {}", self.timedrestrictions);
        tracing::debug!("Cul-de-Sac Count = {}", self.culdesaccount);
        tracing::debug!("Node edge count histogram:");
        for (i, c) in self.node_counts.iter().enumerate() {
            if *c > 0 {
                tracing::debug!("{i}: {c}");
            }
        }
    }

    /// `LogIssues`: logs link issues and writes `duplicateways.txt` when an output dir is set.
    pub fn log_issues(&self) {
        if !self.unconnectedlinks.is_empty() {
            tracing::warn!("Link edges that are not connected. OSM Way Ids");
            for w in &self.unconnectedlinks {
                tracing::warn!("{w}");
            }
        }
        if !self.incompatiblelinkuse.is_empty() {
            tracing::warn!("Link edges that have incompatible use. OSM Way Ids:");
            for w in &self.incompatiblelinkuse {
                tracing::warn!("{w}");
            }
        }
        if self.output_dir.as_os_str().is_empty() || self.duplicateways.is_empty() {
            return;
        }
        tracing::warn!("Duplicate Ways: count = {}", self.duplicateways.len());
        let mut duplicates = 0u32;
        let mut dups: Vec<DuplicateWay> = Vec::new();
        for (&(a, b), &n) in &self.duplicateways {
            dups.push(DuplicateWay {
                wayid1: u64::from(a),
                wayid2: u64::from(b),
                edgecount: n,
            });
            duplicates += n;
        }
        tracing::warn!(
            "Duplicate ways {} duplicate edges = {duplicates}",
            self.duplicateways.len()
        );
        crate::cxx::sort_by_less(&mut dups, |a, b| a.edgecount > b.edgecount);
        let path = self.output_dir.join("duplicateways.txt");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = writeln!(f, "WayID1   WayID2    DuplicateEdges");
            for d in &dups {
                let _ = writeln!(f, "{},{},{}", d.wayid1, d.wayid2, d.edgecount);
            }
        }
    }
}
