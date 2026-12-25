//! Live chunk summary for the local grid. No client-provided coordinates.
use super::*;
use std::sync::Arc;
const UPDATE: &str = "ae2:anchor_view";
const MENU: &str = "ae2:anchor_status";
#[derive(Clone, Default, PayloadCodec)]
struct View {
    x: i32,
    z: i32,
    held: i32,
    wanted: i32,
    cost: i32,
    nodes: i32,
    rows: Vec<i32>,
    dimension: String,
}
static CLIENT: Mutex<Option<View>> = Mutex::new(None);
static OPEN: Mutex<Vec<(u128, i32, LevelRef, Pos)>> = Mutex::new(Vec::new());

struct Panel;
#[mod_api::horizon_part]
impl MenuPart for Panel {
    fn menu_screen(&self, _: &dyn ClientHost, _: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: 260.,
            height: 156.,
            inventory_y: 2048.,
            slots: vec![crate::screen_slot([0., 2048.])],
            own_labels: true,
            own_background: true,
            ..Screen::default()
        })
    }
}
impl IPayloadHandler for Panel {
    fn handle(
        &self,
        bytes: PayloadBytes,
        _: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        if let Ok(v) = decode_payload::<View>(&bytes.0)
            && v.rows.len() == 11
        {
            *CLIENT.lock().unwrap() = Some(v);
        }
        Ok(())
    }
}
pub(super) fn register(r: &mut dyn Registrar) {
    r.menu_part(MENU, Panel);
    r.payload_handlers()
        .registrar("1")
        .optional()
        .play_to_client(PayloadId(UPDATE.into()), Some(Arc::new(Panel)));
}
fn bitmap(x: i32, z: i32, held: &[[i32; 2]]) -> Vec<i32> {
    let mut rows = vec![0; 11];
    for &[a, b] in held {
        let dx = i64::from(a) - i64::from(x) + 5;
        let dz = i64::from(b) - i64::from(z) + 5;
        if (0..11).contains(&dx) && (0..11).contains(&dz) {
            rows[dz as usize] |= 1 << dx;
        }
    }
    rows
}
fn send(h: &mut dyn ServerHost, id: u128, l: LevelRef, pos: Pos, held: &[[i32; 2]]) {
    let x = pos[0].div_euclid(16);
    let z = pos[2].div_euclid(16);
    let net = crate::power::spatial_network(h, l, pos);
    let nodes = net.as_ref().map_or(&[][..], |n| n.nodes.as_slice());
    let wanted = nodes
        .iter()
        .map(|p| [p[0].div_euclid(16), p[2].div_euclid(16)])
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let view = View {
        x,
        z,
        held: held.len() as i32,
        wanted: wanted as i32,
        cost: if net.is_some() {
            anchor_cost(held.len() as u32) as i32
        } else {
            0
        },
        nodes: nodes.len() as i32,
        rows: bitmap(x, z, held),
        dimension: h.dimension().to_string(),
    };
    if let Some(p) = h.player(id)
        && let Ok(raw) = encode_payload(&view, 2048)
    {
        let _ = p.send_payload(h, &PayloadId(UPDATE.into()), PayloadBytes(raw));
    }
}
pub(super) fn open(
    h: &mut dyn ServerHost,
    c: &BlockClick<'_>,
    l: LevelRef,
    held: &[[i32; 2]],
) -> Option<InteractionResult> {
    let key = h.menu_keys().into_iter().find(|&k| k.id(h) == MENU)?;
    let window = h
        .player(c.player)?
        .open_mod_menu(
            h,
            key,
            Text::literal("Spatial Anchor"),
            Vec::new(),
            None,
            MenuReplace::CloseFirst,
        )
        .ok()??;
    OPEN.lock().unwrap().push((c.player, window, l, c.pos));
    send(h, c.player, l, c.pos, held);
    Some(crate::swing_and_consume(h, c.player, c.hand))
}
pub(crate) fn close(id: u128, w: i32) {
    OPEN.lock()
        .unwrap()
        .retain(|&(p, n, _, _)| id != p || w != n);
}
pub(crate) fn reset() {
    OPEN.lock().unwrap().clear();
    *CLIENT.lock().unwrap() = None;
}
pub(crate) fn tick(h: &mut dyn ServerHost, l: LevelRef) {
    if l.game_time(h).is_none_or(|t| t % 20 != 0) {
        return;
    }
    let opened = OPEN.lock().unwrap().clone();
    for (id, w, level, pos) in opened {
        if level != l {
            continue;
        }
        if h.menu(id, w).is_none() {
            close(id, w);
            continue;
        }
        if !crate::terminal::in_reach(h, id, l, pos, ANCHOR) {
            h.close_menu(id);
            close(id, w);
            continue;
        }
        if let Some(d) = h.block_entity(l, pos).and_then(|e| e.data(h)) {
            send(h, id, l, pos, &held_chunks(&d));
        }
    }
}
pub(crate) fn draw(h: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    if s.menu != Some(MENU) {
        return;
    }
    let [x, y, _, _] = s.rect;
    d.fill([x, y, 260., 156.], 0xff211e32);
    d.fill([x + 2., y + 2., 256., 152.], 0xff332e48);
    let Some(v) = CLIENT.lock().unwrap().clone() else {
        return;
    };
    let label = |key: &str| {
        h.translate(&format!("gui.ae2.horizon.panel.{key}"))
            .unwrap_or_default()
    };
    d.text(&label("title"), [x + 10., y + 10.], 0xfff2e9ff, true);
    d.text(
        &v.dimension.chars().take(36).collect::<String>(),
        [x + 10., y + 26.],
        0xffb7eaff,
        false,
    );
    for (i, (key, value)) in [
        ("chunks", format!("{} / {}", v.held, v.wanted)),
        ("energy", format!("{} AE/t", v.cost)),
        ("nodes", v.nodes.to_string()),
        ("center", format!("{}, {}", v.x, v.z)),
    ]
    .into_iter()
    .enumerate()
    {
        let top = y + 44. + i as f32 * 26.;
        d.text(&label(key), [x + 10., top], 0xffc6b3e8, false);
        d.text(&value, [x + 10., top + 11.], 0xffffffff, false);
    }
    for (row, mask) in v.rows.iter().enumerate() {
        for col in 0..11 {
            let color = if row == 5 && col == 5 {
                0xfff3bf68
            } else if mask & (1 << col) != 0 {
                0xff62dbbb
            } else {
                0xff211e32
            };
            d.fill(
                [
                    x + 141. + col as f32 * 10.,
                    y + 39. + row as f32 * 10.,
                    9.,
                    9.,
                ],
                color,
            );
        }
    }
}
#[test]
fn coverage_handles_negative_and_distant_chunks() {
    let b = bitmap(-5, -1, &[[-10, -6], [0, 4], [1, 5], [i32::MIN, 0]]);
    assert_eq!(b[0], 1);
    assert_eq!(b[10], 1024);
    assert_eq!(b.iter().sum::<i32>(), 1025);
}
