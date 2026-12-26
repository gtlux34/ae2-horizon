use mod_api::*;
use std::sync::atomic::{AtomicUsize, Ordering};
const GUIDE: &str = "ae2:guide";
const CHESTS: [&str; 2] = ["ae2:sky_stone_chest", "ae2:smooth_sky_stone_chest"];
static PAGE: AtomicUsize = AtomicUsize::new(0);
const CHAPTERS: [&str; 25] = [
    "energy_cell",
    "drive",
    "crafting_terminal",
    "cell_workbench",
    "pattern_provider",
    "import_bus",
    "color_applicator",
    "matter_cannon",
    "name_press",
    "memory_card",
    "certus_quartz_crystal",
    "charger",
    "fluix_glass_cable",
    "crafting_unit",
    "pattern_access_terminal",
    "me_p2p_tunnel",
    "spatial_anchor",
    "tiny_tnt",
    "wireless_terminal",
    "quantum_link",
    "pattern_provider",
    "pattern_access_terminal",
    "annihilation_plane",
    "storage_bus",
    "spatial_pylon",

];
static SEARCH: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static OFFSET: AtomicUsize = AtomicUsize::new(0);
fn matches(h: &dyn ClientHost) -> Vec<usize> {
    let q = SEARCH.lock().unwrap().trim().to_lowercase();
    (0..CHAPTERS.len())
        .filter(|&i| {
            q.is_empty()
                || CHAPTERS[i].contains(&q)
                || label(h, i, "title").to_lowercase().contains(&q)
                || label(h, i, "body").to_lowercase().contains(&q)
        })
        .collect()
}
fn navigate(h: &dyn ClientHost, delta: isize) {
    let list = matches(h);
    let index = list
        .iter()
        .position(|i| *i == PAGE.load(Ordering::Relaxed))
        .unwrap_or(0);
    let target = index
        .saturating_add_signed(delta)
        .min(list.len().saturating_sub(1));
    OFFSET.store(target / 10 * 10, Ordering::Relaxed);
    if let Some(&next) = list.get(target) {
        PAGE.store(next, Ordering::Relaxed);
    }
}
pub fn key(h: &dyn ClientHost, e: &ScreenKeyPressedPreEvent<'_>) -> Option<Flow> {
    if e.screen.menu != Some(GUIDE) {
        return None;
    }
    match e.key {
        "key.keyboard.escape" if SEARCH.lock().unwrap().is_empty() => return Some(Flow::Continue),
        "key.keyboard.escape" => {
            SEARCH.lock().unwrap().clear();
            navigate(h, 0);
        }
        "key.keyboard.backspace" => {
            SEARCH.lock().unwrap().pop();
            navigate(h, 0);
        }
        "key.keyboard.up" | "key.keyboard.left" => navigate(h, -1),
        "key.keyboard.down" | "key.keyboard.right" => navigate(h, 1),
        "key.keyboard.page.up" => navigate(h, -10),
        "key.keyboard.page.down" => navigate(h, 10),
        _ => {}
    }
    Some(Flow::Cancel)
}
pub fn typed(h: &dyn ClientHost, e: &ScreenCharTypedPreEvent<'_>) -> bool {
    if e.screen.menu != Some(GUIDE) {
        return false;
    }
    {
        let mut q = SEARCH.lock().unwrap();
        if q.chars().count() < 24 && !e.c.is_control() {
            q.push(e.c);
        }
    }
    navigate(h, 0);
    true
}

