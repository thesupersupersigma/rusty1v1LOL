//! The original's UI (`docs/port/ui.md`): the converted layouts of `ui.ron` drawn as Bevy UI, scaled
//! like the original's Canvas scaler, with the widgets the screens need (buttons, text fields, scroll
//! areas). The screens themselves are in `menu.rs` and `matchui.rs`; they find their nodes by path.
pub mod clip;
pub mod layout;
pub mod nav;
pub mod padnav;
pub mod park;
pub mod particles;
pub mod radial;
pub mod text;

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseScrollUnit};
use bevy::input::ButtonState;
use bevy::prelude::*;
use bevy::sprite::{BorderRect, SliceScaleMode, TextureSlicer};
use bevy::text::{LineBreak, TextLayout};
use bevy::ui::{RelativeCursorPosition, UiScale, UiTransform, Val2};
use bevy::window::PrimaryWindow;
use rusty1v1_data::ui::{ImageKind, UiFile, UiLayout, UiNode, UiText};
use std::collections::HashMap;

use crate::boot::TextFile;
use text::Texts;

/// Where the art lives under the asset folder (`ignored/assets/ui/`).
pub const ART: &str = "ui";
/// The font for texts whose TMP font has no source in the export (`LiberationSans SDF`).
const FALLBACK_FONT: &str = "Blinker-Bold SDF";

/// The layouts, texts and art, once loaded. Without art (CI packages) the screens draw plain shapes.
#[derive(Resource)]
pub struct Ui {
    pub file: UiFile,
    pub texts: Texts,
    fonts: HashMap<String, Handle<Font>>,
    /// Every sprite of every screen, loaded once at boot: the match HUD's 300-odd sprites arriving
    /// at the match start were a hitch (Task 12, Step 0). `boot.rs` waits for them.
    pub sprites: Vec<Handle<Image>>,
}

/// `ui.ron` did not load: nothing to wait for.
#[derive(Resource)]
pub struct UiFailed;

#[derive(Resource)]
struct Loading {
    file: Handle<TextFile>,
    texts: Handle<TextFile>,
}

/// A spawned screen: its root and every node by path below it (names joined by `/`; the first of
/// equal names wins).
#[derive(Component)]
pub struct Tree {
    pub screen: String,
    paths: HashMap<String, Entity>,
}

impl Tree {
    pub fn get(&self, path: &str) -> Option<Entity> {
        self.paths.get(path).copied()
    }

    /// The direct children of the node at `path`, in no particular order.
    pub fn children<'a>(&'a self, path: &'a str) -> impl Iterator<Item = (&'a str, Entity)> + 'a {
        self.paths.iter().filter_map(move |(p, e)| {
            let rest = p.strip_prefix(path)?.strip_prefix('/')?;
            (!rest.contains('/')).then_some((p.as_str(), *e))
        })
    }

    /// Every node whose path ends with `/<name>` (or is `name`).
    pub fn named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = (&'a str, Entity)> + 'a {
        self.paths.iter().filter_map(move |(p, e)| {
            (p == name || p.ends_with(&format!("/{name}"))).then_some((p.as_str(), *e))
        })
    }
}

/// A node of a converted tree.
#[derive(Component, Debug, Clone)]
pub struct UiPart {
    pub root: Entity,
    pub path: String,
}

/// The text child of a node with text.
#[derive(Component)]
pub struct Label(pub Entity);

/// A clickable node and its look (`ButtonBehaviourOnAction`).
#[derive(Component, Debug, Clone, Default)]
pub struct Clickable {
    pub hover: Option<Color>,
    pub press_scale: Option<f32>,
    pub disabled_tint: Option<Color>,
    /// The image the tint goes to, and its colour at rest.
    tinted: Option<(Entity, Color)>,
    pressed: bool,
    over: bool,
    /// The pointer came over it this frame (`OnPointerEnter`: the hover sound, `audio.rs`).
    pub entered: bool,
}

impl Clickable {
    /// Sets the colour the button's image has at rest, for code that recolours a button (a focused
    /// filter, a rarity): hovering tints from and back to this one. Set the image's colour too.
    pub fn set_rest(&mut self, color: Color) {
        if let Some((_, rest)) = &mut self.tinted {
            *rest = color;
        }
    }
}

/// A button that cannot be pressed right now (`ButtonBehaviourOnAction.Interactable = false`).
#[derive(Component)]
pub struct Disabled;

/// A clicked button.
#[derive(Message, Debug, Clone)]
pub struct Clicked {
    pub screen: String,
    pub path: String,
    /// The node itself (nodes of equal names share a path).
    pub entity: Entity,
}

impl Clicked {
    /// The button's own name.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or("")
    }
}

/// A `TMP_InputField`: what was typed, shown in its `Text Area/Text`, its placeholder when empty.
#[derive(Component, Debug, Default)]
pub struct TextField {
    pub value: String,
    pub max: usize,
    pub focused: bool,
    /// Enter was pressed in it this frame.
    pub submitted: bool,
}

