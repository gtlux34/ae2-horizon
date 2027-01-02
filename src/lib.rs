#![allow(dead_code)]

pub mod api;
mod transfer_index;
mod capabilities;
mod devices;
mod wireless;

// PlayerHand is an infinite source in creative. Settings and disassembly
// must replace the exact selected stack in both game modes.
fn selected_place(host: &dyn ServerHost, player: u128) -> Option<ItemPlace> {
    let slot = host.player(player)?.selected_slot(host)? as i32;
    Some(ItemPlace::PlayerSlot { player, slot })
}

/// The 26.4.1 SDK separates slot positions from optional menu icons.
fn screen_slot(position: [f32;2]) -> Option<[f32;2]> { Some(position) }
mod cables;
mod knife;
mod item_visuals;
mod facade;
mod autocrafting;
mod buses;
mod compass;
mod core;
mod crafting_terminal;
mod crystal_processing;
mod inscriber;
mod interface;
mod numeric_ui;
mod fluid_tank;
mod machine_visuals;
mod meteorite;
mod network_status;
mod placement;
mod portable;
mod p2p;
mod memory;
mod parts;
mod pattern_terminal;
mod pattern_access;
mod patterns;
mod power;
mod provider;
mod quartz;
mod quartz_glass;
mod smart_cables;
mod storage;
mod cell_recipes;
mod view_cell;
mod terminal;
mod terminal_transfer;
mod terminal_ui;
mod terminal_view;
mod upgrades;
mod workbench;
mod condenser;
mod quantum;
mod fixtures;
mod tools;
mod spatial;
mod guide;
mod ammo;
mod tiny_tnt;

mod crafting;
#[cfg(test)]
mod execution;
mod grid;

use crate::core::{CellType, StorageTier};
use mod_api::*;

const DRIVE: &str = "ae2:drive";
const DRIVE_SLOTS: usize = 10;

fn swing_hand(host: &mut dyn ServerHost, player: u128, hand: Hand, send_to_self: bool) {
    if let Some(living) = host.player(player).and_then(|player| host.living(player.entity())) {
        living.swing(host, hand, send_to_self);
    }
}

pub(crate) fn swing_and_consume(host: &mut dyn ServerHost, player: u128, hand: Hand) -> InteractionResult {
    // Horizon relays a server-side swing started during a use to the acting
    // client. Sending a second packet explicitly restarts that animation.
    swing_hand(host, player, hand, false);
    InteractionResult::Consume
}

#[derive(Default)]
struct Mod {
    terminals: std::sync::Arc<terminal::Terminals>,
    buses: std::sync::Arc<buses::Buses>,
    bus_items: std::sync::OnceLock<[ItemKey; buses::Kind::COUNT]>,
    facade_item: std::sync::OnceLock<ItemKey>,
    cable_items: std::sync::OnceLock<std::collections::HashMap<String, ItemKey>>,
    terminal_ui: std::sync::Arc<terminal_ui::TerminalUi>,
    network_status: std::sync::Arc<network_status::NetworkStatus>,
    toolbox: upgrades::Toolbox,
    workbenches: std::sync::Arc<workbench::Workbenches>,
    interfaces: std::sync::Arc<interface::Interfaces>,
    numbers: std::sync::Arc<numeric_ui::Numbers>,
    pattern_terminals: std::sync::Arc<pattern_terminal::PatternTerminals>,
    pattern_access: std::sync::Arc<pattern_access::Access>,
    compass: compass::Compass,
    power: std::sync::Arc<power::Power>,
    water: crystal_processing::WaterReactions,
    glass: quartz_glass::QuartzGlass,
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register_item_models(&self, _: &RegistrationContext, event: &mut RegisterItemModelsEvent<'_>) {
        event.models.extend(item_visuals::MODELS.map(str::to_owned));
        event.models.push(compass::NEEDLE_MODEL.to_owned());
    }

    fn item_model_update(&self, _: &dyn ClientHost, event: &mut ItemModelUpdateEvent<'_>) {
        compass::draw_needle(event);item_visuals::model(event);
    }

    fn register_item_tint_sources(&self, _: &RegistrationContext, event: &mut RegisterItemTintSourcesEvent<'_>) {
        event.sources.extend(item_visuals::TINTS.map(str::to_owned));
        event.sources.push(portable::CELL_STATE_TINT.to_owned());
        event.sources.push(portable::COLOR_TINT.to_owned());
    }

