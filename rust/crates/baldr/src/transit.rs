//! Ports of `transitdeparture.h`, `transitstop.h`, `transitroute.h`, `transitschedule.h` and
//! `transittransfer.h` with their `.cc` files.

use std::cmp::Ordering;

use crate::bitfield;
use crate::error::{Error, Result};
use crate::graphconstants::{
    K_ALL_DAYS_OF_WEEK, K_MAX_END_DAY, K_MAX_END_TIME, K_MAX_FREQUENCY, K_MAX_NAME_OFFSET,
    K_MAX_TRANSFER_TIME, K_MAX_TRANSIT_BLOCK_ID, K_MAX_TRANSIT_DEPARTURE_TIME,
    K_MAX_TRANSIT_ELAPSED_TIME, K_MAX_TRANSIT_LINE_ID, K_MAX_TRANSIT_ROUTES,
    K_MAX_TRANSIT_SCHEDULES, K_MAX_TRIP_ID, TransferType, TransitType, Traversability,
};

pub const K_FIXED_SCHEDULE: u32 = 0;
pub const K_FREQUENCY_SCHEDULE: u32 = 1;

/// A scheduled (fixed) or frequency-based departure from a transit stop (24 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TransitDeparture {
    w0: u64,
    w1: u64,
    /// `DepartureTimes` union of `FixedDeparture` and `FrequencyDeparture`.
    times: u64,
}

const _: () = assert!(std::mem::size_of::<TransitDeparture>() == 24);

bitfield! { TransitDeparture {
    w0: u64 {
        pub lineid -> u32, set_lineid: 20,
        pub routeindex -> u32, set_routeindex: 12,
        pub tripid -> u32, set_tripid: 32,
    }
    w1: u64 {
        pub blockid -> u32, set_blockid: 20,
        pub schedule_index -> u32, set_schedule_index: 12,
        pub headsign_offset -> u32, set_headsign_offset: 24,
        pub departure_type -> u32, set_departure_type: 2,
        pub wheelchair_accessible -> bool, set_wheelchair_accessible: 1,
        pub bicycle_accessible -> bool, set_bicycle_accessible: 1,
        spare -> u64, set_spare: 4,
    }
}}

/// Layout of the union word as `FixedDeparture`.
#[derive(Clone, Copy, Default)]
struct FixedDeparture {
    w: u64,
}
bitfield! { FixedDeparture {
    w: u64 {
        departure_time -> u32, set_departure_time: 17,
        elapsed_time -> u32, set_elapsed_time: 17,
        spare -> u64, set_spare: 30,
    }
}}

/// Layout of the union word as `FrequencyDeparture`.
#[derive(Clone, Copy, Default)]
struct FrequencyDeparture {
    w: u64,
}
bitfield! { FrequencyDeparture {
    w: u64 {
        departure_time -> u32, set_departure_time: 17,
        end_time -> u32, set_end_time: 17,
        frequency -> u32, set_frequency: 13,
        elapsed_time -> u32, set_elapsed_time: 17,
    }
}}