/// A `ScrollRect`'s content and how far it is scrolled.
#[derive(Component, Debug)]
pub struct Scroll {
    content: Entity,
    axes: [bool; 2],
    offset: Vec2,
    base: bevy::ui::UiRect,
    /// Moved by code: apply the offset.
    moved: bool,
}

impl Scroll {
    /// Scrolls a horizontal list so that `x` (reference pixels from the content's left edge) is at the
    /// view's left edge (clamped to the content).
    pub fn scroll_x(&mut self, x: f32) {
        self.offset.x = -x;
        self.moved = true;
    }

    pub fn content(&self) -> Entity {
        self.content
    }

    /// Back to the start (`verticalNormalizedPosition = 1`), e.g. when the content is refilled.
    pub fn home(&mut self) {
        self.offset = Vec2::ZERO;
        self.moved = true;
    }
}

/// The pointer is over a converted screen's button or field, or a menu has the mouse: the game must
/// not take the click.
#[derive(Resource, Default)]
pub struct Pointer {
    pub over_ui: bool,
}

pub fn srgba(c: [f32; 4]) -> Color {
    Color::srgba(c[0], c[1], c[2], c[3])
}

impl Ui {
    pub fn font(&self, name: &str) -> Handle<Font> {
        self.fonts
            .get(name)
            .or_else(|| self.fonts.get(FALLBACK_FONT))
            .cloned()
            .unwrap_or_default()
    }

    /// The text a node shows until code sets it.
    pub fn text_of(&self, t: &UiText, scene: &str, id: i64) -> String {
        self.texts.of(t, scene, id)
    }

    /// Spawns the screen `name` under `parent`, hidden when `!shown`. `None` if `ui.ron` has no such
    /// screen.
    pub fn spawn(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        name: &str,
        parent: Entity,
        shown: bool,
    ) -> Option<Entity> {
        let root = self.spawn_screen(commands, server, name, parent)?;
        if !shown {
            commands.entity(root).insert(Visibility::Hidden);
        }
        Some(root)
    }

    /// A whole screen, with the slot it waits in while it is off ([`park`]).
    fn spawn_screen(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        name: &str,
        parent: Entity,
    ) -> Option<Entity> {
        let s = self.file.screen(name)?;
        let root = commands.spawn_empty().id();
        park::slot(commands, root, parent);
        self.fill_tree(
            commands, server, &s.root, &s.source, name, root, parent, None,
        );
        Some(root)
    }