    fn item_tint_source(&self, host: &dyn ClientHost, event: &mut ItemTintSourceEvent<'_>) {
        portable::tint(host, event);item_visuals::tint(event);
    }

    fn standalone_models(&self, _: &RegistrationContext, event: &mut StandaloneModelsEvent<'_>) {
        event.models.push(crystal_processing::CRANK_HANDLE.to_owned());
        event.models.push(machine_visuals::DRIVE_LED.to_owned());
        event.models.extend(guide::LIDS.map(str::to_owned));
        cables::models(event.models);
        smart_cables::models(event.models);
    }

    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        meteorite::register(registrar);
        quartz::register(registrar);
        self.glass.register(registrar);
        self.power.register(registrar);
        let _ = self.bus_items.set(self.buses.register(registrar));
        let _=self.facade_item.set(facade::register(registrar));
        let _ = self.cable_items.set(cables::register(registrar,self.interfaces.clone(),self.power.clone()));
        smart_cables::register(registrar, self.power.clone());
        crystal_processing::register(registrar);
        inscriber::register(registrar);
        let cells: [ItemKey; 21] = std::array::from_fn(|index| {
            if index == 20 { return registrar.item_key(storage::CREATIVE); }
            if index >= 10 {
                let id = portable::ids().nth(index - 10).expect("portable storage tier");
                return registrar.item_key(&id);
            }
            let tier=StorageTier::ALL[index%5];
            let kind=if index<5 {CellType::item_cell(tier)} else {CellType::fluid_cell(tier)};
            let id = kind.item_id(tier);
            let key = registrar.item_key(&id);
            if index < 5 { storage::register_item_view(registrar, &id, key, kind); }
            registrar.item_part(key,devices::CellInfo); key
        });
        devices::register(registrar,cells);
        view_cell::register(registrar);
        wireless::register(registrar,self.terminals.clone(),self.power.clone());
        portable::register(registrar,self.terminals.clone(),self.power.clone());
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
        registrar.block_part(terminal, terminal::TerminalBlock(self.terminals.clone(), self.power.clone(), false));
        crafting_terminal::register(registrar, self.terminals.clone(), self.power.clone());
        terminal_view::register(registrar, self.terminals.clone(), self.pattern_terminals.clone(), self.terminal_ui.clone());
        self.network_status.register(registrar);
        self.toolbox.register(registrar);
        self.workbenches.register(registrar);
        self.interfaces.register(registrar);
        api::register_grid_status(registrar);
        fluid_tank::register(registrar);
        self.numbers.register(registrar);
        autocrafting::register(registrar);
        self.pattern_terminals.register(registrar);
        self.pattern_access.register(registrar);
        p2p::register(registrar);
        parts::register(registrar);
        condenser::register(registrar);
        quantum::register(registrar);
        fixtures::register(registrar);
        tools::register(registrar);
        spatial::register(registrar);
        guide::register(registrar);knife::register(registrar);
        cell_recipes::register(registrar);
        ammo::register(registrar);
        tiny_tnt::register(registrar);
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        cables::flush_geometry(host);
        self.terminal_ui.tick(host);
        terminal_view::tick_item_icons(host);
        self.toolbox.client_tick(host);
    }

    fn client_connection_init(&self, _: &mut dyn ClientHost, _: &mut ClientConnectionInitEvent) {
        self.terminal_ui.close();
        self.terminal_ui.reload();
        terminal_view::reset_item_icons();
        cables::reset_geometry();
    }

    fn client_player_logging_out(&self, _: &mut dyn ClientHost, _: &mut ClientPlayerLoggingOutEvent) {
        self.terminal_ui.close();
        self.terminal_ui.reload();
        terminal_view::reset_item_icons();
        cables::reset_geometry();
    }

    fn block_animate_tick(&self, host: &mut dyn ClientHost, event: &mut BlockAnimateTickEvent<'_>) {
        self.glass.animate(host, event);
    }

    fn register_particle_providers(&self, _: &RegistrationContext, event: &mut RegisterParticleProvidersEvent<'_>) {
        event.providers.register(quartz_glass::PARTICLE.to_owned(), std::sync::Arc::new(quartz_glass::Spark));
    }

    fn register_particle_groups(&self, _: &RegistrationContext, event: &mut RegisterParticleGroupsEvent<'_>) {
        event.groups.push(ParticleGroup {
            id: quartz_glass::PARTICLE.to_owned(), blend: ParticleBlend::Opaque,
            particles: vec![quartz_glass::PARTICLE.to_owned()],
        });
    }

    fn client_resources_reloaded(&self, _: &mut dyn ClientHost, _: &mut ClientResourcesReloadedEvent) {
        self.terminal_ui.reload();
        terminal_view::reset_item_icons();
        cables::reset_geometry();
    }

    fn slot_highlight_draw(&self, host: &dyn ClientHost, event: &mut SlotHighlightDrawEvent<'_>) -> Flow {
        if event.cancelled || !event.menu.starts_with("ae2:") || event.slot < 0 {
            return Flow::Continue;
        }
        if event.menu == workbench::BLOCK && workbench::inactive_slot(host,event.slot as usize) {
            return Flow::Cancel;
        }
        // A bright frame leaves quantities and the item's charge bar legible.
        let [left,top,right,bottom] = event.bounds.map(|n|n as f32);
        let (w,h) = (right-left,bottom-top);
        if w<=0. || h<=0. {return Flow::Continue;}
        if event.front {
            let tint = 0xffdaffff; // AESlotWidget foreground
            for rect in [[left-1.,top-1.,w+2.,1.],[left-1.,bottom,w+2.,1.],
                         [left-1.,top,1.,h],[right,top,1.,h]] {
                event.draw.fill(rect,tint);
            }
        } else {
            event.draw.fill([left,top,w,h],0x669cd3ff);
        }
        Flow::Cancel
    }

    fn compute_hand_fov(&self, host:&dyn ClientHost, event:&mut ComputeHandFovEvent) {
        // Only the first-person model of the two large tools changes. Preserve
        // other mods' wider hand projections and the world's FOV.
        if host.local_equipment(EquipmentSlot::MainHand).is_some_and(|s|
            matches!(s.item().id(host).as_str(),ammo::CANNON | ammo::PAINTER)) {
            event.degrees=event.degrees.max(78.);
        }
    }

    fn screen_closing(&self, _: &dyn ClientHost, event: &mut ScreenClosingEvent<'_>) {
        self.terminal_ui.close();
        self.numbers.close();knife::clear();
        if event.screen.menu == Some(network_status::MENU) { self.network_status.screen_closed(); }
        if event.screen.menu == Some(pattern_access::BLOCK) { self.pattern_access.screen_closed(); }
    }

    fn screen_render_pre(&self, host: &dyn ClientHost, event: &mut ScreenRenderPreEvent<'_>) -> Flow {
        if self.numbers.render(host,event)==Flow::Cancel{return Flow::Cancel;}
        self.terminal_ui.modal(host, event.draw, event.screen)
    }

    fn screen_render_background(&self, host: &dyn ClientHost, event: &mut ScreenRenderBackgroundEvent<'_>) {
        terminal_ui::load_theme(host);
        devices::background(host,event.draw,event.screen);knife::draw(host,event.draw,event.screen);
        self.terminal_ui.background(host, event.draw, event.screen);
        buses::background(host, event.draw, event.screen);
        guide::draw(host,event.draw,event.screen);
        spatial::panel::draw(host,event.draw,event.screen);
        self.network_status.background(event.draw, event.screen);
        self.toolbox.draw(host, event.draw, event.screen);
        workbench::background(host, event.draw, event.screen);
        interface::background(host, event.draw, event.screen);
        self.pattern_access.background(host, event.draw, event.screen);
    }

    fn screen_render_foreground(&self, host: &dyn ClientHost, event: &mut ScreenRenderForegroundEvent<'_>) {
        self.terminal_ui.foreground(host, event.draw, event.screen);
        buses::foreground(host, event.draw, event.screen);
        workbench::foreground(host, event.draw, event.screen);
        condenser::foreground(host, event.draw, event.screen);
        interface::foreground(host, event.draw, event.screen);
        self.toolbox.foreground(host, event.draw, event.screen);
        self.network_status.foreground(host, event.draw, event.screen);
    }

    fn render_tooltip_pre(&self, _: &dyn ClientHost, _: &mut RenderTooltipPreEvent<'_>) -> Flow {
        if self.numbers.active() || self.terminal_ui.amount_open() { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_mouse_button_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonPressedPreEvent<'_>) -> Flow {
        if guide::press(host,event){return Flow::Cancel;}
        if event.screen.menu == Some(network_status::MENU) { return self.network_status.press(event); }
        if event.screen.menu == Some(pattern_access::BLOCK) { return self.pattern_access.press(host,event); }
        if self.numbers.press(host,event)==Flow::Cancel{return Flow::Cancel;}
        if self.terminal_ui.amount_open() {return self.terminal_ui.press(host,event);}
        if self.toolbox.press(host, event) == Flow::Cancel { return Flow::Cancel; }
        self.terminal_ui.press(host, event)
    }

    fn screen_exclusion_areas(&self, host: &dyn ClientHost, event: &mut ScreenExclusionAreasEvent<'_>) {
        self.toolbox.exclusion(host, event);
    }

    fn screen_mouse_button_released_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseButtonReleasedPreEvent<'_>) -> Flow {
        if event.screen.menu == Some(network_status::MENU) { return self.network_status.release(event); }
        if self.numbers.active(){return Flow::Cancel;}
        if self.toolbox.release(event) == Flow::Cancel { return Flow::Cancel; }
        self.terminal_ui.release(host, event)
    }

    fn screen_mouse_dragged_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseDraggedPreEvent<'_>) -> Flow {
        if event.screen.menu == Some(network_status::MENU) { return self.network_status.drag(event); }
        if self.numbers.active(){return Flow::Cancel;}
        self.terminal_ui.drag(host, event)
    }

    fn screen_mouse_scrolled_pre(&self, host: &dyn ClientHost, event: &mut ScreenMouseScrolledPreEvent<'_>) -> Flow {
        if event.screen.menu == Some(network_status::MENU) { return self.network_status.wheel(event); }
        if event.screen.menu == Some(pattern_access::BLOCK) { return self.pattern_access.wheel(host,event); }
        if self.numbers.active(){return Flow::Cancel;}
        self.terminal_ui.wheel(host, event)
    }

    fn screen_key_pressed_pre(&self, host: &dyn ClientHost, event: &mut ScreenKeyPressedPreEvent<'_>) -> Flow {
        if event.screen.menu==Some(knife::MENU){return knife::key(host,event.key);}
        if let Some(flow)=guide::key(host,event){return flow;}
        if event.screen.menu == Some(pattern_access::BLOCK) { return self.pattern_access.key(host,event); }
        if self.numbers.key(host,event)==Flow::Cancel{return Flow::Cancel;}
        self.terminal_ui.key(host, event)
    }

    fn screen_char_typed_pre(&self, host: &dyn ClientHost, event: &mut ScreenCharTypedPreEvent<'_>) -> Flow {
        if event.screen.menu==Some(knife::MENU){knife::typed(host,event.c);return Flow::Cancel;}
        if guide::typed(host,event){return Flow::Cancel;}
        if event.screen.menu == Some(pattern_access::BLOCK) { return self.pattern_access.typed(host,event); }
        if self.numbers.typed(host,event)==Flow::Cancel{return Flow::Cancel;}
        self.terminal_ui.typed(host, event)
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        devices::click(host,event);
        self.terminals.click(host, &self.power, event);
        self.buses.click(host, event);
        self.workbenches.click(host, event);
        self.interfaces.click(host, event);
        self.pattern_terminals.click(host, event);
        self.pattern_access.click(host,event);knife::click(host,event);
    }

    fn player_container_open(&self, host: &mut dyn ServerHost, event: &mut PlayerContainerOpenEvent<'_>) {
        // These machines use Horizon's block-backed menus, which bypass our
        // explicit interaction handlers. Only animate once the menu actually opens.
        let native_machine = matches!(event.menu, devices::CHEST|devices::IO|devices::AP|devices::EMITTER|devices::ENERGY| DRIVE | inscriber::BLOCK | "ae2:vibration_chamber"
            | autocrafting::PROVIDER | autocrafting::ASSEMBLER) || autocrafting::CPU_BLOCKS.contains(&event.menu);
        if native_machine && let Some(pos) = event.pos
            && let Some(level) = host.player(event.player).and_then(|player| player.level(host))
            && storage::block_is(host, level, pos, event.menu)
        {
            // The native block menu is the main-hand empty-hand use branch.
            swing_hand(host, event.player, Hand::Main, true);
        }
    }

    fn menu_closed(&self, _: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        spatial::panel::close(event.uuid,event.window);
        devices::close(event.uuid,event.window);
        self.terminals.close(event.uuid, event.window);
        self.buses.close(event.uuid, event.window);
        self.network_status.close(event.uuid, event.window);
        self.workbenches.close(event.uuid, event.window);
        self.interfaces.close(event.uuid, event.window);
        self.pattern_terminals.close(event.uuid, event.window);
        self.pattern_access.close(event.uuid,event.window);knife::close(event.uuid,event.window);
    }

    fn chunk_load(&self, _: &mut dyn ServerHost, event: &mut ChunkLoadEvent<'_>) {
        self.compass.chunk_loaded(event);
        self.glass.chunk_loaded(event);
    }

    fn block_changed(&self, level: &dyn LevelHost, event: &mut BlockChangedEvent) {
        self.compass.block_changed(level, event);
        self.glass.block_changed(level, event);
    }

    fn block_drops(&self, level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
        power::retain_charge(level, event);
        interface::retain_drop(level,event);
        autocrafting::drop_job(level, event);
        if let (Some(&items),Some(cable_items)) = (self.bus_items.get(),self.cable_items.get()) {
            cables::add_drops(level, event, items,cable_items,self.facade_item.get().copied());
        }
        Flow::Continue
    }

    fn explosion_detonate(&self, host: &mut dyn ServerHost, event: &mut ExplosionDetonateEvent<'_>) {
        quantum::explosion(host, event.entities);
    }

    fn left_click_block(&self, host: &mut dyn ServerHost, event: &mut LeftClickBlockEvent) -> Flow {
        // ConversionMonitorPart.onClicked: a left click takes items instead of digging.
        if parts::left_click(host, event.pos, event.face) { Flow::Cancel } else { Flow::Continue }
    }

    fn use_item_on_block(&self, host: HostSide<'_>, event: &mut UseItemOnBlockEvent<'_>) -> Flow {
        let phase = if event.click.stack.is_some() { UsePhase::ItemBeforeBlock } else { UsePhase::Block };
        if event.phase == UsePhase::ItemBeforeBlock && let HostSide::Client(client) = &host
            && (event.click.stack.is_some_and(|s|matches!(s.item().id(*client).as_str(),ammo::CANNON|ammo::PAINTER)) || memory::predict_interact(*client, event.click) || network_status::predict_interact(*client, event.click)) {
            // The block-use packet is still sent. Consuming prediction prevents
            // the same right click from also opening the tool's air-use menu or clearing a just-written memory card.
            *event.cancellation_result = InteractionResult::Consume;
            return Flow::Cancel;
        }
        if event.phase == phase && let HostSide::Server(host) = host
            && let Some(result) = autocrafting::modify_cpu(host,event.click).or_else(||ammo::interact(host,event.click)).or_else(||memory::interact(host,event.click))
                .or_else(|| self.network_status.interact(&self.power, host, event.click))
                .or_else(|| devices::interact(self,host,event.click))
                .or_else(|| cables::interact(self,host,event.click))
        {
            *event.cancellation_result = result;
            return Flow::Cancel;
        }
        Flow::Continue
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        #[cfg(target_arch = "wasm32")]
        if matches!(event.phase, ServerTickPhase::ServerTickEnd { .. }) {
            spatial::exchange_pending(host);
            transfer_index::advance(host);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = (host, event);
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut LevelTickPostEvent) {
        if let HostSide::Server(host) = host {
            self.glass.tick(host, event.level);
            self.compass.update_index(host, event.level);
            self.power.tick(host, event.level);
            quantum::sweep(host, event.level);
            devices::tick(host,event.level);knife::tick(host);
            spatial::tick(host, event.level);
            spatial::anchor_tick(host, event.level);
            spatial::panel::tick(host,event.level);
            tiny_tnt::fall(host,event.level);
            autocrafting::level_tick(host, event.level);
            self.numbers.tick(host,&self.buses,&self.interfaces,&self.pattern_terminals);
            self.interfaces.tick(host, event.level);
            self.network_status.tick(&self.power, host, event.level);
            self.water.finish_tick(host, event.level);
            self.terminals.refresh(host, &self.power, event.level);
            self.pattern_terminals.refresh(host, event.level);
            self.pattern_access.refresh(host,event.level);
            self.interfaces.refresh(host, event.level);
            api::tick_parts(host,event.level);
            api::sample_services(host,event.level);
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

    fn server_started(&self,host:&mut dyn ServerHost,_:&mut ServerStartedEvent){
        #[cfg(target_arch = "wasm32")]
        transfer_index::invalidate();
        grid::load_channels(host);
        ammo::load_weights(host);
    }

    fn datapack_sync(&self,h:&mut dyn ServerHost,e:&mut DatapackSyncEvent<'_>){
        #[cfg(target_arch = "wasm32")]
        transfer_index::invalidate();
        ammo::load_weights(h);
        for id in ["ae2:matter_cannon","ae2:transform"]{
            if !e.recipe_types.iter().any(|t|t==id){e.recipe_types.push(id.into());}
        }
    }

    fn server_stopping(&self, _: &mut dyn ServerHost, _: &mut ServerStoppingEvent) {
        #[cfg(target_arch = "wasm32")]
        transfer_index::reset();
        self.compass.reset();
        autocrafting::reset_cpu_server();
        self.power.reset();
        p2p::clear_all();
        parts::reset();
        quantum::reset();
        fixtures::reset();
        spatial::reset();
        spatial::panel::reset();
        tiny_tnt::reset();
        api::clear_parts();
        api::clear_services();
        self.network_status.reset();
        self.water.reset();
        self.glass.reset();
    }
}

struct Drive {
    cells: [ItemKey; 21],
}

fn drive_slot(slot: usize) -> [f32; 2] {
    [71.0 + (slot % 2) as f32 * 18.0, 14.0 + (slot / 2) as f32 * 18.0]
}

struct DrivePlacement;

#[mod_api::horizon_part]
impl BlockPart for DrivePlacement {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let (yaw,pitch,_) = placement::angles(event.context.source);
        let (facing, spin) = placement::drive_orientation(yaw,pitch);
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
    fn menu_quick_move_v2(&self, _: &mut dyn ServerHost, e: &mut MenuQuickMoveV2Event<'_>) -> Flow {
        if e.slot < e.container_slots || e.container_slots != DRIVE_SLOTS { return Flow::Continue; }
        let Some(stack) = e.stack.as_ref() else { return Flow::Continue };
        if stack.count() != 1 || !(self.cells.contains(&stack.item()) || api::cell_handler(stack).is_some()) {
            return Flow::Continue;
        }
        let Some(bay) = e.entity.items.iter_mut().take(DRIVE_SLOTS).find(|s| s.is_none()) else {
            return Flow::Continue;
        };
        *bay = e.stack.take();
        Flow::Cancel
    }

    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(self.cells.contains(&event.stack.item()) || api::cell_handler(event.stack).is_some())
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let bays = (0..DRIVE_SLOTS).map(|slot| {
            let Some(stack) = event.entity.items.get(slot).and_then(Option::as_ref) else { return 0 };
            let Some(tier) = self.cells.iter().position(|key| *key == stack.item()) else {
                return api::cell_handler(stack).map_or(0,|c|(1 << 24) | c.indicator(stack).state_color() as i32);
            };
            let size = StorageTier::ALL[tier % 5];
            let kind = match tier / 5 {
                0 => CellType::item_cell(size),
                1 => CellType::fluid_cell(size),
                2 => CellType::portable_item_cell(size),
                _ => CellType::portable_fluid_cell(size),
            };
            let color = if tier == 20 { 0xCC55FF } else { storage::cell_status(stack,kind).state_color() };
            (((tier % 10) as i32 + 1) << 24) | color as i32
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
            slots: (0..DRIVE_SLOTS).map(|slot| crate::screen_slot(drive_slot(slot))).collect(),
            inventory_x: 8.0,
            inventory_y: 117.0,
            own_background: true,
            ..Screen::default()
        })
    }

    fn screen_click(&self,_:&dyn ClientHost,event:&mut ScreenClickEvent<'_>)->Option<i32>{devices::priority_button(event.at)}
    fn menu_button(&self,host:&mut dyn ServerHost,event:&mut MenuButtonEvent<'_>){devices::open_number(host,event,DRIVE);}
    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [x, y] = event.origin;
        event.draw.sprite("ae2:gui/drive", [0.0, 0.0, 176.0, 201.0], [x, y, 176.0, 201.0], crate::terminal_ui::tint());
        devices::draw_priority(event.draw,x,y);
        let menu = host.local_player().and_then(|player| player.container_menu(host));
        for slot in 0..DRIVE_SLOTS {
            if menu.and_then(|menu| menu.slot(host, slot)).flatten().is_none() {
                let [sx, sy] = drive_slot(slot);
                event.draw.sprite("ae2:gui/ae2_states", [240.0, 0.0, 16.0, 16.0], [x + sx, y + sy, 16.0, 16.0], None);
            }
        }
    }
}

#[mod_api::horizon_part]
impl MenuPart for Drive {
    fn menu_slot_rules(&self, _: &dyn Host, event: &mut MenuSlotRulesEvent<'_>) {
        if event.container == MenuContainer::Main {
            event.may_place &= self.cells.contains(&event.stack.item()) || api::cell_handler(event.stack).is_some();
            event.max_stack = event.max_stack.min(1);
        }
    }
}
