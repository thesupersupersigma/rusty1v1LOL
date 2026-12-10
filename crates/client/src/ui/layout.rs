//! uGUI RectTransforms and layout groups as Bevy UI nodes (`docs/port/ui.md` §8.2). Pure: no world.
//!
//! * A node outside a layout group is placed absolutely in its parent, as Unity places it: each axis is
//!   either **stretched** between its two anchors (inset by the offsets) or **pinned** to one anchor at
//!   `anchoredPosition`, with the pivot moved onto that point by a translation of a fraction of the node's
//!   own size (so a node sized by its content still lands right).
//! * A child of a layout group is a flex (or grid) item; the group is a flex container with the group's
//!   padding, spacing and child alignment.
//! * Units are the reference resolution's pixels; `UiScale` turns them into window pixels
//!   (`CanvasScaler`, [`canvas_scale`]).
use bevy::prelude::*;
use bevy::ui::{UiTransform, Val2};
use rusty1v1_data::ui::{LayoutKind, UiLayout, UiNode, UiRect as Rect};

/// `CanvasScaler` scale for a window of `size` logical pixels: `match_mode` 0 blends width and height
/// matching logarithmically by `match_wh`, 1 (Expand) takes the smaller ratio, 2 (Shrink) the larger.
pub fn canvas_scale(size: Vec2, reference: Vec2, match_mode: u8, match_wh: f32) -> f32 {
    let (w, h) = (size.x / reference.x, size.y / reference.y);
    if !(w > 0.0 && h > 0.0) {
        return 1.0;
    }
    match match_mode {
        1 => w.min(h),
        2 => w.max(h),
        _ => 2f32.powf(w.log2() * (1.0 - match_wh) + h.log2() * match_wh),
    }
}

/// Where a node sits: its `Node` and the transform that puts its pivot in place.
pub fn place(n: &UiNode, parent: Option<&UiLayout>) -> (Node, UiTransform) {
    let r = &n.rect;
    let in_group = parent.is_some() && !n.element.is_some_and(|e| e.ignore);
    let mut node = Node::default();
    let mut transform = UiTransform {
        scale: Vec2::from(r.scale),
        rotation: Rot2::degrees(-r.rotation),
        ..UiTransform::IDENTITY
    };
    if let (true, Some(group)) = (in_group, parent) {
        item(n, group, &mut node);
    } else {
        node.position_type = PositionType::Absolute;
        let (tx, ty) = absolute(r, &mut node);
        transform.translation = Val2::new(tx, ty);
        if let (Val::Px(w), Val::Px(h), None) = (node.width, node.height, n.fit) {
            transform.translation = pivot_rotation(r, w, h);
        } else if r.scale != [1.0; 2] {
            // Unity scales about the pivot, Bevy about the centre: the centre moves by (1 - scale) of its distance
            // from the pivot, a fraction of the node's own size, so it holds for stretched and fitted nodes too
            // (the Profile screen's `Categories` #21, scale 0.8 about its top edge).
            let pct = |v: Val| if let Val::Percent(p) = v { p } else { 0.0 };
            transform.translation = Val2::percent(
                pct(tx) + (1.0 - r.scale[0]) * (r.pivot[0] - 0.5) * 100.0,
                pct(ty) - (1.0 - r.scale[1]) * (r.pivot[1] - 0.5) * 100.0,
            );
        }
    }
    // A content size fitter sizes the node to what is in it.
    if let Some(fit) = n.fit {
        if fit.0 != 0 {
            node.width = Val::Auto;
        }
        if fit.1 != 0 {
            node.height = Val::Auto;
        }
    }
    if let Some(l) = &n.layout {
        container(l, &mut node);
    }
    if n.clip || n.scroll.is_some() {
        node.overflow = Overflow::clip();
    }
    (node, transform)
}