impl TransitDeparture {
    #[allow(clippy::too_many_arguments)]
    fn common(
        departure_type: u32,
        lineid: u32,
        tripid: u32,
        routeindex: u32,
        blockid: u32,
        headsign_offset: u32,
        schedule_index: u32,
        wheelchair_accessible: bool,
        bicycle_accessible: bool,
        headsign_err: &'static str,
    ) -> Result<Self> {
        let mut d = Self::default();
        d.set_departure_type(departure_type);
        if lineid > K_MAX_TRANSIT_LINE_ID {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit line Ids per tile",
            ));
        }
        d.set_lineid(lineid);
        if routeindex > K_MAX_TRANSIT_ROUTES {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit routes per tile",
            ));
        }
        d.set_routeindex(routeindex);
        if tripid > K_MAX_TRIP_ID {
            return Err(Error::runtime("TransitDeparture: Exceeded maximum trip Id"));
        }
        d.set_tripid(tripid);
        if headsign_offset > K_MAX_NAME_OFFSET {
            return Err(Error::runtime(headsign_err));
        }
        d.set_headsign_offset(headsign_offset);
        if blockid > K_MAX_TRANSIT_BLOCK_ID {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit block Id",
            ));
        }
        d.set_blockid(blockid);
        if schedule_index > K_MAX_TRANSIT_SCHEDULES {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit schedules per tile",
            ));
        }
        d.set_schedule_index(schedule_index);
        d.set_wheelchair_accessible(wheelchair_accessible);
        d.set_bicycle_accessible(bicycle_accessible);
        Ok(d)
    }

    /// Fixed-schedule departure.
    #[allow(clippy::too_many_arguments)]
    pub fn new_fixed(
        lineid: u32,
        tripid: u32,
        routeindex: u32,
        blockid: u32,
        headsign_offset: u32,
        departure_time: u32,
        elapsed_time: u32,
        schedule_index: u32,
        wheelchair_accessible: bool,
        bicycle_accessible: bool,
    ) -> Result<Self> {
        let mut d = Self::common(
            K_FIXED_SCHEDULE,
            lineid,
            tripid,
            routeindex,
            blockid,
            headsign_offset,
            schedule_index,
            wheelchair_accessible,
            bicycle_accessible,
            "TransitDeparture: Exceeded maximum headsign offset",
        )?;
        if departure_time > K_MAX_TRANSIT_DEPARTURE_TIME {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit departure time",
            ));
        }
        let mut f = FixedDeparture::default();
        f.set_departure_time(departure_time);
        if elapsed_time > K_MAX_TRANSIT_ELAPSED_TIME {
            tracing::error!("Elapsed time = {elapsed_time}");
            f.set_elapsed_time(K_MAX_TRANSIT_ELAPSED_TIME);
        } else {
            f.set_elapsed_time(elapsed_time);
        }
        d.times = f.w;
        Ok(d)
    }

    /// Frequency-based departure.
    #[allow(clippy::too_many_arguments)]
    pub fn new_frequency(
        lineid: u32,
        tripid: u32,
        routeindex: u32,
        blockid: u32,
        headsign_offset: u32,
        departure_time: u32,
        end_time: u32,
        frequency: u32,
        elapsed_time: u32,
        schedule_index: u32,
        wheelchair_accessible: bool,
        bicycle_accessible: bool,
    ) -> Result<Self> {
        let mut d = Self::common(
            K_FREQUENCY_SCHEDULE,
            lineid,
            tripid,
            routeindex,
            blockid,
            headsign_offset,
            schedule_index,
            wheelchair_accessible,
            bicycle_accessible,
            "TransitDeparture: Exceeded maximum name offset",
        )?;
        let mut f = FrequencyDeparture::default();
        if departure_time > K_MAX_TRANSIT_DEPARTURE_TIME {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit schedule departure time",
            ));
        }
        f.set_departure_time(departure_time);
        if end_time > K_MAX_END_TIME {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit schedule end time",
            ));
        }
        f.set_end_time(end_time);
        if frequency > K_MAX_FREQUENCY {
            return Err(Error::runtime(
                "TransitDeparture: Exceeded maximum transit schedule frequency",
            ));
        }
        f.set_frequency(frequency);
        if elapsed_time > K_MAX_TRANSIT_ELAPSED_TIME {
            tracing::error!("Elapsed time = {elapsed_time}");
            f.set_elapsed_time(K_MAX_TRANSIT_ELAPSED_TIME);
        } else {
            f.set_elapsed_time(elapsed_time);
        }
        d.times = f.w;
        Ok(d)
    }

    #[must_use]
    pub fn departure_time(&self) -> u32 {
        if self.departure_type() == K_FIXED_SCHEDULE {
            FixedDeparture { w: self.times }.departure_time()
        } else {
            FrequencyDeparture { w: self.times }.departure_time()
        }
    }

    #[must_use]
    pub fn elapsed_time(&self) -> u32 {
        if self.departure_type() == K_FIXED_SCHEDULE {
            FixedDeparture { w: self.times }.elapsed_time()
        } else {
            FrequencyDeparture { w: self.times }.elapsed_time()
        }
    }

    #[must_use]
    pub fn end_time(&self) -> u32 {
        FrequencyDeparture { w: self.times }.end_time()
    }

    #[must_use]
    pub fn frequency(&self) -> u32 {
        FrequencyDeparture { w: self.times }.frequency()
    }
}

