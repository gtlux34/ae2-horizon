// Standalone declaration for consumers on SDK 0342a42. Copy this file into
// an independent add-on to query AE2 without linking the provider crate.
use mod_api::{CapabilityKey, ServerHost};

/// Read-only capability on the full ME Interface. None means unavailable.
#[mod_api::extension]
pub trait MeGridStatus: Send + Sync {
    /// Current stored AE, capacity in AE and channels in use, in that order.
    fn grid(&self, host: &mut dyn ServerHost) -> Option<[i64; 3]>;
    /// Count a plain item with default components. Excludes remote previews.
    fn item_count(&self, host: &mut dyn ServerHost, id: &str) -> Option<i64>;
}

pub const ME_GRID_STATUS: CapabilityKey<dyn MeGridStatus> =
    CapabilityKey::extension("ae2:grid_status");
