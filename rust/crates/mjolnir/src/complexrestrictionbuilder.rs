//! Port of `valhalla/mjolnir/complexrestrictionbuilder.h` / `src/mjolnir/complexrestrictionbuilder.cc`.

use baldr::GraphId;
use baldr::complex_restriction::{
    ComplexRestriction, ComplexRestrictionRef, K_MAX_VIAS_PER_RESTRICTION,
};

/// A complex restriction head plus its via edges, serializable into a tile.
#[derive(Debug, Clone, Default)]
pub struct ComplexRestrictionBuilder {
    pub head: ComplexRestriction,
    via_list: Vec<GraphId>,
}

impl std::ops::Deref for ComplexRestrictionBuilder {
    type Target = ComplexRestriction;
    fn deref(&self) -> &ComplexRestriction {
        &self.head
    }
}

impl std::ops::DerefMut for ComplexRestrictionBuilder {
    fn deref_mut(&mut self) -> &mut ComplexRestriction {
        &mut self.head
    }
}

impl ComplexRestrictionBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Copies the fixed part of a stored restriction (the vias must be set separately).
    pub fn from_restriction(restriction: ComplexRestriction) -> Self {
        Self {
            head: restriction,
            via_list: Vec::new(),
        }
    }

    /// Copies a stored restriction including its vias.
    pub fn from_ref(r: &ComplexRestrictionRef<'_>) -> Self {
        let mut b = Self::from_restriction(r.head);
        if r.via_count() > 0 {
            let vias: Vec<GraphId> = r.vias().collect();
            b.set_via_list(vias);
        }
        b
    }

    pub fn set_via_list(&mut self, via_list: Vec<GraphId>) {
        if via_list.len() <= K_MAX_VIAS_PER_RESTRICTION {
            self.via_list = via_list;
        }
        let n = self.via_list.len();
        self.head.set_via_count(n.min(u8::MAX as usize) as u8);
    }

    pub fn via_list(&self) -> &[GraphId] {
        &self.via_list
    }

    /// `operator<<`: the 24-byte head followed by the via ids.
    pub fn write_to(&self, out: &mut Vec<u8>) {
        let via_count = self.via_list.len().min(K_MAX_VIAS_PER_RESTRICTION);
        out.extend_from_slice(bytemuck::bytes_of(&self.head));
        for v in &self.via_list[..via_count] {
            out.extend_from_slice(&v.value.to_le_bytes());
        }
    }
}

/// `operator==`: used to avoid duplicate restrictions in tiles.
impl PartialEq for ComplexRestrictionBuilder {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.head, &other.head);
        if a.from_graphid() != b.from_graphid()
            || a.to_graphid() != b.to_graphid()
            || a.restriction_type() != b.restriction_type()
            || a.modes() != b.modes()
            || a.has_dt() != b.has_dt()
            || a.probability() != b.probability()
        {
            return false;
        }
        if a.has_dt()
            && (a.begin_day_dow() != b.begin_day_dow()
                || a.begin_hrs() != b.begin_hrs()
                || a.begin_mins() != b.begin_mins()
                || a.begin_month() != b.begin_month()
                || a.begin_week() != b.begin_week()
                || a.dow() != b.dow()
                || a.dt_type() != b.dt_type()
                || a.end_day_dow() != b.end_day_dow()
                || a.end_hrs() != b.end_hrs()
                || a.end_mins() != b.end_mins()
                || a.end_month() != b.end_month()
                || a.end_week() != b.end_week())
        {
            return false;
        }
        self.via_list == other.via_list
    }
}