    /// Spawns a copy of the node at `path` of screen `screen` (`""`: its root; see [`subtree`]) and
    /// everything below it under `parent`, as its own [`Tree`] named `tree` (the `screen` its clicks
    /// report): what the original does when it instantiates a prefab or a pooled view into a list.
    /// `layout` is `parent`'s layout group, if any: it places the copy like the group's other
    /// children. `None` if there is no such node.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_copy(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        screen: &str,
        path: &str,
        parent: Entity,
        layout: Option<&UiLayout>,
        tree: &str,
    ) -> Option<Entity> {
        let s = self.file.screen(screen)?;
        let node = subtree(&s.root, path)?;
        Some(self.spawn_tree(commands, server, node, &s.source, tree, parent, layout))
    }

    /// Spawns a copy of the node at `path` of screen `name` under `parent` as a tree of its own called
    /// `tree`, `edit` applied to the copy first (to place it): a converted widget's look reused.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_part(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        name: &str,
        path: &str,
        tree: &str,
        parent: Entity,
        edit: impl FnOnce(&mut UiNode),
    ) -> Option<Entity> {
        let mut node = self.node(name, path)?.clone();
        edit(&mut node);
        let source = &self.file.screen(name)?.source;
        Some(self.spawn_tree(commands, server, &node, source, tree, parent, None))
    }

    /// The converted node at `path` of screen `name` (the first of equal names).
    pub fn node(&self, name: &str, path: &str) -> Option<&UiNode> {
        subtree(&self.file.screen(name)?.root, path)
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_tree(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        node: &UiNode,
        source: &str,
        tree: &str,
        parent: Entity,
        layout: Option<&UiLayout>,
    ) -> Entity {
        let root = commands.spawn_empty().id();
        self.fill_tree(commands, server, node, source, tree, root, parent, layout);
        root
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_tree(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        node: &UiNode,
        source: &str,
        tree: &str,
        root: Entity,
        parent: Entity,
        layout: Option<&UiLayout>,
    ) {
        let scene = source.split('#').next().unwrap_or("").to_owned();
        let mut paths = HashMap::new();
        self.spawn_node(
            commands, server, node, layout, root, root, "", &scene, &mut paths,
        );
        commands.entity(root).insert((
            Tree {
                screen: tree.to_owned(),
                paths,
            },
            ChildOf(parent),
        ));
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_node(
        &self,
        commands: &mut Commands,
        server: &AssetServer,
        n: &UiNode,
        parent_layout: Option<&rusty1v1_data::ui::UiLayout>,
        entity: Entity,
        root: Entity,
        parent_path: &str,
        scene: &str,
        paths: &mut HashMap<String, Entity>,
    ) {
        let path = if parent_path.is_empty() && entity == root {
            String::new()
        } else if parent_path.is_empty() {
            n.name.clone()
        } else {
            format!("{parent_path}/{}", n.name)
        };
        paths.entry(path.clone()).or_insert(entity);
        let (mut node, mut transform) = layout::place(n, parent_layout);
        // A Canvas at the root of a scene is saved with no size and no scale (Unity sizes it to the
        // screen). A copy placed by a layout group (a prefab's root, `spawn_copy`) is not one.
        if entity == root
            && parent_layout.is_none()
            && n.rect.size == [0.0; 2]
            && n.rect.anchor_min == n.rect.anchor_max
        {
            node = Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..node
            };
            node.left = Val::ZERO;
            node.top = Val::ZERO;
            node.margin = bevy::ui::UiRect::DEFAULT;
            transform.translation = bevy::ui::Val2::ZERO;
            // Its saved scale is the Canvas scaler's at save time (0 here); `UiScale` does that job.
            transform.scale = Vec2::ONE;
        }
        // `SoftMask` (a soft-edged mask) clips its children like a `Mask` (its soft edge is not drawn).
        if n.scripts.iter().any(|s| s == "SoftMask") {
            node.overflow = Overflow::clip();
        }
        // Gamepad key hints (`ControllerDependantImage`) only show with a controller: none here.
        if !n.active || n.scripts.iter().any(|s| s == "ControllerDependantImage") {
            node.display = Display::None;
        }
        let mut e = commands.entity(entity);
        e.insert((
            Name::new(n.name.clone()),
            UiPart {
                root,
                path: path.clone(),
            },
            transform,
        ));
        if let Some(img) = &n.image {
            let color = srgba(img.color);
            match (&img.sprite, img.raw) {
                (Some(s), _) => {
                    let sprite = self.file.sprite(s);
                    let mut image = ImageNode::new(server.load(format!("{ART}/sprites/{s}.png")))
                        .with_color(color);
                    image.image_mode = match (img.kind, sprite) {
                        (ImageKind::Sliced | ImageKind::Tiled, Some(sp))
                            if sp.border.iter().any(|b| *b > 0.0) =>
                        {
                            let [l, b, r, t] = sp.border;
                            NodeImageMode::Sliced(TextureSlicer {
                                border: BorderRect {
                                    min_inset: Vec2::new(l, t),
                                    max_inset: Vec2::new(r, b),
                                },
                                center_scale_mode: SliceScaleMode::Stretch,
                                sides_scale_mode: SliceScaleMode::Stretch,
                                // Unity: border units = texels × 100 / pixels-per-unit / multiplier.
                                max_corner_scale: 100.0 / sp.pixels_per_unit / img.pixels_per_unit,
                            })
                        }
                        _ => NodeImageMode::Stretch,
                    };
                    e.insert(image);
                    // `Image.preserveAspect` fits the sprite inside the rect without touching the
                    // RectTransform; done with a scale, so only where no children would be scaled too.
                    // shortcut: preserve-aspect images with children (159 of 1131) stay stretched.
                    if img.preserve_aspect && img.kind == ImageKind::Simple && n.children.is_empty()
                    {
                        e.insert(Contain {
                            base: transform,
                            pivot: Vec2::from(n.rect.pivot),
                        });
                    }
                }
                // A render texture (the locker's preview) is set by the screen's code.
                (None, true) => {
                    e.insert(ImageNode::default().with_color(color));
                }
                (None, false) => {
                    e.insert(BackgroundColor(color));
                }
            }
        }
        if let Some(t) = &n.text {
            // The node is the text box; the text sits in it as TMP aligns it.
            let (justify, row, col) = align(t.align);
            if n.layout.is_none() {
                node.justify_content = row;
                node.align_items = col;
            }
            let label = commands
                .spawn((
                    Text::new(self.text_of(t, scene, n.id)),
                    TextFont {
                        font: self.font(&t.font).into(),
                        font_size: t.size.max(1.0).into(),
                        ..default()
                    },
                    TextColor(srgba(t.color)),
                    TextLayout::new(
                        justify,
                        if t.wrap {
                            LineBreak::WordBoundary
                        } else {
                            LineBreak::NoWrap
                        },
                    ),
                    Node {
                        max_width: if t.wrap {
                            Val::Percent(100.0)
                        } else {
                            Val::Auto
                        },
                        ..default()
                    },
                    ChildOf(entity),
                ))
                .id();
            // Name slots without auto-size (result rows, the kill feed, friends' rows) shrink too, to half their
            // size: their TMP `Ellipsis` cut names longer than the original's 12, ours go to 21 (B-07).
            let fit = t
                .auto_size
                .or_else(|| n.name.contains("Name").then_some([t.size * 0.5, t.size]));
            if let Some([min, max]) = fit {
                let size = t.size.max(1.0);
                commands.entity(label).insert(AutoSize {
                    min,
                    max: size.min(max).max(min),
                    last: size,
                    manual: false,
                    seen: Vec2::ZERO,
                });
            }
            if let Some((offset, color)) = t.shadow {
                commands.entity(label).insert(TextShadow {
                    offset: Vec2::from(offset),
                    color: srgba(color),
                });
            }
            commands.entity(entity).insert(Label(label));
        }
        let mut e = commands.entity(entity);
        if let Some(b) = &n.button {
            e.insert((
                Clickable {
                    hover: b.hover.map(srgba),
                    press_scale: b.press_scale,
                    disabled_tint: b.disabled.map(srgba),
                    ..default()
                },
                RelativeCursorPosition::default(),
            ));
        }
        if n.input {
            e.insert((
                TextField {
                    max: 24,
                    ..default()
                },
                RelativeCursorPosition::default(),
            ));
        }
        if n.scroll.is_some() {
            e.insert(RelativeCursorPosition::default());
        }
        e.insert(node);
        if let Some(sort) = n.sort {
            // Canvases draw in their sorting order above the main UI canvas (`Canvas` root at 10).
            e.insert(GlobalZIndex(20 + sort));
        }
        for c in &n.children {
            let child = commands.spawn_empty().id();
            if park::worth_it(c) {
                park::slot(commands, child, entity);
            }
            commands.entity(child).insert(ChildOf(entity));
            self.spawn_node(
                commands,
                server,
                c,
                n.layout.as_ref(),
                child,
                root,
                &path,
                scene,
                paths,
            );
        }
        if let Some(axes) = n.scroll {
            // ScrollRect: the content is `Viewport/Content` or a direct `Content` (the battle pass's
            // `RewardsMask`: a direct `Grid`).
            let content = paths
                .get(&format!("{path}/Viewport/Content"))
                .or_else(|| paths.get(&format!("{path}/Content")))
                .or_else(|| paths.get(&format!("{path}/Grid")))
                .copied();
            if let Some(content) = content {
                commands.entity(entity).insert(Scroll {
                    content,
                    axes,
                    offset: Vec2::ZERO,
                    base: bevy::ui::UiRect::DEFAULT,
                    moved: false,
                });
            }
        }
    }
}

/// The node at `path` below `root`: child names joined by `/`, the first of equal names, as [`Tree`]
/// paths are; `""` is `root` itself.
pub fn subtree<'a>(root: &'a UiNode, path: &str) -> Option<&'a UiNode> {
    path.split('/')
        .filter(|p| !p.is_empty())
        .try_fold(root, |n, name| n.children.iter().find(|c| c.name == name))
}

