//! Online play in the client: the WebSocket transport (native: `rusty1v1-protocol`'s; web: the
//! browser's), name tags over the other players, and the scoreboard (hold Tab).
use bevy::prelude::*;
use rusty1v1_protocol::transport::Transport;
use rusty1v1_sim::player::AvatarKind;
use rusty1v1_sim::EntityId;
use std::collections::HashMap;

use crate::scene::{Alpha, MainCamera, SceneSet};
use crate::sim::Sim;

/// A transport to `url` (`ws://host:port[/ws]`, `wss://host/ws`, natively also `udp://host:port`) that is usable at
/// once; it connects in the background.
pub fn connect(url: &str) -> Box<dyn Transport> {
    #[cfg(not(target_arch = "wasm32"))]
    return Box::new(rusty1v1_protocol::ws::connect_in_background(url));
    #[cfg(target_arch = "wasm32")]
    return Box::new(web::WebSocketTransport::new(url));
}

#[derive(Component)]
struct NameTag;

#[derive(Component)]
struct Scoreboard;

#[derive(Resource, Default)]
pub(crate) struct Tags(HashMap<EntityId, Entity>);

/// Names float above the other players' heads.
fn name_tags(
    mut commands: Commands,
    sim: Res<Sim>,
    alpha: Res<Alpha>,
    mut tags: ResMut<Tags>,
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut nodes: Query<(&mut Node, &mut Visibility), With<NameTag>>,
    ui_scale: Res<bevy::ui::UiScale>,
) {
    let (camera, view) = *camera;
    // Viewport points are window pixels; UI nodes are scaled by `UiScale` (the canvas scaler, B-21).
    let k = 1.0 / ui_scale.0.max(1e-3);
    let world = sim.world();
    for r in sim.roster() {
        if r.player == sim.me {
            continue;
        }
        let tag = *tags.0.entry(r.player).or_insert_with(|| {
            commands
                .spawn((
                    NameTag,
                    Text::new(r.name.clone()),
                    TextFont::from_font_size(15.0),
                    TextShadow::default(),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    Visibility::Hidden,
                ))
                .id()
        });
        let Ok((mut node, mut visible)) = nodes.get_mut(tag) else {
            continue;
        };
        let a = world
            .avatar(r.player)
            .filter(|a| a.alive && a.kind == AvatarKind::Human && r.connected);
        let head = a.map(|a| sim.feet(a.id, alpha.0) + Vec3::Y * 2.1);
        let at = head.and_then(|h| camera.world_to_viewport(view, h).ok().map(|p| p * k));
        match at {
            Some(p) => {
                // Centred on the head: about 4 px per character at this size.
                node.left = px(p.x - 4.0 * r.name.chars().count() as f32);
                node.top = px(p.y);
                visible.set_if_neq(Visibility::Inherited);
            }
            None => {
                visible.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

fn scoreboard_setup(mut commands: Commands) {
    commands.spawn((
        Scoreboard,
        Text::new(""),
        TextFont::from_font_size(18.0),
        Node {
            position_type: PositionType::Absolute,
            top: px(90),
            justify_self: JustifySelf::Center,
            padding: UiRect::all(px(12)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.7)),
        Visibility::Hidden,
    ));
}

/// Hold Tab: every player of the match with kills and deaths.
fn scoreboard(
    keys: Res<ButtonInput<KeyCode>>,
    sim: Res<Sim>,
    board: Single<(&mut Text, &mut Visibility), With<Scoreboard>>,
) {
    let (mut text, mut visible) = board.into_inner();
    let shown = keys.pressed(KeyCode::Tab);
    visible.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    let mut rows: Vec<_> = sim.roster().iter().collect();
    rows.sort_by_key(|r| (std::cmp::Reverse(r.kills), r.deaths, r.player));
    let mut s = format!(
        "{}\n\n{:<24} {:>5} {:>6}\n",
        sim.server.as_deref().unwrap_or("Offline"),
        "Player",
        "Kills",
        "Deaths"
    );
    for r in rows {
        let me = if r.player == sim.me { " (you)" } else { "" };
        let left = if r.connected { "" } else { " (left)" };
        s += &format!("\n{:<24} {:>5} {:>6}{me}{left}", r.name, r.kills, r.deaths);
    }
    if text.0 != s {
        text.0 = s;
    }
}

pub struct NetPlugin;

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Tags>()
            .add_systems(Update, scoreboard_setup.run_if(resource_added::<Sim>))
            .add_systems(
                Update,
                (name_tags, scoreboard)
                    .in_set(SceneSet::Draw)
                    .run_if(resource_exists::<Sim>),
            );
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    //! The browser's WebSocket. Single-threaded, so it lives in a `SendWrapper`.
    use rusty1v1_protocol::transport::Transport;
    use send_wrapper::SendWrapper;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::JsCast;
    use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

    #[derive(Default)]
    struct Shared {
        inbox: VecDeque<Vec<u8>>,
        closed: Option<String>,
        open: bool,
        queued: Vec<Vec<u8>>,
    }

    struct Inner {
        ws: Option<WebSocket>,
        shared: Rc<RefCell<Shared>>,
        // Kept alive as long as the socket.
        _handlers: Vec<Box<dyn std::any::Any>>,
    }

    pub struct WebSocketTransport(SendWrapper<Inner>);

    impl WebSocketTransport {
        pub fn new(url: &str) -> Self {
            let shared = Rc::new(RefCell::new(Shared::default()));
            let ws = match WebSocket::new(url) {
                Ok(ws) => ws,
                Err(e) => {
                    shared.borrow_mut().closed = Some(format!("{url}: {e:?}"));
                    return Self(SendWrapper::new(Inner {
                        ws: None,
                        shared,
                        _handlers: Vec::new(),
                    }));
                }
            };
            ws.set_binary_type(BinaryType::Arraybuffer);
            let s = shared.clone();
            let w = ws.clone();
            let on_open = Closure::<dyn FnMut()>::new(move || {
                let mut sh = s.borrow_mut();
                sh.open = true;
                for m in sh.queued.drain(..) {
                    let _ = w.send_with_u8_array(&m);
                }
            });
            let s = shared.clone();
            let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
                if let Ok(buf) = e.data().dyn_into::<js_sys::ArrayBuffer>() {
                    s.borrow_mut()
                        .inbox
                        .push_back(js_sys::Uint8Array::new(&buf).to_vec());
                }
            });
            let s = shared.clone();
            let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
                let why = if e.reason().is_empty() {
                    format!("closed ({})", e.code())
                } else {
                    format!("closed: {}", e.reason())
                };
                s.borrow_mut().closed.get_or_insert(why);
            });
            ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
            ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
            ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
            Self(SendWrapper::new(Inner {
                ws: Some(ws),
                shared,
                _handlers: vec![Box::new(on_open), Box::new(on_message), Box::new(on_close)],
            }))
        }
    }

    impl Transport for WebSocketTransport {
        fn send(&mut self, msg: Vec<u8>) {
            let inner = &*self.0;
            let mut sh = inner.shared.borrow_mut();
            match (&inner.ws, sh.open) {
                (Some(ws), true) => {
                    let _ = ws.send_with_u8_array(&msg);
                }
                (Some(_), false) if sh.closed.is_none() => sh.queued.push(msg),
                _ => {}
            }
        }

        fn recv(&mut self) -> Option<Vec<u8>> {
            self.0.shared.borrow_mut().inbox.pop_front()
        }

        fn closed(&self) -> Option<String> {
            self.0.shared.borrow().closed.clone()
        }

        fn close(&mut self) {
            if let Some(ws) = &self.0.ws {
                let _ = ws.close();
            }
            self.0
                .shared
                .borrow_mut()
                .closed
                .get_or_insert("closed".into());
        }
    }

    impl Drop for Inner {
        /// The handlers die with the transport: the browser must not call them afterwards (a match
        /// left from the menus drops its socket while messages may still be on their way).
        fn drop(&mut self) {
            if let Some(ws) = &self.ws {
                ws.set_onopen(None);
                ws.set_onmessage(None);
                ws.set_onclose(None);
                let _ = ws.close();
            }
        }
    }
}