pub fn register(r: &mut dyn Registrar) {
    let key = r.item_key(GUIDE);
    r.item_part(key, Manual);
    r.menu_part(GUIDE, Manual);
    for id in CHESTS {
        let block = r.block_key(id);
        let entity = r.block_entity_type(id).blocks(&[id]).build();
        r.block_entity_part(&entity, Chest)
            .expect("sky stone chest");
        r.block_part(block, Placement);
        r.menu_part(id, Chest);
        r.block_container(
            &block,
            ModContainer {
                slots: 36,
                inputs: (0..36).collect(),
                outputs: (0..36).collect(),
                faces: std::array::from_fn(|_| (0..36).collect()),
                menu: Some(id.into()),
                ..Default::default()
            },
        );
    }
}
pub const LIDS:[&str;2]=["ae2:block/sky_stone_chest_lid","ae2:block/smooth_sky_stone_chest_lid"];
const OPEN:&str="ae2_open";
struct Chest;
struct Placement;
#[mod_api::horizon_part]
impl BlockPart for Placement {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        e: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        let (dir, _) =
            crate::placement::drive_orientation(crate::placement::angles(e.context.source).0, 0.);
        let side = crate::placement::face_name(dir);
        Some(Some(level.state_with_property(e.state, "facing", side)?))
    }
}
#[mod_api::horizon_part]
impl MenuPart for Chest {}
#[mod_api::horizon_part]
impl BlockPart for Chest {}
#[mod_api::horizon_part]
impl BlockEntityPart for Chest {
    fn block_entity_ticks(&self,_:&dyn Host,e:&mut BlockEntityTicksEvent<'_>){e.ticks=true;}
    fn block_entity_tick(&self,h:&mut dyn ServerHost,e:&mut BlockEntityTickEvent<'_>){
        *e.reply=BlockEntityTickReply::Unchanged;
        let Some(level)=h.level(h.dimension()) else{return;};
        let Some(be)=h.block_entity(level,e.pos) else{return;};
        let open=be.viewers(h).is_some_and(|v|!v.is_empty());
        let before=crate::devices::int(&e.entity.nbt,OPEN).clamp(0,10);
        let next=(before+if open{1}else{-1}).clamp(0,10);
        if next==before{return;}
        e.entity.nbt.insert(OPEN.into(),Tag::Int(next));
        e.entity.nbt.insert("ae2_prior".into(),Tag::Int(before));
        *e.reply=BlockEntityTickReply::Changed;
        h.block_entity_sync(e.pos);
    }
    fn block_entity_update_tag(&self,e:&mut BlockEntityUpdateTagEvent<'_>)->Option<Compound>{
        Some([OPEN,"ae2_prior"].map(|key|(key.into(),Tag::Int(crate::devices::int(&e.entity.nbt,key)))).into())
    }
    fn block_entity_submit(&self,h:&dyn ClientHost,e:&mut BlockEntitySubmitEvent<'_>){
        let id=LIDS[usize::from(e.block==CHESTS[1])];
        let Some(model)=Identifier::parse(id).ok().and_then(|id|h.render_assets().model(&id).ok()) else{return;};
        let n=crate::devices::int(&e.entity.nbt,OPEN).clamp(0,10) as f32;
        let old=crate::devices::int(&e.entity.nbt,"ae2_prior").clamp(0,10) as f32;
        let phase=if n==0.||n==10.{n}else{old+(n-old)*e.draw.partial()};
        let angle=90.*(1.-(1.-phase*0.1).powi(3));
        e.draw.push();
        crate::machine_visuals::orient(h,e);
        e.draw.rotate_about([1.,0.,0.],angle,[0.5,10./16.,15./16.]);
        let _=e.draw.model(model,0xffffffff);
        e.draw.pop();
        if n==0.||n==10.{e.draw.keep();}
    }
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 176.,
            height: 186.,
            inventory_x: 8.,
            inventory_y: 104.,
            own_background: true,
            slots: (0..36)
                .map(|n| {
                    crate::screen_slot([8. + 18. * (n % 9) as f32, 18. + 18. * (n / 9) as f32])
                })
                .collect(),
            ..Screen::default()
        })
    }
    fn screen_draw(&self, _: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        let [x, y] = e.origin;
        crate::terminal_ui::window(e.draw,[x,y,176.,186.]);
        for row in [18.,36.,54.,72.,104.,122.,140.,162.] {
            for n in 0..9 {crate::terminal_ui::socket(e.draw,x+8.+n as f32*18.,y+row,false);}
        }
    }
}
struct Manual;
#[mod_api::horizon_part]
impl ItemPart for Manual {
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        if let HostSide::Server(host) = side {
            let key = host
                .menu_keys()
                .into_iter()
                .find(|&k| k.id(host) == GUIDE)?;
            host.player(e.player)?
                .open_mod_menu(
                    host,
                    key,
                    Text::literal("Applied Energistics 2"),
                    Vec::new(),
                    None,
                    MenuReplace::CloseFirst,
                )
                .ok()??;
        }
        Some(InteractionResult::Consume)
    }
}
#[mod_api::horizon_part]
impl MenuPart for Manual {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 304.,
            height: 210.,
            inventory_y: 2048.,
            slots: vec![crate::screen_slot([0., 2048.])],
            own_labels: true,
            own_background: true,
            ..Screen::default()
        })
    }
}
fn label(h: &dyn ClientHost, i: usize, suffix: &str) -> String {
    h.translate(&format!("gui.ae2.horizon.book.{i}.{suffix}"))
        .unwrap_or_default()
}
pub fn draw(h: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    if s.menu != Some(GUIDE) {
        return;
    }
    let [x, y, _, _] = s.rect;
    let index = PAGE.load(Ordering::Relaxed);
    d.fill([x, y, 304., 210.], 0xff191929);
    d.fill([x + 2., y + 2., 300., 206.], 0xff332e48);
    d.fill([x + 106., y + 24., 196., 184.], 0xfff4f1e7);
    d.text("Applied Energistics 2", [x + 8., y + 8.], 0xffe2d5ff, true);
    let query = SEARCH.lock().unwrap().clone();
    let prompt = if query.is_empty() {
        label(h, 0, "search")
    } else {
        query
    };
    d.fill([x + 136., y + 4., 123., 16.], 0xff191929);
    d.text(
        &prompt.chars().take(19).collect::<String>(),
        [x + 140., y + 8.],
        0xffb7eaff,
        false,
    );
    let results = matches(h);
    d.text(
        &format!("{}/{}", index + 1, CHAPTERS.len()),
        [x + 265., y + 8.],
        0xffb7eaff,
        false,
    );
    if results.is_empty() {
        d.text(&label(h, 0, "none"), [x + 114., y + 34.], 0xff533881, false);
        return;
    }
    for (row, &i) in results
        .iter()
        .skip(OFFSET.load(Ordering::Relaxed))
        .take(10)
        .enumerate()
    {
        let id = CHAPTERS[i];
        let top = y + 25. + row as f32 * 18.;
        if index == i {
            d.fill([x + 3., top, 103., 18.], 0xff64538f);
        }
        if let Some(item) = crate::storage::item_stack(h, &format!("ae2:{id}"), 1) {
            d.item(item.item(), [x + 5., top + 1.], 16.);
        }
        d.text(
            &label(h, i, "title"),
            [x + 24., top + 5.],
            0xffffffff,
            false,
        );
    }
    d.text(
        &label(h, index, "title"),
        [x + 114., y + 34.],
        0xff533881,
        false,
    );
    d.fill([x + 114., y + 47., 178., 1.], 0xffb9aaca);
    let mut top = y + 55.;
    let mut line = String::new();
    for word in label(h, index, "body").split_whitespace() {
        if !line.is_empty() && d.text_width(&format!("{line} {word}")) > 178. {
            d.text(&line, [x + 114., top], 0xff292333, false);
            top += 11.;
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    d.text(&line, [x + 114., top], 0xff292333, false);
    d.text("< PgUp", [x + 115., y + 193.], 0xff533881, false);
    d.text("PgDn >", [x + 248., y + 193.], 0xff533881, false);
}
pub fn press(h: &dyn ClientHost, e: &ScreenMouseButtonPressedPreEvent<'_>) -> bool {
    if e.screen.menu != Some(GUIDE) || e.button != 0 {
        return false;
    }
    let [x, y, _, _] = e.screen.rect;
    let [mx, my] = e.screen.mouse;
    if (3.0..106.).contains(&(mx - x)) && (25.0..205.).contains(&(my - y)) {
        let row = ((my - y - 25.) / 18.) as usize;
        if let Some(&i) = matches(h).get(OFFSET.load(Ordering::Relaxed) + row) {
            PAGE.store(i, Ordering::Relaxed);
        }
    } else if (188.0..207.).contains(&(my - y)) {
        if mx - x > 238. {
            navigate(h, 10);
        } else if mx - x < 170. {
            navigate(h, -10);
        }
    }
    true
}