impl PartialOrd for TransitDeparture {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The C++ `operator<`: line id, type, departure time, trip id; remaining fields break ties so
/// that the order is consistent with equality.
impl Ord for TransitDeparture {
    fn cmp(&self, other: &Self) -> Ordering {
        self.lineid()
            .cmp(&other.lineid())
            .then(self.departure_type().cmp(&other.departure_type()))
            .then(self.departure_time().cmp(&other.departure_time()))
            .then(self.tripid().cmp(&other.tripid()))
            .then((self.w0, self.w1, self.times).cmp(&(other.w0, other.w1, other.times)))
    }
}

/// A transit stop (8 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TransitStop {
    w0: u64,
}

const _: () = assert!(std::mem::size_of::<TransitStop>() == 8);

bitfield! { TransitStop {
    w0: u64 {
        pub one_stop_offset -> u32, set_one_stop_offset: 24,
        pub name_offset -> u32, set_name_offset: 24,
        pub generated -> bool, set_generated: 1,
        pub traversability -> Traversability, set_traversability: 2,
        spare -> u64, set_spare: 13,
    }
}}

impl TransitStop {
    pub fn new(
        one_stop_offset: u32,
        name_offset: u32,
        generated: bool,
        traversability: u32,
    ) -> Result<Self> {
        let mut s = Self::default();
        s.set_generated(generated);
        s.set_traversability(Traversability(traversability as u8));
        if one_stop_offset > K_MAX_NAME_OFFSET {
            return Err(Error::runtime("TransitStop: Exceeded maximum name offset"));
        }
        s.set_one_stop_offset(one_stop_offset);
        if name_offset > K_MAX_NAME_OFFSET {
            return Err(Error::runtime("TransitStop: Exceeded maximum name offset"));
        }
        s.set_name_offset(name_offset);
        Ok(s)
    }
}

/// A transit route (40 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TransitRoute {
    route_color: u32,
    route_text_color: u32,
    w0: u64,
    w1: u64,
    w2: u64,
    w3: u64,
}

const _: () = assert!(std::mem::size_of::<TransitRoute>() == 40);

bitfield! { TransitRoute {
    w0: u64 {
        pub route_type -> TransitType, set_route_type: 8,
        pub one_stop_offset -> u32, set_one_stop_offset: 24,
        spare1 -> u64, set_spare1: 32,
    }
    w1: u64 {
        pub op_by_onestop_id_offset -> u32, set_op_by_onestop_id_offset: 24,
        pub op_by_name_offset -> u32, set_op_by_name_offset: 24,
        spare2 -> u64, set_spare2: 16,
    }
    w2: u64 {
        pub op_by_website_offset -> u32, set_op_by_website_offset: 24,
        pub short_name_offset -> u32, set_short_name_offset: 24,
        spare3 -> u64, set_spare3: 16,
    }
    w3: u64 {
        pub long_name_offset -> u32, set_long_name_offset: 24,
        pub desc_offset -> u32, set_desc_offset: 24,
        spare4 -> u64, set_spare4: 16,
    }
}}

impl TransitRoute {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        route_type: TransitType,
        one_stop_offset: u32,
        op_by_onestop_id_offset: u32,
        op_by_name_offset: u32,
        op_by_website_offset: u32,
        route_color: u32,
        route_text_color: u32,
        short_name_offset: u32,
        long_name_offset: u32,
        desc_offset: u32,
    ) -> Result<Self> {
        let check = |v: u32| {
            if v > K_MAX_NAME_OFFSET {
                Err(Error::runtime("TransitRoute: Exceeded maximum name offset"))
            } else {
                Ok(v)
            }
        };
        let mut r = Self {
            route_color,
            route_text_color,
            ..Self::default()
        };
        r.set_route_type(route_type);
        r.set_one_stop_offset(check(one_stop_offset)?);
        r.set_op_by_onestop_id_offset(check(op_by_onestop_id_offset)?);
        r.set_op_by_name_offset(check(op_by_name_offset)?);
        r.set_op_by_website_offset(check(op_by_website_offset)?);
        r.set_short_name_offset(check(short_name_offset)?);
        r.set_long_name_offset(check(long_name_offset)?);
        r.set_desc_offset(check(desc_offset)?);
        Ok(r)
    }

    #[must_use]
    pub fn route_color(&self) -> u32 {
        self.route_color
    }

    #[must_use]
    pub fn route_text_color(&self) -> u32 {
        self.route_text_color
    }
}

