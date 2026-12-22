//! Screens that are not shown leave Bevy's UI tree. Bevy lays out, clips and stacks every node below a UI root
//! every frame, hidden or not: with the original's 60-odd screens spawned that was 10 ms of a laptop's frame, in
//! a match that shows two of them. A screen that is switched off (`Display::None`, laid out as such at least once)
//! moves under its [`Slot`], a sibling just before it that is no UI node, so Bevy's walks stop there; it moves back
//! before the next layout once it is switched on. A big part of a screen does the same (the results' `Container`,
//! 1400 nodes, under a root that is always on). The slot keeps its place, so the drawing order never changes, and
//! goes with the screen's parent. Nothing else changes for the code that fills the screens: they stay spawned.
use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use rusty1v1_data::ui::UiNode;

/// Frames a screen stays in the tree after it was switched off: Bevy must lay it out as hidden once.
const FRAMES: u8 = 2;

/// A part of a screen gets a slot from this many nodes on.
const WORTH: usize = 24;

/// Where a screen waits while it is off: a child of the screen's parent, without a `Node`.
#[derive(Component)]
pub struct Slot;

/// On a screen's root: its slot, and the frames it has been off.
#[derive(Component)]
pub struct Parks {
    slot: Entity,
    off: u8,
    /// Its own place in the drawing order: Bevy walks nodes with one from the top, wherever they are.
    z: Option<GlobalZIndex>,
}

/// Gives the screen `root` a slot; call it before `root` is added to `parent`.
pub fn slot(commands: &mut Commands, root: Entity, parent: Entity) {
    let slot = commands
        .spawn((Slot, Visibility::Hidden, ChildOf(parent)))
        .id();
    commands.entity(root).insert(Parks {
        slot,
        off: 0,
        z: None,
    });
}

/// A part big enough for a slot of its own. A button's picture may be its first child (`ui::buttons`), so none there.
pub fn worth_it(n: &UiNode) -> bool {
    fn nodes(n: &UiNode) -> usize {
        1 + n.children.iter().map(nodes).sum::<usize>()
    }
    n.button.is_none() && nodes(n) >= WORTH
}

/// Takes the screens that have been off for a while out of the tree.
fn park(
    mut commands: Commands,
    mut screens: Query<(Entity, &Node, &ChildOf, &mut Parks, Option<&GlobalZIndex>)>,
) {
    for (e, node, parent, mut parks, z) in &mut screens {
        if parent.parent() == parks.slot {
            continue;
        }
        if node.display != Display::None {
            if parks.off > 0 {
                parks.off = 0;
            }
        } else if parks.off < FRAMES {
            parks.off += 1;
        } else {
            parks.z = z.copied();
            commands
                .entity(e)
                .remove::<GlobalZIndex>()
                .insert(ChildOf(parks.slot));
        }
    }
}

/// Puts the screens that were switched on back where they were, before Bevy looks at the tree.
fn unpark(
    mut commands: Commands,
    mut screens: Query<(Entity, Ref<Node>, &ChildOf, &mut Parks)>,
    slots: Query<&ChildOf, With<Slot>>,
    children: Query<&Children>,
) {
    for (e, node, parent, mut parks) in &mut screens {
        if !node.is_changed() || node.display == Display::None || parent.parent() != parks.slot {
            continue;
        }
        let Ok(home) = slots.get(parks.slot).map(ChildOf::parent) else {
            continue;
        };
        let at = (children.get(home).ok())
            .and_then(|c| c.iter().position(|x| x == parks.slot))
            .map_or(0, |i| i + 1);
        parks.off = 0;
        let z = parks.z.take();
        commands.entity(home).insert_children(at, &[e]);
        if let Some(z) = z {
            commands.entity(e).insert(z);
        }
        // Bevy missed what was added or removed inside while the screen was out of the tree.
        commands.queue(move |world: &mut World| {
            let mut stack = vec![e];
            while let Some(x) = stack.pop() {
                if let Some(mut c) = world.get_mut::<Children>(x) {
                    c.set_changed();
                    stack.extend(c.iter());
                }
            }
        });
    }
}

/// The slot of a screen that was despawned goes too.
fn tidy(
    mut commands: Commands,
    mut gone: RemovedComponents<Parks>,
    slots: Query<Entity, With<Slot>>,
    screens: Query<&Parks>,
) {
    if gone.read().count() == 0 {
        return;
    }
    let used: bevy::ecs::entity::EntityHashSet = screens.iter().map(|p| p.slot).collect();
    for s in slots.iter().filter(|s| !used.contains(s)) {
        commands.entity(s).despawn();
    }
}

