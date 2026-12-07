//! protobuf-C++-style accessors over the prost types: unset sub-messages read as their
//! defaults, and oneof getters return the default value when the case is unset.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use midgard::pointll::PointLL;
use proto::{LatLng, lat_lng};

static DEFAULTS: LazyLock<Mutex<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The shared default instance of `T`, like a C++ protobuf `default_instance()`.
///
/// # Panics
/// Never: each entry is created for its own `TypeId`.
#[must_use]
pub fn default_instance<T: Default + Send + Sync + 'static>() -> &'static T {
    let mut map = DEFAULTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let any: &'static (dyn Any + Send + Sync) = *map
        .entry(TypeId::of::<T>())
        .or_insert_with(|| Box::leak(Box::new(T::default())));
    any.downcast_ref::<T>().expect("default instance type")
}

/// `msg.field()` for an optional sub-message.
pub trait Msg<T> {
    fn get(&self) -> &T;
}

impl<T: Default + Send + Sync + 'static> Msg<T> for Option<T> {
    #[inline]
    fn get(&self) -> &T {
        match self {
            Some(v) => v,
            None => default_instance::<T>(),
        }
    }
}

#[must_use]
pub fn lat(ll: &LatLng) -> f64 {
    match ll.has_lat {
        Some(lat_lng::HasLat::Lat(v)) => v,
        None => 0.0,
    }
}

#[must_use]
pub fn lng(ll: &LatLng) -> f64 {
    match ll.has_lng {
        Some(lat_lng::HasLng::Lng(v)) => v,
        None => 0.0,
    }
}

#[must_use]
pub fn has_lat(ll: &LatLng) -> bool {
    ll.has_lat.is_some()
}

#[must_use]
pub fn has_lng(ll: &LatLng) -> bool {
    ll.has_lng.is_some()
}

/// `to_ll(LatLng)` from `proto_conversions.h`.
#[must_use]
pub fn to_ll(ll: &Option<LatLng>) -> PointLL {
    let ll = ll.get();
    PointLL::new(lng(ll), lat(ll))
}