/// The translation of a node pinned on both axes (`w` × `h` px): its pivot onto the anchor point, and,
/// as Unity scales and turns a node about its pivot and Bevy about its centre, the centre moved to where
/// Unity's scale and turn put it (the crosshair and hit marker strokes; the Clash VS screen's mirrored
/// character display). y points down here.
fn pivot_rotation(r: &Rect, w: f32, h: f32) -> Val2 {
    let (dx, dy) = ((r.pivot[0] - 0.5) * w, (0.5 - r.pivot[1]) * h);
    let (sdx, sdy) = (r.scale[0] * dx, r.scale[1] * dy);
    let (sin, cos) = r.rotation.to_radians().sin_cos();
    let (rx, ry) = (cos * sdx + sin * sdy, -sin * sdx + cos * sdy);
    Val2::px(-r.pivot[0] * w + dx - rx, -(1.0 - r.pivot[1]) * h + dy - ry)
}

/// One axis of an absolutely placed node, in Unity's terms: returns (start inset, end inset, start
/// margin, end margin, size, translation). `flip` measures from the far edge (the y axis: Unity's y is up,
/// Bevy's down).
fn axis(min: f32, max: f32, pos: f32, size: f32, pivot: f32) -> (Val, Val, f32, f32, Val, Val) {
    if (max - min).abs() > f32::EPSILON {
        // Stretched: offsetMin / offsetMax from the two anchors.
        let off_min = pos - size * pivot;
        let off_max = pos + size * (1.0 - pivot);
        (
            Val::Percent(min * 100.0),
            Val::Percent((1.0 - max) * 100.0),
            off_min,
            -off_max,
            Val::Auto,
            Val::ZERO,
        )
    } else {
        // Pinned: the pivot at the anchor plus `pos`.
        (
            Val::Percent(min * 100.0),
            Val::Auto,
            pos,
            0.0,
            Val::Px(size),
            Val::Percent(-pivot * 100.0),
        )
    }
}

fn absolute(r: &Rect, node: &mut Node) -> (Val, Val) {
    let (l, rt, ml, mr, w, tx) = axis(
        r.anchor_min[0],
        r.anchor_max[0],
        r.pos[0],
        r.size[0],
        r.pivot[0],
    );
    node.left = l;
    node.right = rt;
    node.width = w;
    // y: Unity measures up from the bottom; mirror everything about the middle.
    let (b, t, mb, mt, h, _) = axis(
        r.anchor_min[1],
        r.anchor_max[1],
        r.pos[1],
        r.size[1],
        r.pivot[1],
    );
    node.height = h;
    if matches!(h, Val::Auto) {
        node.bottom = b;
        node.top = t;
        node.margin = UiRect::new(px(ml), px(mr), px(mt), px(mb));
        (tx, Val::ZERO)
    } else {
        // Pinned in y: the anchor's distance from the top, the position upwards, the pivot from the top.
        node.top = Val::Percent((1.0 - r.anchor_min[1]) * 100.0);
        node.margin = UiRect::new(px(ml), px(mr), px(-r.pos[1]), px(0.0));
        (tx, Val::Percent(-(1.0 - r.pivot[1]) * 100.0))
    }
}

/// A child of a layout group: sized by its rect (or its layout element), in the flow of its parent.
fn item(n: &UiNode, group: &UiLayout, node: &mut Node) {
    node.position_type = PositionType::Relative;
    node.flex_shrink = 0.0;
    let size = n.rect.size;
    let e = n.element;
    let preferred = |i: usize| {
        e.map(|e| e.preferred[i])
            .filter(|v| *v >= 0.0)
            .or_else(|| e.map(|e| e.min[i]).filter(|v| *v >= 0.0))
    };
    let main = match group.kind {
        LayoutKind::Horizontal => 0,
        LayoutKind::Vertical => 1,
        LayoutKind::Grid => {
            let cell = group.cell.unwrap_or(size);
            node.width = px(cell[0]);
            node.height = px(cell[1]);
            return;
        }
    };
    for i in 0..2 {
        let v = if group.control[i] {
            // The group sizes it: its preferred size, else what is in it.
            preferred(i).map_or(Val::Auto, px)
        } else {
            px(size[i])
        };
        if i == 0 {
            node.width = v;
        } else {
            node.height = v;
        }
    }
    let grows =
        e.is_some_and(|e| e.flexible[main] > 0.0) || (group.control[main] && group.expand[main]);
    if grows {
        node.flex_grow = 1.0;
    }
    let cross = 1 - main;
    if group.control[cross] && group.expand[cross] {
        node.align_self = AlignSelf::Stretch;
        if cross == 0 {
            node.width = Val::Auto;
        } else {
            node.height = Val::Auto;
        }
    }
    if let Some(min) = e.map(|e| e.min) {
        if min[0] > 0.0 {
            node.min_width = px(min[0]);
        }
        if min[1] > 0.0 {
            node.min_height = px(min[1]);
        }
    }
}