/// TMP alignment to Bevy: (justify the lines, place the block horizontally, vertically).
fn align(a: [u16; 2]) -> (Justify, JustifyContent, AlignItems) {
    let (justify, row) = match a[0] {
        2 => (Justify::Center, JustifyContent::Center),
        4 => (Justify::Right, JustifyContent::FlexEnd),
        8 | 16 => (Justify::Justified, JustifyContent::Center),
        _ => (Justify::Left, JustifyContent::FlexStart),
    };
    let col = match a[1] {
        256 => AlignItems::FlexStart,
        1024 => AlignItems::FlexEnd,
        _ => AlignItems::Center,
    };
    (justify, row, col)
}

/// The window's full-size node every screen hangs under.
#[derive(Component)]
pub struct Canvas;

fn start(mut commands: Commands, server: Res<AssetServer>) {
    commands.insert_resource(Loading {
        file: server.load(format!("data://{}", rusty1v1_data::files::UI)),
        texts: server.load(format!("{ART}/texts_en.ron")),
    });
    commands.spawn((
        Canvas,
        Name::new("Canvas"),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        GlobalZIndex(10),
    ));
}

fn finish_loading(
    mut commands: Commands,
    server: Res<AssetServer>,
    loading: Option<Res<Loading>>,
    files: Res<Assets<TextFile>>,
) {
    let Some(l) = loading else { return };
    let file_state = server.load_state(l.file.id());
    let texts_state = server.load_state(l.texts.id());
    if file_state.is_loading() || texts_state.is_loading() {
        return;
    }
    commands.remove_resource::<Loading>();
    let Some(file) = files.get(&l.file).and_then(|f| {
        ron::from_str::<UiFile>(&f.0)
            .map_err(|e| error!("ui.ron: {e}"))
            .ok()
    }) else {
        error!("ui.ron did not load: the game has no menus");
        commands.insert_resource(UiFailed);
        return;
    };
    let texts = files
        .get(&l.texts)
        .and_then(|f| {
            ron::from_str::<Texts>(&f.0)
                .map_err(|e| warn!("{ART}/texts_en.ron: {e}"))
                .ok()
        })
        .unwrap_or_else(|| {
            warn!("{ART}/texts_en.ron is missing: the screens show no texts");
            Texts::default()
        });
    let mut fonts = HashMap::new();
    let mut names: Vec<&str> = Vec::new();
    for s in &file.screens {
        let mut stack = vec![&s.root];
        while let Some(n) = stack.pop() {
            if let Some(t) = &n.text {
                if !t.font.is_empty() && !names.contains(&t.font.as_str()) {
                    names.push(&t.font);
                }
            }
            stack.extend(&n.children);
        }
    }
    for name in names {
        if name.starts_with("LiberationSans") {
            continue;
        }
        fonts.insert(
            name.to_owned(),
            server.load(format!("{ART}/fonts/{name}.ttf")),
        );
    }
    info!(
        "ui: {} screens, {} sprites",
        file.screens.len(),
        file.sprites.len()
    );
    let sprites = file
        .sprites
        .iter()
        .map(|s| server.load(format!("{ART}/sprites/{}.png", s.name)))
        .collect();
    commands.insert_resource(Ui {
        file,
        texts,
        fonts,
        sprites,
    });
}

