//! The ee172b7 SDK exports the discovery callback to WebAssembly.
use mod_api::*;
use std::sync::Arc;

struct Machine<F> {
    block: BlockKey,
    lookup: F,
}

impl<T: ?Sized + 'static, F> BlockCapabilityProvider<T> for Machine<F>
where
    F: Fn(&mut dyn ServerHost, BlockSide, BlockState, Option<BlockEntityRef>) -> Option<Box<T>>
        + Send
        + Sync,
{
    fn provide(&self, host: &mut dyn ServerHost, at: BlockSide) -> Option<Box<T>> {
        let state = at.level.block_state(host, at.pos)?;
        if state.block() != self.block {
            return None;
        }
        let entity = host.block_entity(at.level, at.pos);
        (self.lookup)(host, at, state, entity)
    }
}

pub(crate) fn register<T: ?Sized + 'static>(
    registrar: &mut dyn Registrar,
    key: &CapabilityKey<T>,
    fixed: bool,
    wrap: fn(Arc<dyn BlockCapabilityProvider<T>>) -> BlockProviderOf,
    block: &BlockKey,
    lookup: impl Fn(
        &mut dyn ServerHost,
        BlockSide,
        BlockState,
        Option<BlockEntityRef>,
    ) -> Option<Box<T>>
    + Send
    + Sync
    + 'static,
) {
    let handler = Machine {
        block: *block,
        lookup,
    };
    // Multipart faces and tunnels resolve dynamically. Advertising all their faces
    // as inventories would suppress other providers on the same cable.
    let provider = wrap(Arc::new(handler));
    if fixed {
        registrar.discoverable_block_capability(
            key.name,
            block,
            true,
            provider,
            Arc::new(Discovery(*block)),
        );
    } else {
        registrar.provide_block_capability(key.name, block, true, provider);
    }
}

struct Discovery(BlockKey);
impl BlockCapabilityDiscovery for Discovery {
    fn offers(
        &self,
        _: &dyn LevelHost,
        _: [i32; 3],
        _: Option<Direction>,
        state: BlockState,
        entity: Option<BlockEntityRef>,
    ) -> bool {
        state.block() == self.0 && entity.is_some()
    }
}
