# Coordinates: Unity -> Bevy

Unity is left-handed, Y up, +Z forward. Bevy is right-handed, Y up, -Z forward (`Transform::forward()`).
Everything in `data/original/` is stored **already converted** to Bevy space. The code is
`crates/data/src/coords.rs` (`pos`, `rot`, `unity_euler_deg`); tests in that file and in
`crates/data/tests/golden_map.rs`.

## The rule

Mirror Z: `S = diag(1, 1, -1)` (`S = S⁻¹`).

| Quantity | Unity | Bevy |
|---|---|---|
| Position / direction | `p_u = (x, y, z)` | `p_b = S p_u = (x, y, -z)` |
| Rotation matrix | `R_u` | `R_b = S R_u S` |
| Quaternion | `(x, y, z, w)` | `(-x, -y, z, w)` |
| Scale | `(sx, sy, sz)` | unchanged |
| Box size / half extents | `(hx, hy, hz)` | unchanged (they are lengths along the box's own axes, which are mirrored with it) |
| Forward | local `+Z` (`transform.forward`) | local `-Z` (`Transform::forward()`) |
| Yaw angle about Y | `θ` | `-θ` |
| Triangle winding (mesh data in Unity space) | front = clockwise | flips (a mirror has determinant -1): swap two indices per triangle |

Why the quaternion rule holds: a rotation by angle `a` about unit axis `n` becomes, after conjugation by
the mirror, a rotation by `-a` about `S n` (determinant -1 flips the handedness of the angle).
`(sin(-a/2) S n, cos(a/2)) = (-nx s, -ny s, nz s, w)`, i.e. `(-x, -y, z, w)`.

Why forward works out: Unity forward is `R_u (0,0,1)`. Mirrored: `S R_u (0,0,1) = S R_u S (0,0,-1) = R_b (0,0,-1)`,
which is exactly Bevy's `Transform::forward()`. So a spawn point's facing needs no extra 180 deg turn.
Test: `golden_map.rs` (`point1` yaw +90 in Unity faces +X; the converted rotation's `-Z` is also +X).

### Euler angles

Unity Inspector / `Quaternion.Euler(x, y, z)` applies **Z, then X, then Y** (extrinsic; `q = qy * qx * qz`),
`coords::unity_euler_deg` builds that quaternion (still Unity space) and `coords::rot` converts it.
Two traps found in the inputs:

* **`m_LocalEulerAnglesHint` in the AssetRipper scene YAML is not reliable.** In `Scenes/Maps/NormalMap.unity`,
  `point1` has `m_LocalRotation {x: 0, y: 0.7071068, z: 0, w: 0.7071068}` (yaw **+90**) but
  `m_LocalEulerAnglesHint {y: -90}`; `point21` is +45 vs a -45 hint. The quaternions are the truth (every
  spawn quaternion faces the arena centre; the hints would face away). Always read `m_LocalRotation`.
* **Task 01's CSV Euler columns are not Unity order.** `world_euler_x/y/z` in `RE/building/nonbuildable_boxes.csv`
  (and anything else made with `tools/scripts/building_prefab_dump.py:euler`) are roll/pitch/yaw in
  **X-Y-Z aerospace order** (`q = qz * qy * qx`), rounded to 0.01 deg. Rebuild them with
  `Quat::from_euler(EulerRot::ZYX, z, y, x)` (Unity space), **not** `unity_euler_deg`; they differ whenever
  more than one angle is non-zero (e.g. `BoxOutside (3)` (180, -90, 180) is yaw -90 that way, but yaw +90 if
  read as Unity ZXY). Pure-yaw rows are the same either way.

### World transforms

Compose in Unity space, convert once at the end:
`world_pos = parent_pos + parent_rot * (parent_lossy_scale * local_pos)`, `world_rot = parent_rot * local_rot`,
`lossy_scale = parent_lossy_scale * local_scale` (component-wise; exact only without non-uniform scale under a
rotated parent, which no Practice object has). A BoxCollider's world centre is the GameObject's world transform
applied to `m_Center`; its half extents are `|m_Size * lossy_scale| / 2` along the GameObject's world rotation.
`tools/datagen/src/map.rs` does exactly this in f64 and rounds positions to 0.1 mm; the Task 01 CSVs
(`map_spawn_points.csv`, `offline_scene_objects.csv`, `nonbuildable_boxes.csv`) already hold world values
composed the same way (rounded to 0.1 / 0.001 m).

## Meshes exported by AssetRipper (`ignored/ripped/primary/Assets/Mesh/*.glb`)

glTF is right-handed, Y up, +Z "front" by convention. Measured, not assumed:
AssetRipper (SharpGLTF 1.0.2 writer) **negates X**, keeps Y and Z, and fixes the winding:
`p_glb = (-x, y, z)` of the Unity mesh vertex. Evidence (Unity bounds from the mesh assets'
`m_LocalAABB`, as dumped in `RE/building/prefab_Ramp.txt`; GLB bounds recomputed from the POSITION buffer
by a read-only stdlib script):

| Mesh | Unity AABB centre | GLB vertex-bounds centre |
|---|---|---|
| `Ramp_Half_New` | (-1.25, 2.2676, 0.00185) | (**1.25**, 2.2676, 0.00185) |
| `Ramp_L_shaped_New` | (0.0091, 2.26905, 0.0099) | (**-0.0091**, 2.26905, 0.0099) |
| `Ramp_L_shaped` (collider mesh) | (0.010497, 2.30503, 0.011141) | (**-0.0105**, 2.30503, 0.01114) |
| `Ramp_New` | (0, 1.76505, 0.0018) | (0, 1.76505, 0.0018) |

Extents match exactly. The GLB nodes carry no transform (root node -> `SubMesh_0` with the mesh), and every
triangle is counter-clockwise when viewed from the side its stored normal points to (62/62, 88/88, 90/90,
20/20, 64/64 triangles), i.e. valid glTF front faces.

**Import correction for Bevy.** Our frame is `S_z p_u`; the GLB frame is `S_x p_u`. So
`p_bevy = S_z S_x p_glb = diag(-1, 1, -1) p_glb`, which is a **180 deg rotation about Y**
(`Quat::from_rotation_y(PI)`). Spawn every ripped GLB scene under a parent (or bake into the mesh) with that
rotation, then apply the converted Unity transform from the data pack on top. It is a proper rotation, so the
winding stays correct; no index swapping. Example: a ramp placed with Unity rotation `q_u` uses
`Transform { rotation: coords::rot(q_u) * Quat::from_rotation_y(PI), .. }` for its mesh child.
## Skinned data (measured, Task 06a)

The same X-negation holds for the rip's skinned data. Compared with the Unity YAML of the default
player body:

* `SM_Chr_Quick_01.glb`: position, normal `(-x, y, z)`; tangent `(-x, y, z, -w)`; UV `(u, 1 - v)`;
  joint indices and weights unchanged; every triangle wound the other way round. All 9726 triangle
  corners match exactly.
* `PolyPlayer.glb`: node translation `(-x, y, z)`, rotation `(x, -y, -z, w)`, scale unchanged, for
  all 105 nodes of the `QUICK` rig. The prefab root's own transform (and its 0.95 scale) is left out.

`tools/charbake` writes `ignored/assets/player/character.glb` from the Unity bake in exactly this
convention, so **it needs the same `Quat::from_rotation_y(PI)` as every ripped GLB**. The rip has
no inverse bind matrices to compare, so those are converted as `S_x B S_x`; a rest-pose bake of the
real data put the skinned body where the Unity data puts it. Its top node carries the 0.95 scale.
**(inferred)** until the bake has run: nothing about sampled animations has been seen yet.

## Practice map specifics (`data/original/maps/practice.ron`)

* Unity `Map/SingleSpawnPoints/point1` (40, 5, 50) -> Bevy (40, 5, -50); `point2` (60, 5, 50) -> (60, 5, -50).
* The ground is Unity's built-in unit cube (`MeshFilter` fileID 10202) scaled (100, 1, 100) at (50, -0.5, 50):
  in Bevy a `Cuboid::new(1.0, 1.0, 1.0)` with translation (50, -0.5, -50) and scale (100, 1, 100); x spans
  0..100 and z spans **-100..0**. Its collider is a zero-height box at y 0.09 (`walkable_y`).
* The Practice arena's interior in Bevy is `x ∈ [0, 100], z ∈ [-100, 0]`; the arena centre is (50, y, -50).