/// A layout group as a flex or grid container.
fn container(l: &UiLayout, node: &mut Node) {
    let [left, right, top, bottom] = l.padding;
    node.padding = UiRect::new(px(left), px(right), px(top), px(bottom));
    // `m_ChildAlignment`: row (upper, middle, lower) * 3 + column (left, center, right).
    let (row, col) = (l.align / 3, l.align % 3);
    let start_mid_end = |v: u8| match v {
        0 => (JustifyContent::FlexStart, AlignItems::FlexStart),
        1 => (JustifyContent::Center, AlignItems::Center),
        _ => (JustifyContent::FlexEnd, AlignItems::FlexEnd),
    };
    match l.kind {
        LayoutKind::Horizontal => {
            node.display = Display::Flex;
            node.flex_direction = if l.reverse {
                FlexDirection::RowReverse
            } else {
                FlexDirection::Row
            };
            node.column_gap = px(l.spacing[0]);
            node.justify_content = start_mid_end(col).0;
            node.align_items = start_mid_end(row).1;
        }
        LayoutKind::Vertical => {
            node.display = Display::Flex;
            node.flex_direction = if l.reverse {
                FlexDirection::ColumnReverse
            } else {
                FlexDirection::Column
            };
            node.row_gap = px(l.spacing[1]);
            node.justify_content = start_mid_end(row).0;
            node.align_items = start_mid_end(col).1;
        }
        LayoutKind::Grid => {
            // Cells left to right, wrapping into rows (the default start corner and axis).
            node.display = Display::Flex;
            node.flex_direction = FlexDirection::Row;
            node.flex_wrap = FlexWrap::Wrap;
            node.column_gap = px(l.spacing[0]);
            node.row_gap = px(l.spacing[1]);
            node.justify_content = start_mid_end(col).0;
            node.align_content = match row {
                0 => AlignContent::FlexStart,
                1 => AlignContent::Center,
                _ => AlignContent::FlexEnd,
            };
            if let (Some((1, n)), Some(cell)) = (l.constraint, l.cell) {
                // A fixed column count fixes the width the rows wrap at.
                let n = n.max(1) as f32;
                node.width = px(left + right + n * cell[0] + (n - 1.0) * l.spacing[0]);
            }
            // A single fixed row (the HUD's hotbars) never wraps; it overflows its rect from the
            // aligned side.
            if l.constraint == Some((2, 1)) {
                node.flex_wrap = FlexWrap::NoWrap;
                node.align_items = start_mid_end(row).1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty1v1_data::ui::{UiElement, UiFit};

    fn node(
        min: [f32; 2],
        max: [f32; 2],
        pos: [f32; 2],
        size: [f32; 2],
        pivot: [f32; 2],
    ) -> UiNode {
        UiNode {
            name: "n".into(),
            id: 1,
            active: true,
            rect: Rect {
                anchor_min: min,
                anchor_max: max,
                pos,
                size,
                pivot,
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
            scripts: vec![],
            children: vec![],
        }
    }

    /// Where Bevy would put the node in a `w` × `h` parent: the CSS rules for an absolute box, then the
    /// translation.
    fn resolve(n: &UiNode, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (node, t) = place(n, None);
        let v = |v: Val, base: f32| match v {
            Val::Px(p) => Some(p),
            Val::Percent(p) => Some(p / 100.0 * base),
            _ => None,
        };
        let m = |v: Val| match v {
            Val::Px(p) => p,
            _ => 0.0,
        };
        let width = v(node.width, w).unwrap_or_else(|| {
            w - v(node.left, w).unwrap()
                - v(node.right, w).unwrap()
                - m(node.margin.left)
                - m(node.margin.right)
        });
        let height = v(node.height, h).unwrap_or_else(|| {
            h - v(node.top, h).unwrap()
                - v(node.bottom, h).unwrap()
                - m(node.margin.top)
                - m(node.margin.bottom)
        });
        let x = v(node.left, w).unwrap()
            + m(node.margin.left)
            + v(t.translation.x, width).unwrap_or(0.0);
        let y = v(node.top, h).unwrap()
            + m(node.margin.top)
            + v(t.translation.y, height).unwrap_or(0.0);
        (x, y, width, height)
    }

    #[test]
    fn a_pinned_node_puts_its_pivot_at_the_anchor_plus_its_position() {
        // EnterNameScreen's OK button: anchored top centre, pivot in the middle.
        let n = node(
            [0.5, 1.0],
            [0.5, 1.0],
            [447.17, -410.6],
            [301.436, 119.9],
            [0.5, 0.5],
        );
        let (x, y, w, h) = resolve(&n, 1920.0, 1080.0);
        assert!((x - (960.0 + 447.17 - 150.718)).abs() < 1e-3, "{x}");
        assert!((y - (410.6 - 59.95)).abs() < 1e-3, "{y}");
        assert_eq!((w, h), (301.436, 119.9));
    }

    #[test]
    fn a_stretched_node_is_inset_by_its_offsets() {
        // Stretched to the parent, 20 px narrower than it, moved 8 px right and half a pixel down.
        let n = node(
            [0.0, 0.0],
            [1.0, 1.0],
            [7.83, -0.5],
            [-35.659, -13.0],
            [0.5, 0.5],
        );
        let (x, y, w, h) = resolve(&n, 828.0, 119.9);
        assert!((w - (828.0 - 35.659)).abs() < 1e-3 && (h - (119.9 - 13.0)).abs() < 1e-3);
        assert!((x - (7.83 + 35.659 / 2.0)).abs() < 1e-3, "{x}");
        assert!((y - (0.5 + 6.5)).abs() < 1e-3, "{y}");
    }

    #[test]
    fn a_scaled_fitted_node_keeps_its_pivot_in_place() {
        // The Profile screen's `Categories` #21: stretched across, 451 below the top, pivot at its top edge,
        // scale 0.8, its height from its content. Unity keeps the top edge at 451 (centre 451 + 0.8 h / 2);
        // Bevy scales about the centre, so the centre must move up by 0.2 h / 2 = 10 % of h.
        let mut n = node(
            [0.0, 1.0],
            [1.0, 1.0],
            [-0.639, -451.0],
            [-83.077, 0.0],
            [0.5, 1.0],
        );
        n.rect.scale = [0.8, 0.8];
        n.fit = Some(UiFit(0, 2));
        let (_, t) = place(&n, None);
        assert_eq!(t.translation.x, Val::Percent(0.0), "pivot x in the middle");
        assert!(
            matches!(t.translation.y, Val::Percent(p) if (p + 10.0).abs() < 1e-4),
            "{:?}",
            t.translation.y
        );
        // With h = 610 (2 rows of 300 + 10): unscaled centre 451 + 305 = 756, moved by -61 to 695 = 451 + 0.8 * 305.
        let h: f32 = 610.0;
        assert!((451.0 + h / 2.0 - 0.1 * h - (451.0 + 0.8 * h / 2.0)).abs() < 1e-3);
    }

    #[test]
    fn a_bottom_right_node_measures_from_that_corner() {
        // The name screen's Skip button: anchored bottom right.
        let n = node(
            [1.0, 0.0],
            [1.0, 0.0],
            [-164.0, 88.0],
            [235.4, 68.0],
            [0.5, 0.5],
        );
        let (x, y, ..) = resolve(&n, 1920.0, 1080.0);
        assert!((x - (1920.0 - 164.0 - 117.7)).abs() < 1e-3, "{x}");
        assert!((y - (1080.0 - 88.0 - 34.0)).abs() < 1e-3, "{y}");
    }

    #[test]
    fn layout_children_flow_and_fitters_size_to_content() {
        let group = UiLayout {
            kind: LayoutKind::Horizontal,
            spacing: [10.0; 2],
            padding: [1.0, 2.0, 3.0, 4.0],
            align: 4,
            expand: [true, false],
            control: [false, false],
            cell: None,
            constraint: None,
            reverse: false,
        };
        let mut child = node([0.0; 2], [0.0; 2], [5.0, 5.0], [100.0, 50.0], [0.5, 0.5]);
        let (n, t) = place(&child, Some(&group));
        assert_eq!(n.position_type, PositionType::Relative);
        assert_eq!((n.width, n.height), (px(100.0), px(50.0)));
        assert_eq!(t.translation, Val2::ZERO, "a group places its children");
        child.element = Some(UiElement {
            ignore: true,
            min: [-1.0; 2],
            preferred: [-1.0; 2],
            flexible: [-1.0; 2],
        });
        assert_eq!(
            place(&child, Some(&group)).0.position_type,
            PositionType::Absolute
        );
        let mut parent = node([0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2], [0.5; 2]);
        parent.layout = Some(group);
        parent.fit = Some(UiFit(2, 0));
        let (p, _) = place(&parent, None);
        assert_eq!(
            (p.width, p.flex_direction, p.column_gap),
            (Val::Auto, FlexDirection::Row, px(10.0))
        );
        assert_eq!(
            (p.justify_content, p.align_items),
            (JustifyContent::Center, AlignItems::Center)
        );
    }

    #[test]
    fn a_turned_node_turns_about_its_pivot() {
        // DefaultCrosshair's RightWeb #7790: pivot top left at the crosshair's bottom-right corner,
        // turned 180 degrees, so it ends up inside the crosshair, left of and above that corner.
        let mut n = node([1.0, 0.0], [1.0, 0.0], [0.0, 0.0], [6.5, 20.0], [0.0, 1.0]);
        n.rect.rotation = 180.0;
        let (x, y, w, h) = resolve(&n, 26.0, 20.0);
        // Bevy turns the box about its centre, which must sit where Unity's turn leaves it.
        let centre = (x + w / 2.0, y + h / 2.0);
        assert!((centre.0 - (26.0 - 3.25)).abs() < 1e-3, "{centre:?}");
        assert!((centre.1 - (20.0 - 10.0)).abs() < 1e-3, "{centre:?}");
        // Not turned: the pivot sits on the anchor as before.
        n.rect.rotation = 0.0;
        let (x, y, ..) = resolve(&n, 26.0, 20.0);
        assert!(
            (x - 26.0).abs() < 1e-3 && (y - 20.0).abs() < 1e-3,
            "{x} {y}"
        );
    }

    #[test]
    fn the_canvas_scaler_expands() {
        let r = Vec2::new(1920.0, 1080.0);
        assert_eq!(canvas_scale(Vec2::new(1280.0, 720.0), r, 1, 1.0), 2.0 / 3.0);
        // A tall window: width decides, the canvas grows taller than 1080.
        assert_eq!(canvas_scale(Vec2::new(960.0, 1080.0), r, 1, 1.0), 0.5);
        assert!((canvas_scale(Vec2::new(3840.0, 1080.0), r, 0, 1.0) - 1.0).abs() < 1e-6);
    }
}