/// Validity of a departure: a day bitmask from the tile creation date plus a day-of-week mask
/// (16 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TransitSchedule {
    days: u64,
    w0: u64,
}

const _: () = assert!(std::mem::size_of::<TransitSchedule>() == 16);

bitfield! { TransitSchedule {
    w0: u64 {
        pub days_of_week -> u32, set_days_of_week: 7,
        pub end_day -> u32, set_end_day: 6,
        spare -> u64, set_spare: 51,
    }
}}

impl TransitSchedule {
    pub fn new(days: u64, dow: u32, end_day: u32) -> Result<Self> {
        let mut s = Self { days, w0: 0 };
        if dow > u32::from(K_ALL_DAYS_OF_WEEK) {
            return Err(Error::runtime(
                "TransitSchedule: Exceeded days of week mask",
            ));
        }
        s.set_days_of_week(dow);
        if end_day > K_MAX_END_DAY {
            tracing::error!("TransitSchedule: Exceeded maximum end day");
            s.set_end_day(K_MAX_END_DAY);
        } else {
            s.set_end_day(end_day);
        }
        Ok(s)
    }

    #[must_use]
    pub fn days(&self) -> u64 {
        self.days
    }

    /// `IsValid`: the day bitmask is used up to `end_day`, the day-of-week mask afterwards.
    #[must_use]
    pub fn is_valid(&self, day: u32, dow: u32, date_before_tile: bool) -> bool {
        if !date_before_tile && day <= self.end_day() {
            self.days & 1u64.wrapping_shl(day) != 0
        } else {
            (self.days_of_week() & dow) > 0
        }
    }
}

impl PartialOrd for TransitSchedule {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The C++ `operator<`: days, days of week, end day (spare bits break remaining ties).
impl Ord for TransitSchedule {
    fn cmp(&self, other: &Self) -> Ordering {
        self.days
            .cmp(&other.days)
            .then(self.days_of_week().cmp(&other.days_of_week()))
            .then(self.end_day().cmp(&other.end_day()))
            .then(self.w0.cmp(&other.w0))
    }
}

/// A transfer between two stops (12 bytes).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct TransitTransfer {
    from_stopid: u32,
    to_stopid: u32,
    w0: u32,
}

const _: () = assert!(std::mem::size_of::<TransitTransfer>() == 12);

bitfield! { TransitTransfer {
    w0: u32 {
        pub transfer_type -> TransferType, set_transfer_type: 4,
        pub mintime -> u32, set_mintime: 16,
        spare -> u32, set_spare: 12,
    }
}}

impl TransitTransfer {
    #[must_use]
    pub fn new(
        from_stopid: u32,
        to_stopid: u32,
        transfer_type: TransferType,
        mintime: u32,
    ) -> Self {
        let mut t = Self {
            from_stopid,
            to_stopid,
            w0: 0,
        };
        t.set_transfer_type(transfer_type);
        if mintime > K_MAX_TRANSFER_TIME {
            tracing::error!("TransitTransfer: Exceeded maximum transfer time");
            t.set_mintime(K_MAX_TRANSFER_TIME);
        } else {
            t.set_mintime(mintime);
        }
        t
    }

    #[must_use]
    pub fn from_stopid(&self) -> u32 {
        self.from_stopid
    }

    #[must_use]
    pub fn to_stopid(&self) -> u32 {
        self.to_stopid
    }

    /// The C++ `operator<`: from stop, then to stop.
    #[must_use]
    pub fn cpp_cmp(&self, other: &Self) -> Ordering {
        self.from_stopid
            .cmp(&other.from_stopid)
            .then(self.to_stopid.cmp(&other.to_stopid))
    }
}
