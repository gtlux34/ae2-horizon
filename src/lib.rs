#![allow(dead_code)]

mod cables;
mod compass;
mod core;
mod crystal_processing;
mod inscriber;
mod machine_visuals;
mod meteorite;
mod placement;
mod power;
mod quartz;
mod storage;
mod terminal;
mod terminal_ui;
mod terminal_view;

#[cfg(test)]
mod crafting;
#[cfg(test)]
mod execution;
mod grid;

use crate::core::{CellType, StorageTier};
use mod_api::*;

const DRIVE: &str = "ae2:drive";
const DRIVE_SLOTS: usize = 10;

#[derive(Default)]
struct Mod {
    terminals: std::sync::Arc<terminal::Terminals>,
    terminal_ui: std::sync::Arc<terminal_ui::TerminalUi>,
    compass: compass::Compass,
    power: std::sync::Arc<power::Power>,
    water: crystal_processing::WaterReactions,
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register_item_models(&self, _: &RegistrationContext, event: &mut RegisterItemModelsEvent<'_>) {
        event.models.push(compass::NEEDLE_MODEL.to_owned());
    }

    fn item_model_update(&self, _: &dyn ClientHost, event: &mut ItemModelUpdateEvent<'_>) {
        compass::draw_needle(event);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.models.push(crystal_processing::CRANK_HANDLE.to_owned());
    }

    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        meteorite::register(registrar);
        quartz::register(registrar);
        self.power.register(registrar);
        crystal_processing::register(registrar);
        inscriber::register(registrar);
        let cells = StorageTier::ALL.map(|tier| {
            registrar.item_key(&CellType::item_cell(tier).item_id(tier))
        });
        let drive = registrar.block_key(DRIVE);
        registrar.block_part(drive, DrivePlacement);
        let entity = registrar.block_entity_type(DRIVE).blocks(&[DRIVE]).build();
        registrar
            .block_entity_part(&entity, Drive { cells })
            .expect("register ME Drive block entity part");
        registrar.menu_part(DRIVE, Drive { cells });

        let slots: Vec<_> = (0..DRIVE_SLOTS).collect();
        registrar.block_container(
            &drive,
            ModContainer {
                slots: DRIVE_SLOTS,
                faces: std::array::from_fn(|_| slots.clone()),
                inputs: slots.clone(),
                outputs: slots,
                menu: Some(DRIVE.to_owned()),
            },
        );
        let terminal = registrar.block_key(terminal::BLOCK);
        registrar.block_part(terminal, terminal::TerminalBlock(self.terminals.clone(), self.power.clone()));
        terminal_view::register(registrar, self.terminals.clone(), self.terminal_ui.clone());
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        self.terminal_ui.tick(host);
    }

    fn client_resources_reloaded(&self, _: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        self.terminal_ui.reload();
    }

    fn screen_closing(&self, _: &dyn ClientHost, _: &mut ScreenClosingEvent<'_>) {
        self.terminal_ui.close();
    }

    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        self.terminal_ui.background(host, event.draw, event.screen);
    }

    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        self.terminal_ui.foreground(host, event.draw, event.screen);
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        self.terminal_ui.press(host, event)
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        self.terminal_ui.release(host, event)
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        self.terminal_ui.drag(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        self.terminal_ui.wheel(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        self.terminal_ui.key(host, event)
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        self.terminal_ui.typed(host, event)
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        self.terminals.click(host, &self.power, event);
    }

    fn menu_closed(&self, _: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        self.terminals.close(event.uuid, event.window);
    }

    fn chunk_load(&self, _: &mut dyn ServerHost, event: &mut ChunkLoadEvent<'_>) {
        self.compass.chunk_loaded(event);
    }

    fn block_changed(&self, level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        self.compass.block_changed(level, event);
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        power::retain_charge(level, event);
        Flow::Continue
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut LevelTickPostEvent) {
        if let HostSide::Server(host) = host {
            self.compass.update_index(host, event.level);
            self.power.tick(host, event.level);
            self.water.finish_tick(host, event.level);
            self.terminals.refresh(host, &self.power, event.level);
        }
    }

    fn entity_tick_listened(&self, _: &mut dyn ServerHost, event: &mut EntityTickListenedEvent) {
        event.listened = true;
    }

    fn entity_tick_post(&self, host: &mut dyn ServerHost, event: &mut EntityTickPostEvent<'_>) {
        if event.kind == "minecraft:item" {
            self.water.observe(host, event.entity);
        }
    }

    fn player_tick_post(&self, host: HostSide<'_>, event: &mut PlayerTickPostEvent) {
        if let HostSide::Server(host) = host {
            self.compass.update_item(host, event.player);
        }
    }

    fn server_stopping(&self, _: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        self.compass.reset();
        self.power.reset();
        self.water.reset();
    }
}

struct Drive {
    cells: [ItemKey; 5],
}

struct DrivePlacement;

#[mod_api::horizon_part]
impl BlockPart for DrivePlacement {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let (facing, spin) = placement::drive_orientation(event.context.yaw, event.context.pitch);
        let state = level.state_with_property(event.state, "facing", placement::face_name(facing))?;
        Some(Some(level.state_with_property(state, "spin", spin)?))
    }

}

#[mod_api::horizon_part]
impl BlockPart for Drive {
    fn contents_changed(&self, host: &mut dyn ServerHost, event: &mut ContentsChangedEvent) {
        host.block_entity_sync([event.pos.x, event.pos.y, event.pos.z]);
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for Drive {
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(self.cells.contains(&event.stack.item()))
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let bays = (0..DRIVE_SLOTS).map(|slot| {
            let Some(stack) = event.entity.items.get(slot).and_then(Option::as_ref) else { return 0 };
            let Some(tier) = self.cells.iter().position(|key| *key == stack.item()) else { return 0 };
            let color = storage::cell_status(stack, StorageTier::ALL[tier]).state_color();
            ((tier as i32 + 1) << 24) | color as i32
        }).collect();
        Some([("ae2:bays".into(), Tag::IntArray(bays))].into())
    }

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        machine_visuals::drive(host, event);
    }

    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.0,
            height: 201.0,
            slots: (0..DRIVE_SLOTS)
                .map(|slot| {
                    let column = (slot % 2) as f32;
                    let row = (slot / 2) as f32;
                    Some([71.0 + column * 18.0, 14.0 + row * 18.0])
                })
                .collect(),
            inventory_x: 8.0,
            inventory_y: 117.0,
            own_background: true,
            ..Screen::default()
        })
    }

    fn screen_draw(&self, _: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [x, y] = event.origin;
        event.draw.sprite("ae2:gui/drive", [0.0, 0.0, 176.0, 201.0], [x, y, 176.0, 201.0], None);
    }
}

#[mod_api::horizon_part]
impl MenuPart for Drive {
    fn menu_slot_rules(&self, _: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main {
            event.may_place &= self.cells.contains(&event.stack.item());
            event.max_stack = event.max_stack.min(1);
        }
    }
}
