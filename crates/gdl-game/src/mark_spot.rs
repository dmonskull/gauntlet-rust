//! A testing aid: press P in play and the log gets where each hero stands
//! and every item within 8 units — what it is, its number, how far, and
//! whether it's live, held or inside something — so a spot a player
//! reports ("the banana I couldn't reach") can be found in the data.

use bevy::prelude::*;

use crate::items::LevelItems;
use crate::player::Player;
use crate::world::CurrentLevelStats;

/// How far round the hero items are listed.
const AROUND: f32 = 8.0;

pub struct MarkSpotPlugin;

impl Plugin for MarkSpotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, mark_spot);
    }
}

fn mark_spot(
    keys: Res<ButtonInput<KeyCode>>,
    players: Query<&Player>,
    items: Option<Res<LevelItems>>,
    level: Option<Res<CurrentLevelStats>>,
) {
    if !keys.just_pressed(KeyCode::KeyP) {
        return;
    }
    let name = level.as_ref().map_or("?", |l| l.name.as_str());
    for p in &players {
        let at = p.mover.position;
        info!("spot: {name}, player {} at [{:.2}, {:.2}, {:.2}]", p.slot + 1, at[0], at[1], at[2]);
        let Some(items) = items.as_ref() else { continue };
        let mut near: Vec<(f32, String)> = items
            .views()
            .filter_map(|v| {
                let c = v.shape.centre;
                let (dx, dz) = (c[0] - at[0], c[2] - at[2]);
                let d = (dx * dx + dz * dz).sqrt();
                (d < AROUND).then(|| {
                    (d, format!("{:?} {} #{} {d:.2} across, {:+.2} up, live {}", v.ty.class, v.ty.name, v.placement, c[1] - at[1], v.live))
                })
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, line) in near {
            info!("spot:   {line}");
        }
    }
}