/// `CanvasScaler`: the reference resolution fits the window.
fn scale(ui: Res<Ui>, window: Single<&Window>, mut scale: ResMut<UiScale>) {
    let f = &ui.file;
    let s = layout::canvas_scale(
        window.resolution.size(),
        Vec2::from(f.reference),
        f.match_mode,
        f.match_width_or_height,
    );
    if (scale.0 - s).abs() > 1e-4 {
        scale.0 = s;
    }
}

/// Is a node shown: it and all its parents are not `Display::None` or hidden.
pub fn shown(e: Entity, nodes: &Query<(&Node, Option<&Visibility>, Option<&ChildOf>)>) -> bool {
    let mut at = Some(e);
    while let Some(x) = at {
        let Ok((n, v, p)) = nodes.get(x) else {
            return true;
        };
        if n.display == Display::None || v == Some(&Visibility::Hidden) {
            return false;
        }
        at = p.map(ChildOf::parent);
    }
    true
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn buttons(
    mouse: Res<ButtonInput<MouseButton>>,
    mut clickable: Query<(
        Entity,
        &mut Clickable,
        &RelativeCursorPosition,
        &UiPart,
        Has<Disabled>,
        Option<&Children>,
    )>,
    nodes: Query<(&Node, Option<&Visibility>, Option<&ChildOf>)>,
    mut images: Query<&mut ImageNode>,
    mut transforms: Query<&mut bevy::ui::UiTransform>,
    trees: Query<&Tree>,
    mut pointer: ResMut<Pointer>,
    mut clicked: MessageWriter<Clicked>,
) {
    let mut over_any = false;
    for (e, mut c, cursor, part, disabled, children) in &mut clickable {
        if c.tinted.is_none() {
            // The button's own image, else its first child's (`ButtonBehaviourOnAction.ButtonImage`).
            let target = std::iter::once(e)
                .chain(children.into_iter().flatten().copied())
                .find(|x| images.contains(*x));
            if let Some(t) = target {
                if let Ok(img) = images.get(t) {
                    c.tinted = Some((t, img.color));
                }
            }
        }
        let over = cursor.cursor_over() && shown(e, &nodes);
        over_any |= over;
        let entered = over && !c.over && !disabled;
        if (c.over, c.entered) != (over, entered) {
            (c.over, c.entered) = (over, entered);
        }
        let tint = if disabled {
            c.disabled_tint
        } else if over {
            c.hover
        } else {
            None
        };
        if let Some((t, rest)) = c.tinted {
            if let Ok(mut img) = images.get_mut(t) {
                let want = tint.unwrap_or(rest);
                if img.color != want {
                    img.color = want;
                }
            }
        }
        if disabled {
            c.pressed = false;
            continue;
        }
        if over && mouse.just_pressed(MouseButton::Left) {
            c.pressed = true;
        }
        if c.pressed && mouse.just_released(MouseButton::Left) {
            c.pressed = false;
            if over {
                if let Ok(tree) = trees.get(part.root) {
                    clicked.write(Clicked {
                        screen: tree.screen.clone(),
                        path: part.path.clone(),
                        entity: e,
                    });
                }
            }
        }
        if let (Some(s), Ok(mut t)) = (c.press_scale, transforms.get_mut(e)) {
            let want = if c.pressed && over { s } else { 1.0 };
            if t.scale.x != want {
                t.scale = Vec2::splat(want);
            }
        }
    }
    pointer.over_ui = over_any;
}

#[allow(clippy::type_complexity)]
fn fields(
    mouse: Res<ButtonInput<MouseButton>>,
    mut keys: MessageReader<KeyboardInput>,
    mut fields: Query<(Entity, &mut TextField, &RelativeCursorPosition, &UiPart)>,
    trees: Query<&Tree>,
    mut labels: Query<&mut Text>,
    label_of: Query<&Label>,
    mut nodes: Query<&mut Node>,
) {
    let typed: Vec<KeyboardInput> = keys.read().cloned().collect();
    for (_, mut f, cursor, part) in &mut fields {
        if mouse.just_pressed(MouseButton::Left) {
            f.focused = cursor.cursor_over();
        }
        f.submitted = false;
        if f.focused {
            for k in typed.iter().filter(|k| k.state == ButtonState::Pressed) {
                match &k.logical_key {
                    Key::Backspace => {
                        f.value.pop();
                    }
                    Key::Enter => f.submitted = true,
                    Key::Escape => f.focused = false,
                    Key::Character(s) => {
                        for ch in s.chars().filter(|c| !c.is_control()) {
                            if f.value.chars().count() < f.max {
                                f.value.push(ch);
                            }
                        }
                    }
                    Key::Space if f.value.chars().count() < f.max => f.value.push(' '),
                    _ => {}
                }
            }
        }
        let Ok(tree) = trees.get(part.root) else {
            continue;
        };
        // The field may be a copied tree's root (path "").
        let at = |p: &str| match part.path.as_str() {
            "" => tree.get(&format!("Text Area/{p}")),
            path => tree.get(&format!("{path}/Text Area/{p}")),
        };
        if let Some(label) = at("Text").and_then(|e| label_of.get(e).ok()) {
            if let Ok(mut t) = labels.get_mut(label.0) {
                let caret = if f.focused { "|" } else { "" };
                let want = format!("{}{caret}", f.value);
                if t.0 != want {
                    t.0 = want;
                }
            }
        }
        if let Some(p) = at("Placeholder") {
            if let Ok(mut n) = nodes.get_mut(p) {
                let want = if f.value.is_empty() && !f.focused {
                    Display::Flex
                } else {
                    Display::None
                };
                if n.display != want {
                    n.display = want;
                }
            }
        }
    }
}

/// The mouse wheel scrolls the `ScrollRect` under the pointer, within its content.
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    mut areas: Query<(Entity, &mut Scroll, &RelativeCursorPosition, &ComputedNode)>,
    sizes: Query<&ComputedNode>,
    mut nodes: Query<&mut Node>,
) {
    for (_, mut s, cursor, view) in &mut areas {
        if s.base == bevy::ui::UiRect::DEFAULT {
            if let Ok(n) = nodes.get(s.content) {
                s.base = n.margin;
            }
        }
        let wheeled = cursor.cursor_over() && wheel.delta != Vec2::ZERO;
        if !wheeled && !s.moved {
            continue;
        }
        s.moved = false;
        let step = match wheel.unit {
            MouseScrollUnit::Line => 60.0,
            MouseScrollUnit::Pixel => 1.0,
        };
        let Ok(content) = sizes.get(s.content) else {
            continue;
        };
        // Sizes are in window pixels; the offset is in reference pixels.
        let k = view.inverse_scale_factor();
        let room = (content.size() - view.size()).max(Vec2::ZERO) * k;
        let mut d = if wheeled {
            wheel.delta * step
        } else {
            Vec2::ZERO
        };
        if !s.axes[1] {
            // A horizontal list scrolls with the wheel too.
            d = Vec2::new(d.y + d.x, 0.0);
        }
        s.offset.x = if s.axes[0] {
            (s.offset.x + d.x).clamp(-room.x, 0.0)
        } else {
            0.0
        };
        s.offset.y = if s.axes[1] {
            (s.offset.y - d.y).clamp(0.0, room.y)
        } else {
            0.0
        };
        if let Ok(mut n) = nodes.get_mut(s.content) {
            let add = |v: Val, by: f32| match v {
                Val::Px(p) => Val::Px(p + by),
                _ => Val::Px(by),
            };
            n.margin.left = add(s.base.left, s.offset.x);
            n.margin.top = add(s.base.top, -s.offset.y);
        }
    }
}

