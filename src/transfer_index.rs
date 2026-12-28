// Horizon Infinity: index the server crafting list in bounded batches.
// Lookups do not hold a lock while the terminal calls back into the game.
use mod_api::{Host, Recipe};

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn find(host: &dyn Host, kind: &str, id: &str) -> Option<Recipe> {
    host.recipes_of_type(kind).iter().find(|r| r.id == id).cloned()
}

#[cfg(target_arch = "wasm32")]
pub(crate) use index::{advance, find, invalidate, request, reset};

#[cfg(any(target_arch = "wasm32", test))]
#[cfg_attr(test, allow(dead_code))]
mod index {
    use super::*;
    use std::sync::{Arc, Mutex};

    const CRAFTING: &str = "minecraft:crafting";

    // The public SDK returns the whole table. Keep that single shared snapshot
    // and index offsets into it, without a raw Wasm import or a second decode.
    struct Index {
        recipes: Arc<[Recipe]>,
        offset: usize,
        entries: std::collections::HashMap<String, usize>,
    }

    impl Index {
        fn new(recipes: Arc<[Recipe]>) -> Self {
            Self { recipes, offset: 0, entries: Default::default() }
        }

        fn step(&mut self, mut has_time: impl FnMut() -> bool) {
            for n in 0..128 {
                let Some(recipe) = self.recipes.get(self.offset) else { break };
                if n > 0 && n % 32 == 0 && !has_time() { break; }
                self.entries.entry(recipe.id.clone()).or_insert(self.offset);
                self.offset += 1;
            }
        }

        fn get(&self, id: &str) -> Option<Recipe> {
            self.recipes.get(*self.entries.get(id)?).cloned()
        }
    }

    struct State {
        requested: bool,
        dirty: bool,
        deferred: u8,
        index: Option<Index>,
    }

    const EMPTY: State = State { requested: false, dirty: true, deferred: 0, index: None };
    static STATE: Mutex<State> = Mutex::new(EMPTY);

    pub(crate) fn reset() { *STATE.lock().unwrap() = EMPTY; }
    pub(crate) fn invalidate() {
        let mut state = STATE.lock().unwrap();
        state.dirty = true;
        state.index = None;
        state.deferred = 0;
    }
    pub(crate) fn request() { STATE.lock().unwrap().requested = true; }

    pub(crate) fn advance(host: &dyn mod_api::ServerHost) {
        let mut state = STATE.lock().unwrap();
        // The host serializes the entire list in one synchronous call. Never
        // start that work just because a world loaded or a player joined.
        if !state.requested { return; }
        if state.dirty {
            // Give a busy server a few ticks to catch up without starving transfers.
            if state.deferred < 12 && !host.server_has_time() {
                state.deferred += 1;
                return;
            }
            state.deferred = 0;
            let new = Index::new(host.recipes_of_type(CRAFTING));
            // Invalidation drops stale recipe IDs, even when no terminal is open.
            state.index = Some(new);
            state.dirty = false;
            return;
        }
        if let Some(index) = state.index.as_mut() {
            index.step(|| host.server_has_time());
            if index.offset == index.recipes.len() { state.requested = false; }
        }
    }

    pub(crate) fn find(host: &dyn Host, kind: &str, id: &str) -> Option<Recipe> {
        if kind != CRAFTING {
            return host.recipes_of_type(kind).iter().find(|r| r.id == id).cloned();
        }
        let mut state = STATE.lock().unwrap();
        if state.dirty {
            state.requested = true;
            return None;
        }
        state.index.as_ref()?.get(id)
    }

    #[test]
    fn batches_obey_tick_limits_and_preserve_first_match() {
        let mut rows: Vec<_> = (0..180).map(|i|
            Recipe::new(format!("test:r{i}"), CRAFTING, Default::default())).collect();
        rows[179].id = rows[0].id.clone();
        rows[179].group = "duplicate".into();
        let mut index = Index::new(rows.into());
        index.step(|| false);
        assert_eq!(index.offset, 32);
        assert!(index.get("test:r31").is_some());
        assert!(index.get("test:r32").is_none());
        index.step(|| true);
        assert_eq!(index.offset, 160);
        index.step(|| true);
        assert_eq!(index.offset, 180);
        assert!(index.get("test:r0").unwrap().group.is_empty());
        assert!(index.get("test:r178").is_some());
        assert!(index.get("test:r179").is_none());
    }
}
