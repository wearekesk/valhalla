//! Port of `odin/worker.h` / `worker.cc` (`odin_worker_t`). Serializing the directions is tyr's
//! job; `narrate` only fills `api.directions`.

use std::panic::{AssertUnwindSafe, catch_unwind};

use errors::ValhallaError;
use proto::Api;

use crate::directions_builder::DirectionsBuilder;
use crate::markup_formatter::MarkupFormatter;

pub struct OdinWorker {
    markup_formatter: MarkupFormatter,
}

impl OdinWorker {
    pub fn new(config: &config::Config) -> Self {
        Self {
            markup_formatter: MarkupFormatter::new(config),
        }
    }

    /// `odin_worker_t::narrate` minus serialization. Any failure becomes error 202 carrying the
    /// failure's message, as C++ rethrows every `std::exception`. Ported code panics where C++
    /// throws on impossible inputs, so panics are caught and mapped the same way.
    pub fn narrate(&self, api: &mut Api) -> Result<(), ValhallaError> {
        let result = catch_unwind(AssertUnwindSafe(|| {
            DirectionsBuilder::build(api, &self.markup_formatter)
        }));
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(what)) => Err(ValhallaError::new(202, &what)),
            Err(payload) => {
                let what = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Err(ValhallaError::new(202, &what))
            }
        }
    }

    pub fn markup_formatter(&self) -> &MarkupFormatter {
        &self.markup_formatter
    }
}
