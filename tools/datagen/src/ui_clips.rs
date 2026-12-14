//! UI animation clips for `ui.ron` (Task 18, `docs/port/ui.md` §18): the export's `AnimationClip/<name>.anim` (Unity
//! YAML), read line by line: the rotation, position and scale curves and the float curves with their path and
//! attribute, the keys (time, value, slopes), the length and the events.
use crate::Res;
use rusty1v1_data::ui::{UiClip, UiCurve};
use std::path::Path;

/// The clips the screens play. The loot box opening (`OpenLootBoxScreen` #34953): the screen's intro
/// (`OpenLootBoxScreen.controller`), `Lootbox3D`'s sequence (`OpenLootbox.controller`: part 1, part 2 looping until
/// `FinishedLoading`, part 3 whose event is `OnOpeningAnimationFinished`), the box itself (`LootboxOpen.controller`:
/// enter, open, disappear) and a reward card's appearance (`LootBoxRewardItem.controller`). The roulette
/// (`Canvas_Roullete.prefab`): its three spins (`GachaSkinsRoulette._animations`, legacy) and a segment's win
/// (`RouletteView._animation`).
pub const CLIPS: &[&str] = &[
    "OpenLootboxScreenIntro",
    "LootboxSequencePosition2-part1",
    "LootboxSequencePosition2-part2",
    "LootboxSequencePosition2-part3",
    "LootboxEnter",
    "LootboxOpen",
    "LootboxDisappear",
    "LootboxItemAppear",
    "MegaSpin1",
    "MegaSpin2",
    "MegaSpin3",
    "RouletteSegmentWin",
    // Task 20 (B6): `GachaSkinsResultsScreen`'s Animator (`GachaSkinsSuccessBackground.controller`, default state
    // `MaskedOpening`) and the large popups' (`LargePopupScreen.overrideController`: `PopUp2` → `PopUpLarge`).
    "MaskedOpening",
    "PopUpLarge",
];

/// Float curve attributes the client applies; the rest (particle modules) are left out.
const FLOATS: &[&str] = &[
    "m_AnchoredPosition.x",
    "m_AnchoredPosition.y",
    "m_SizeDelta.x",
    "m_SizeDelta.y",
    "m_Color.a",
    "m_fontColor.a",
    "m_Alpha",
    "m_IsActive",
];

pub fn read_all(exp: &Path) -> Res<Vec<UiClip>> {
    CLIPS
        .iter()
        .map(|n| {
            let path = exp.join(format!("Assets/AnimationClip/{n}.anim"));
            let text =
                std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            parse(n, &text).map_err(|e| format!("{}: {e}", path.display()).into())
        })
        .collect()
}

fn num(s: &str) -> Res<f32> {
    let s = s.trim();
    Ok(match s {
        "Infinity" => f32::INFINITY,
        "-Infinity" => f32::NEG_INFINITY,
        _ => s.parse().map_err(|e| format!("{s:?}: {e}"))?,
    })
}

/// A key's value or slope by component (`x`, `y`, `z`, `w`).
type Components = Vec<(char, f32)>;

/// `{x: 1, y: 2, z: 3, w: 4}` or a plain number (as `x`).
fn vector(s: &str) -> Res<Components> {
    let s = s.trim();
    let Some(inner) = s.strip_prefix('{').and_then(|s| s.strip_suffix('}')) else {
        return Ok(vec![('x', num(s)?)]);
    };
    inner
        .split(',')
        .map(|p| {
            let (k, v) = p.split_once(':').ok_or("bad vector")?;
            Ok((k.trim().chars().next().ok_or("bad vector")?, num(v)?))
        })
        .collect()
}