pub fn build(app: &mut App) {
    app.add_systems(
        PostUpdate,
        unpark
            .before(UiSystems::Prepare)
            .before(VisibilitySystems::VisibilityPropagate),
    )
    .add_systems(Last, (park, tidy));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A canvas with three screens, `b` off; the schedule of the plugin without Bevy's own UI systems.
    fn app() -> (App, Entity, [Entity; 3], Entity) {
        let mut app = App::new();
        build(&mut app);
        let mut c = app.world_mut().commands();
        let canvas = c.spawn(Node::default()).id();
        let screens = [(); 3].map(|()| {
            let e = c.spawn(Node::default()).id();
            slot(&mut c, e, canvas);
            c.entity(e).insert(ChildOf(canvas));
            e
        });
        let inside = c.spawn((Node::default(), ChildOf(screens[1]))).id();
        c.entity(screens[1]).insert(GlobalZIndex(30));
        app.world_mut().flush();
        (app, canvas, screens, inside)
    }

    fn display(app: &mut App, e: Entity, d: Display) {
        app.world_mut().get_mut::<Node>(e).unwrap().display = d;
    }

    /// The screens Bevy walks, in order.
    fn walked(app: &App, canvas: Entity) -> Vec<Entity> {
        let c = app.world().get::<Children>(canvas).unwrap();
        c.iter()
            .filter(|e| app.world().get::<Node>(*e).is_some())
            .collect()
    }

    #[test]
    fn a_screen_that_is_off_leaves_the_tree_and_comes_back_in_its_place() {
        let (mut app, canvas, [a, b, c], _) = app();
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(walked(&app, canvas), [a, b, c], "shown screens stay");
        display(&mut app, b, Display::None);
        app.update();
        app.update();
        assert_eq!(walked(&app, canvas), [a, b, c], "laid out hidden first");
        app.update();
        assert_eq!(walked(&app, canvas), [a, c]);
        assert!(app.world().get::<GlobalZIndex>(b).is_none());
        display(&mut app, b, Display::Flex);
        app.update();
        assert_eq!(walked(&app, canvas), [a, b, c], "in its place at once");
        assert_eq!(app.world().get::<GlobalZIndex>(b), Some(&GlobalZIndex(30)));
        // On and off within the wait: it never leaves.
        display(&mut app, b, Display::None);
        app.update();
        display(&mut app, b, Display::Flex);
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(walked(&app, canvas), [a, b, c]);
    }

    #[test]
    fn what_changed_inside_while_it_was_off_is_laid_out() {
        let (mut app, _, [_, b, _], inside) = app();
        let row = app
            .world_mut()
            .spawn((Node::default(), ChildOf(inside)))
            .id();
        display(&mut app, b, Display::None);
        for _ in 0..4 {
            app.update();
        }
        #[derive(Resource, Default)]
        struct Seen(Vec<Entity>);
        app.init_resource::<Seen>().add_systems(
            PostUpdate,
            (|q: Query<Entity, Changed<Children>>, mut s: ResMut<Seen>| s.0 = q.iter().collect())
                .in_set(UiSystems::Layout)
                .after(unpark),
        );
        app.update();
        app.update();
        assert!(app.world().resource::<Seen>().0.is_empty());
        display(&mut app, b, Display::Flex);
        app.update();
        let seen = &app.world().resource::<Seen>().0;
        assert!(seen.contains(&b) && seen.contains(&inside) && !seen.contains(&row));
    }

    #[test]
    fn a_slot_goes_with_its_screen_and_with_the_canvas() {
        let (mut app, canvas, [a, b, _], _) = app();
        let count = |app: &mut App| {
            let w = app.world_mut();
            w.query_filtered::<(), With<Slot>>().iter(w).count()
        };
        app.update();
        assert_eq!(count(&mut app), 3);
        app.world_mut().despawn(a);
        app.update();
        app.update();
        assert_eq!(count(&mut app), 2);
        display(&mut app, b, Display::None);
        for _ in 0..4 {
            app.update();
        }
        app.world_mut().despawn(canvas);
        assert!(
            app.world().get_entity(b).is_err(),
            "a parked screen goes too"
        );
        assert_eq!(count(&mut app), 0);
    }
}
