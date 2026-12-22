//! c666da0's WASM host returns Decode(Eof) on discoverable_block_capability.
//! Register just the acquisition handler. The SDK still exposes this operation
//! separately for providers without a read-only discovery callback.
use mod_api::*;
use std::sync::Arc;

struct Machine<F> {
    block: BlockKey,
    lookup: F,
}

impl<T: ?Sized + 'static, F> BlockCapabilityProvider<T> for Machine<F>
where
    F: Fn(&mut dyn ServerHost, BlockSide, BlockState, Option<BlockEntityRef>) -> Option<Box<T>>
        + Send + Sync,
{
    fn provide(&self, host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<T>> {
        let state = at.level.block_state(host, at.pos)?;
        if state.block() != self.block { return None; }
        let entity = host.block_entity(at.level, at.pos);
        (self.lookup)(host, at, state, entity)
    }
}

pub(crate) fn register<T: ?Sized + 'static>(
    registrar: &mut dyn Registrar,
    key: &CapabilityKey<T>,
    wrap: fn(Arc<dyn BlockCapabilityProvider<T>>) -> BlockProviderOf,
    block: &BlockKey,
    lookup: impl Fn(&mut dyn ServerHost, BlockSide, BlockState, Option<BlockEntityRef>) -> Option<Box<T>>
        + Send + Sync + 'static,
) {
    let handler = Machine { block: *block, lookup };
    registrar.provide_block_capability(key.name, block, true, wrap(Arc::new(handler)));
}