/// A `preserveAspect` image: drawn at the largest size of the sprite's aspect inside its rect, placed by
/// the pivot (`Image.PreserveSpriteAspectRatio`, UnityEngine.UI).
#[derive(Component)]
pub struct Contain {
    base: UiTransform,
    pivot: Vec2,
}

/// The scale and shift that fit an image of aspect `ratio` (w/h) into a `size` rect, as Unity does.
fn contain(size: Vec2, ratio: f32, pivot: Vec2) -> (Vec2, Vec2) {
    let fitted = if size.x / size.y > ratio {
        Vec2::new(size.y * ratio, size.y)
    } else {
        Vec2::new(size.x, size.x / ratio)
    };
    // Unity moves the rect's corner by `(size - fitted) * pivot` (y up); the scale is about the centre.
    let d = (size - fitted) * (pivot - 0.5);
    (fitted / size, Vec2::new(d.x, -d.y))
}

fn fit_contained(
    mut q: Query<(&Contain, &ComputedNode, &ImageNode, &mut UiTransform)>,
    images: Res<Assets<Image>>,
) {
    for (c, node, img, mut t) in &mut q {
        let size = node.size() * node.inverse_scale_factor();
        let Some(tex) = images.get(&img.image) else {
            continue;
        };
        let tex = tex.size_f32();
        if size.x <= 0.0 || size.y <= 0.0 || tex.y <= 0.0 {
            continue;
        }
        let (scale, shift) = contain(size, tex.x / tex.y, c.pivot);
        let scale = c.base.scale * scale;
        let px = |v: Val, d: f32| match v {
            Val::Px(p) => Val::Px(p + d),
            v if d == 0.0 => v,
            _ => Val::Px(d), // shortcut: a percent offset with an off-centre pivot, none seen
        };
        let translation = Val2::new(
            px(c.base.translation.x, shift.x),
            px(c.base.translation.y, shift.y),
        );
        if t.scale != scale || t.translation != translation {
            t.scale = scale;
            t.translation = translation;
        }
    }
}

