// Shared wire declaration. Copy into a standalone consumer without linking AE2.
use mod_api::{ServerHost, ServiceKey};

/// A live query in the acting level. Requests use the same validation and
/// CPU scheduler as linked addons. No stored handles or access to parked worlds.
#[mod_api::extension]
pub trait MeNetworkService: Send + Sync {
    fn status(&self, host: &mut dyn ServerHost, pos: [i32; 3]) -> Option<[i64; 3]>;
    fn count(&self, host: &mut dyn ServerHost, pos: [i32; 3], id: &str) -> Option<i64>;
    fn crafting(&self, host: &mut dyn ServerHost, pos: [i32; 3], id: &str) -> Option<bool>;
    fn request(&self, host: &mut dyn ServerHost, pos: [i32; 3], id: &str, amount: u32) -> bool;
}

pub const ME_NETWORK: ServiceKey<dyn MeNetworkService> = ServiceKey::new("ae2_horizon:network_v1");