pub fn parse(name: &str, text: &str) -> Res<UiClip> {
    // The curve section being read: its property prefix ("rot", "pos", "scale", "euler"; "" = float curves).
    let mut section: Option<&str> = None;
    let mut in_events = false;
    // Per key: time, then value, in slope and out slope by component.
    let mut keys: Vec<(f32, Components, Components, Components)> = Vec::new();
    let mut attribute = String::new();
    let mut clip = UiClip {
        name: name.to_owned(),
        length: 0.0,
        looping: false,
        curves: Vec::new(),
        events: Vec::new(),
    };
    let mut event_time = 0.0;
    for line in text.lines() {
        if let Some(head) = line
            .strip_prefix("  m_")
            .filter(|_| !line.starts_with("   "))
        {
            in_events = head.starts_with("Events:");
            section = match head.split(':').next() {
                Some("RotationCurves") => Some("rot"),
                Some("PositionCurves") => Some("pos"),
                Some("ScaleCurves") => Some("scale"),
                Some("EulerCurves") => Some("euler"),
                Some("FloatCurves") => Some(""),
                _ => None,
            };
            continue;
        }
        let t = line.trim_start();
        if in_events {
            if let Some(v) = t.strip_prefix("- time:") {
                event_time = num(v)?;
            } else if let Some(f) = t.strip_prefix("functionName:") {
                clip.events.push((event_time, f.trim().to_owned()));
            }
            continue;
        }
        if let Some(v) = t.strip_prefix("m_StopTime:") {
            clip.length = num(v)?;
        } else if let Some(v) = t.strip_prefix("m_LoopTime:") {
            clip.looping = v.trim() == "1";
        }
        let Some(prefix) = section else { continue };
        if let Some(v) = t.strip_prefix("time:") {
            keys.push((num(v)?, Vec::new(), Vec::new(), Vec::new()));
        } else if let (Some(v), Some(k)) = (t.strip_prefix("value:"), keys.last_mut()) {
            k.1 = vector(v)?;
        } else if let (Some(v), Some(k)) = (t.strip_prefix("inSlope:"), keys.last_mut()) {
            k.2 = vector(v)?;
        } else if let (Some(v), Some(k)) = (t.strip_prefix("outSlope:"), keys.last_mut()) {
            k.3 = vector(v)?;
        } else if let Some(a) = t.strip_prefix("attribute:") {
            attribute = a.trim().to_owned();
        } else if let Some(p) = line.strip_prefix("    path:") {
            // The curve ends with its path: one curve per component (a float curve has one).
            let path = p.trim().to_owned();
            let comps: Vec<char> = keys
                .first()
                .map(|k| k.1.iter().map(|c| c.0).collect())
                .unwrap_or_default();
            for c in comps {
                let prop = if prefix.is_empty() {
                    attribute.clone()
                } else {
                    format!("{prefix}.{c}")
                };
                let keep = match prefix {
                    "" => FLOATS.contains(&prop.as_str()),
                    "rot" => true,
                    "euler" => c == 'z',
                    _ => c == 'x' || c == 'y',
                };
                if !keep {
                    continue;
                }
                let get = |v: &Vec<(char, f32)>| v.iter().find(|x| x.0 == c).map_or(0.0, |x| x.1);
                clip.curves.push(UiCurve {
                    path: path.clone(),
                    prop,
                    keys: keys
                        .iter()
                        .map(|k| [k.0, get(&k.1), get(&k.2), get(&k.3)])
                        .collect(),
                });
            }
            keys.clear();
            attribute.clear();
        }
    }
    // A legacy clip's `m_StopTime` can be shorter than its keys (the roulette's spins say 1 s and run 12.75 s): the
    // clip lasts until its last key, as `AnimationClip.length`.
    let last = clip
        .curves
        .iter()
        .filter_map(|c| c.keys.last().map(|k| k[0]))
        .fold(0.0, f32::max);
    clip.length = clip.length.max(last);
    if clip.length <= 0.0 {
        return Err(format!("{name}: no m_StopTime").into());
    }
    Ok(clip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rotation_and_float_curves_and_events() {
        let text = "\
AnimationClip:
  m_Name: X
  m_RotationCurves:
  - curve:
      serializedVersion: 2
      m_Curve:
      - serializedVersion: 3
        time: 0
        value: {x: 0, y: 0, z: -0.7, w: -0.7}
        inSlope: {x: 0, y: 0, z: 0, w: 0}
        outSlope: {x: 0, y: 0, z: 2.5, w: -2}
      - serializedVersion: 3
        time: 0.5
        value: {x: 0, y: 0, z: 0, w: 1}
        inSlope: {x: 0, y: 0, z: 1, w: 0}
        outSlope: {x: 0, y: 0, z: 0, w: 0}
      m_PreInfinity: 2
    path: RouletteHolder
  m_FloatCurves:
  - serializedVersion: 2
    curve:
      serializedVersion: 2
      m_Curve:
      - serializedVersion: 3
        time: 0
        value: 1
        inSlope: Infinity
        outSlope: Infinity
    attribute: m_IsActive
    path:
    classID: 1
  - serializedVersion: 2
    curve:
      m_Curve:
      - serializedVersion: 3
        time: 0
        value: 0.5
        inSlope: 0
        outSlope: 0
    attribute: InitialModule.startColor.maxColor.a
    path: UIParticle/Hit
  m_PPtrCurves: []
  m_AnimationClipSettings:
    m_StopTime: 12.75
    m_LoopTime: 1
  m_Events:
  - time: 0.38333333
    functionName: OnOpeningAnimationFinished
    data:
";
        let c = parse("X", text).unwrap();
        assert_eq!((c.length, c.looping), (12.75, true));
        // A stop time shorter than the keys: the last key's time.
        let short = text.replace("m_StopTime: 12.75", "m_StopTime: 0.25");
        assert_eq!(parse("X", &short).unwrap().length, 0.5);
        assert_eq!(
            c.events,
            vec![(0.38333333, "OnOpeningAnimationFinished".into())]
        );
        let props: Vec<(&str, &str)> = c
            .curves
            .iter()
            .map(|c| (c.path.as_str(), c.prop.as_str()))
            .collect();
        // Four quaternion components, the active flag; the particle module is left out.
        assert_eq!(
            props,
            vec![
                ("RouletteHolder", "rot.x"),
                ("RouletteHolder", "rot.y"),
                ("RouletteHolder", "rot.z"),
                ("RouletteHolder", "rot.w"),
                ("", "m_IsActive"),
            ]
        );
        assert_eq!(
            c.curves[2].keys,
            vec![[0.0, -0.7, 0.0, 2.5], [0.5, 0.0, 1.0, 0.0]]
        );
        assert_eq!(c.curves[4].keys[0][1], 1.0);
        assert!(c.curves[4].keys[0][3].is_infinite());
    }
}