/// TMP auto-size (`enableAutoSizing`, B-06/B-07): a text that no longer fits its box (a 21-character name in a
/// box made for "PlayerLongName") shrinks until it does, down to the range's minimum. The scene's size (what TMP
/// computed for the authored text) is the most it grows back to, so texts that fit keep the look they had. A
/// text whose size a screen sets itself (`settings::fit`) is left to it.
#[derive(Component)]
pub struct AutoSize {
    min: f32,
    max: f32,
    /// The size this set last; another one means a screen sizes the text itself.
    last: f32,
    manual: bool,
    /// The laid-out size last frame.
    seen: Vec2,
}

/// The size an auto-sized text should have next: back to `max` when its text changed, else smaller by how much
/// the laid-out text (`have`) overflows its box (`room`): its width; for wrapped text also its height once it has
/// more than one line (`line`: one line's height; the area goes with the square of the size).
fn auto_size_step(
    a: &AutoSize,
    now: f32,
    changed: bool,
    have: Vec2,
    room: Vec2,
    line: Option<f32>,
) -> f32 {
    if changed {
        return a.max;
    }
    let mut k = room.x / have.x;
    if line.is_some_and(|l| have.y > room.y && have.y > 1.5 * l) {
        k = k.min((room.y / have.y).sqrt());
    }
    if k < 0.99 {
        (now * k).floor().clamp(a.min, now)
    } else {
        now
    }
}

/// Frames after a resize in which no text is measured.
const SETTLE: u8 = 4;

type AutoSized<'a> = (
    &'a mut AutoSize,
    Ref<'a, Text>,
    &'a bevy::text::TextLayoutInfo,
    &'a TextLayout,
    &'a ChildOf,
    &'a mut TextFont,
);

