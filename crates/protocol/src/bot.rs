//! Scripted players for tests and `rusty1v1-server --bots`: they read the world a [`Session`]
//! shows them and send plain [`PlayerInput`]s, like any client.
//!
//! [`Session`]: crate::session::Session
use glam::Vec3;
use rusty1v1_sim::data::building::BuildingType;
use rusty1v1_sim::player::AvatarKind;
use rusty1v1_sim::{EntityId, PlayerInput, World};
use std::f32::consts::{FRAC_PI_2, PI};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Every 5 s, builds a wall behind, left or right of itself (seen from the nearest player).
    Builder,
    /// Walks up to the nearest player and fires the assault rifle at it.
    Shooter,
}

#[derive(Debug, Clone)]
pub struct Bot {
    pub role: Role,
    tick: u32,
}

/// Hotbar slot of the assault rifle in the classic kit (pickaxe, shotgun, AR, sniper).
const AR_SLOT: u8 = 2;
/// Ticks before acting: the spawn drop and the 2 s spawn immunity.
const SETTLE: u32 = 50;

impl Bot {
    pub fn new(role: Role) -> Self {
        Self { role, tick: 0 }
    }

    pub fn input(&mut self, world: &World, me: EntityId) -> PlayerInput {
        // The match flow (`sim::game`): before a match starts and on the result screen nobody can
        // act, so the settling time starts over.
        if let Some(g) = &world.game {
            if !g.can_act(&world.cfg.mode) {
                self.tick = 0;
                return PlayerInput::default();
            }
        }
        self.tick += 1;
        let t = self.tick;
        let Some(a) = world.avatar(me).filter(|a| a.alive) else {
            return PlayerInput::default();
        };
        let mut input = PlayerInput {
            yaw: a.yaw,
            pitch: a.pitch,
            ..PlayerInput::default()
        };
        let Some(target) = nearest(world, me) else {
            return input;
        };
        let chest = target + Vec3::Y * 1.2;
        let Some((yaw, pitch)) = world.look_to(me, chest) else {
            return input;
        };
        if t < SETTLE {
            return input;
        }
        // LOL Ball and DogTags: go for the ball or the tags (`sim::ball`'s scripted players).
        if let Some(i) = rusty1v1_sim::ball::striker(world, me)
            .or_else(|| rusty1v1_sim::ball::tag_hunter(world, me))
        {
            return i;
        }
        match self.role {
            Role::Builder => {
                let (round, phase) = ((t - SETTLE) / 100, (t - SETTLE) % 100);
                // Behind, left, right in turn: never between it and the shooter.
                let away = [PI, FRAC_PI_2, -FRAC_PI_2][round as usize % 3];
                input.yaw = yaw + away;
                input.pitch = -0.2;
                input.build = (phase == 0).then_some(BuildingType::Wall);
                input.place = (1..4).contains(&phase);
                input.slot = (phase == 4).then_some(0);
            }
            Role::Shooter => {
                (input.yaw, input.pitch) = (yaw, pitch);
                input.slot = (a.slot != AR_SLOT).then_some(AR_SLOT);
                let far = a.pos.distance(target) > 6.0;
                input.move_y = if far { 1.0 } else { 0.0 };
                input.fire = t > SETTLE + 2 && a.pos.distance(target) < 15.0;
            }
        }
        input
    }
}

/// Feet of the nearest other living human not on its team.
fn nearest(world: &World, me: EntityId) -> Option<Vec3> {
    let mine = world.avatar(me)?.pos;
    let team = |p: EntityId| world.game.as_ref().and_then(|g| g.team_of(p));
    world
        .avatars
        .iter()
        .filter(|o| o.id != me && o.alive && o.kind == AvatarKind::Human)
        .filter(|o| team(me).is_none() || team(o.id) != team(me))
        .map(|o| o.pos)
        .min_by(|x, y| x.distance(mine).total_cmp(&y.distance(mine)))
}