fn auto_size(
    mut q: Query<AutoSized>,
    boxes: Query<&ComputedNode>,
    window: Query<&Window, With<PrimaryWindow>>,
    mut shape: Local<Vec2>,
    mut settle: Local<u8>,
) {
    // A resized window changes the boxes some frames before the texts are laid out again: the sizes start over
    // then, and nothing is measured until both are new.
    if let Ok(w) = window.single() {
        if w.physical_size().as_vec2()
            != std::mem::replace(&mut *shape, w.physical_size().as_vec2())
        {
            *settle = SETTLE;
        }
    }
    let resized = *settle > 0;
    *settle = settle.saturating_sub(1);
    for (mut a, text, info, layout, parent, mut font) in &mut q {
        let FontSize::Px(now) = font.font_size else {
            continue;
        };
        if a.manual || now != a.last {
            a.manual = true;
            continue;
        }
        if resized {
            if now != a.max {
                font.font_size = FontSize::Px(a.max);
                a.last = a.max;
            }
            a.seen = Vec2::ZERO;
            continue;
        }
        let Ok(room) = boxes.get(parent.parent()).map(ComputedNode::size) else {
            continue;
        };
        // Sizes in physical pixels, both; nothing laid out yet: wait.
        let have = info.size;
        if room.x <= 0.0 || room.y <= 0.0 || have.x <= 0.0 {
            continue;
        }
        // Only a layout seen twice counts: a text's first layout can be a transient one (wrapped in a box
        // not sized yet).
        let changed = text.is_changed();
        if !changed && have != std::mem::replace(&mut a.seen, have) {
            continue;
        }
        let line = (layout.linebreak != LineBreak::NoWrap).then_some(1.2 * now * info.scale_factor);
        let want = auto_size_step(&a, now, changed, have, room, line);
        if want != now {
            font.font_size = FontSize::Px(want);
            a.last = want;
        }
    }
}

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Pointer>()
            .add_message::<Clicked>()
            .add_systems(crate::boot::Boot, start)
            .add_systems(Update, finish_loading)
            .add_systems(
                PreUpdate,
                (buttons, fields, scroll)
                    .after(bevy::ui::UiSystems::Focus)
                    .run_if(resource_exists::<Ui>),
            )
            .add_systems(Update, scale.run_if(resource_exists::<Ui>))
            .add_systems(
                PostUpdate,
                (fit_contained, auto_size).after(bevy::ui::UiSystems::Layout),
            );
        radial::build(app);
        particles::build(app);
        app.add_plugins(clip::ClipPlugin);
        padnav::build(app);
        park::build(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::ui::UiRect;

    fn node(name: &str, children: Vec<UiNode>) -> UiNode {
        UiNode {
            name: name.into(),
            id: 0,
            active: true,
            rect: UiRect {
                anchor_min: [0.0; 2],
                anchor_max: [1.0; 2],
                pos: [0.0; 2],
                size: [0.0; 2],
                pivot: [0.5; 2],
                scale: [1.0; 2],
                rotation: 0.0,
            },
            image: None,
            text: None,
            layout: None,
            fit: None,
            element: None,
            button: None,
            clip: false,
            scroll: None,
            input: false,
            aspect: None,
            sort: None,
            scripts: Vec::new(),
            children,
        }
    }

    #[test]
    fn contain_fits_like_unity() {
        // The lobby's mode art: a 2:1 sprite in a 216.7 x 254.1 rect, centred.
        let (s, d) = contain(Vec2::new(216.66, 254.14), 2.0, Vec2::splat(0.5));
        assert!((s.x - 1.0).abs() < 1e-6 && (s.y - 108.33 / 254.14).abs() < 1e-4);
        assert_eq!(d, Vec2::ZERO);
        // A wide rect, pivot on the left: the image keeps to the left edge.
        let (s, d) = contain(Vec2::new(400.0, 100.0), 1.0, Vec2::new(0.0, 0.5));
        assert_eq!((s, d), (Vec2::new(0.25, 1.0), Vec2::new(-150.0, 0.0)));
    }

    /// A resized window changes a text's box a frame or more before the text is laid out again: the text must not
    /// be made to fit the new box by its old layout, and it gets its size back.
    #[test]
    fn a_resized_window_leaves_texts_their_size() {
        use bevy::window::PrimaryWindow;
        let mut world = World::new();
        let window = world.spawn((Window::default(), PrimaryWindow)).id();
        let size = |x| ComputedNode {
            size: Vec2::new(x, 50.0),
            ..default()
        };
        let parent = world.spawn(size(300.0)).id();
        let laid_out = |x| bevy::text::TextLayoutInfo {
            size: Vec2::new(x, 40.0),
            scale_factor: 1.0,
            ..default()
        };
        let max = 40.0;
        let label = world
            .spawn((
                AutoSize {
                    min: 10.0,
                    max,
                    last: max,
                    manual: false,
                    seen: Vec2::ZERO,
                },
                Text::new("Welcome to"),
                TextFont {
                    font_size: FontSize::Px(max),
                    ..default()
                },
                TextLayout::linebreak(LineBreak::NoWrap),
                laid_out(290.0),
                ChildOf(parent),
            ))
            .id();
        let system = world.register_system(auto_size);
        let run = |world: &mut World, times| {
            for _ in 0..times {
                world.run_system(system).unwrap();
                world.clear_trackers();
            }
            match world.get::<TextFont>(label).unwrap().font_size {
                FontSize::Px(p) => p,
                _ => 0.0,
            }
        };
        assert_eq!(run(&mut world, 4), max);
        world
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set(900.0, 500.0);
        world.entity_mut(parent).insert(size(200.0));
        run(&mut world, 3);
        world.entity_mut(label).insert(laid_out(193.0));
        assert_eq!(run(&mut world, 4), max, "it fits its smaller box as before");
        // A text that is really too long still shrinks after that.
        world.entity_mut(label).insert(laid_out(400.0));
        assert!(run(&mut world, 4) < max);
    }

    #[test]
    fn auto_size_shrinks_what_overflows_and_resets_on_new_text() {
        let a = AutoSize {
            min: 10.0,
            max: 21.65,
            last: 21.65,
            manual: false,
            seen: Vec2::ZERO,
        };
        let room = Vec2::new(136.0, 24.0);
        // A 21-character name twice as wide as its box: half the size.
        let s = auto_size_step(&a, 21.65, false, Vec2::new(272.0, 26.0), room, None);
        assert_eq!(s, 10.0);
        // It fits: unchanged; a new text starts again from the scene's size.
        assert_eq!(
            auto_size_step(&a, 15.0, false, Vec2::new(100.0, 18.0), room, None),
            15.0
        );
        assert_eq!(
            auto_size_step(&a, 15.0, true, Vec2::new(100.0, 18.0), room, None),
            21.65
        );
        // Never below the minimum; one wrapped line taller than its box is left alone.
        assert_eq!(
            auto_size_step(&a, 12.0, false, Vec2::new(1000.0, 14.0), room, None),
            10.0
        );
        assert_eq!(
            auto_size_step(&a, 21.0, false, Vec2::new(130.0, 26.0), room, Some(25.2)),
            21.0
        );
        // Three wrapped lines in a one-line box: by the square root of the height.
        let s = auto_size_step(&a, 20.0, false, Vec2::new(130.0, 72.0), room, Some(24.0));
        assert_eq!(s, (20.0f32 * (24.0f32 / 72.0).sqrt()).floor());
    }

    #[test]
    fn a_subtree_is_found_by_its_path() {
        let mut first = node("Text", vec![]);
        first.id = 1;
        let root = node(
            "Root",
            vec![
                node("Image_BG", vec![first, node("Text", vec![])]),
                node("Image_BG", vec![node("Other", vec![])]),
            ],
        );
        // The root itself, a child, a grandchild (the first of equal names, like `Tree` paths).
        assert_eq!(subtree(&root, "").map(|n| n.name.as_str()), Some("Root"));
        assert_eq!(
            subtree(&root, "Image_BG").map(|n| n.children.len()),
            Some(2)
        );
        assert_eq!(subtree(&root, "Image_BG/Text").map(|n| n.id), Some(1));
        // Stray slashes are ignored; a path through the second of equal names is not found.
        assert_eq!(subtree(&root, "/Image_BG/Text/").map(|n| n.id), Some(1));
        assert!(subtree(&root, "Image_BG/Other").is_none());
        assert!(subtree(&root, "Missing").is_none());
    }
}
