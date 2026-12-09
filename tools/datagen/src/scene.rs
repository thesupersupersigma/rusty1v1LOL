//! Reader for the Unity YAML this generator needs (scenes and prefabs): GameObjects,
//! Transforms and colliders, by fileID. Moved out of `map.rs` so `player.rs` can use it.
use crate::Res;
use glam::{DMat3, DQuat, DVec3};
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct Go {
    pub(crate) name: String,
    pub(crate) layer: i32,
    pub(crate) tag: String,
    pub(crate) active: bool,
}

pub(crate) struct Tr {
    pub(crate) go: i64,
    /// A RectTransform (UI).
    pub(crate) rect: bool,
    pub(crate) father: i64,
    pub(crate) children: Vec<i64>,
    pub(crate) pos: DVec3,
    pub(crate) rot: DQuat,
    pub(crate) scale: DVec3,
}

pub(crate) struct Col {
    pub(crate) class: u32,
    pub(crate) go: i64,
    pub(crate) enabled: bool,
    pub(crate) trigger: bool,
    /// BoxCollider (m_Center, m_Size); None for mesh/sphere/capsule.
    pub(crate) box_shape: Option<(DVec3, DVec3)>,
    /// SphereCollider / CapsuleCollider: (m_Center, m_Radius, m_Height, m_Direction); a sphere has
    /// height `2 * radius` and direction 1.
    pub(crate) round_shape: Option<(DVec3, f64, f64, i32)>,
    /// MeshCollider: its `m_Mesh`.
    pub(crate) mesh: Option<MeshRef>,
    /// MeshCollider `m_Convex`.
    pub(crate) convex: bool,
}

/// A `Building` MonoBehaviour (`Building.cs` serialized fields, by name).
pub(crate) struct Bld {
    pub(crate) go: i64,
    pub(crate) fields: HashMap<String, String>,
}

/// The `Building` fields [`Scene::buildings`] keeps.
const BUILDING_KEYS: &[&str] = &[
    "IsSceneBuilding",
    "IsStatic",
    "IsProp",
    "IsUnchangeable",
    "BuildingType",
    "MaxHealth",
    "AmountOfMaterialInBuilding",
    "DropsBuildingMaterialsOnHit",
];

/// A mesh reference: one of Unity's built-in meshes (by fileID) or an asset (by guid).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MeshRef {
    Builtin(i64),
    Asset(String),
}

/// A `MeshRenderer` with its GameObject's `MeshFilter` mesh.
pub(crate) struct Rend {
    pub(crate) go: i64,
    pub(crate) enabled: bool,
    /// `m_Materials` guids, in order.
    pub(crate) materials: Vec<String>,
    /// `m_StaticBatchInfo` (first sub-mesh, count) when the filter's mesh is the scene's combined mesh.
    pub(crate) batch: Option<[u32; 2]>,
}

/// One YAML document: (class, fileID, top-level `m_*` keys, the items of its top-level lists
/// (`m_Children`, `m_Materials`) by key).
type Doc<'a> = (
    u32,
    i64,
    HashMap<&'a str, &'a str>,
    HashMap<&'a str, Vec<&'a str>>,
);

/// The parts of a Unity scene YAML this generator needs, by fileID.
pub(crate) struct Scene {
    pub(crate) gos: HashMap<i64, Go>,
    pub(crate) trs: HashMap<i64, Tr>,
    pub(crate) go_tr: HashMap<i64, i64>,
    pub(crate) colliders: Vec<Col>,
    pub(crate) renderers: Vec<Rend>,
    /// `MeshFilter.m_Mesh` by GameObject.
    pub(crate) filters: HashMap<i64, MeshRef>,
    /// The GameObject of each MonoBehaviour (by its fileID), for references between scripts.
    pub(crate) behaviours: HashMap<i64, i64>,
    /// The `Building` MonoBehaviours (those with an `IsSceneBuilding` field), by fileID.
    pub(crate) buildings: HashMap<i64, Bld>,
    /// `BuildingNetworkController._sceneBuildings`: the `Building` fileIDs in list order (empty without one).
    pub(crate) scene_buildings: Vec<i64>,
}

/// `{fileID: 4300000, guid: abc, type: 2}` -> the mesh it names.
pub(crate) fn mesh_ref(v: &str) -> Res<MeshRef> {
    match v.split("guid:").nth(1) {
        Some(g) if !g.trim().starts_with("0000000000000000") => Ok(MeshRef::Asset(
            g.split([',', '}']).next().unwrap_or("").trim().to_owned(),
        )),
        _ => Ok(MeshRef::Builtin(file_id(v)?)),
    }
}

/// The guid of `{fileID: .., guid: abc, type: 2}`.
pub(crate) fn guid(v: &str) -> Option<String> {
    let g = v.split("guid:").nth(1)?.split([',', '}']).next()?.trim();
    (!g.is_empty()).then(|| g.to_owned())
}

impl Scene {
    /// One streaming pass over `--- !u!<class> &<fileID>` documents; only top-level `  m_*` keys.
    pub(crate) fn read(path: &Path) -> Res<Scene> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut s = Scene {
            gos: HashMap::new(),
            trs: HashMap::new(),
            go_tr: HashMap::new(),
            colliders: Vec::new(),
            renderers: Vec::new(),
            filters: HashMap::new(),
            behaviours: HashMap::new(),
            buildings: HashMap::new(),
            scene_buildings: Vec::new(),
        };
        let mut docs: Vec<Doc> = Vec::new();
        let mut in_list: Option<&str> = None;
        for line in text.lines() {
            if let Some(h) = line.strip_prefix("--- !u!") {
                if h.ends_with("stripped") || h.starts_with("1001 ") {
                    return Err(format!(
                        "{}: prefab instances are not supported ({line})",
                        path.display()
                    )
                    .into());
                }
                let (class, id) = h
                    .split_once(" &")
                    .ok_or_else(|| format!("bad header {line:?}"))?;
                docs.push((
                    class.parse()?,
                    id.trim().parse()?,
                    HashMap::new(),
                    HashMap::new(),
                ));
                in_list = None;
            } else if let Some((_, _, keys, lists)) = docs.last_mut() {
                if let (Some(k), Some(item)) = (in_list, line.strip_prefix("  - ")) {
                    lists.entry(k).or_default().push(item);
                } else if let Some((k, v)) = line
                    .strip_prefix("    ")
                    .and_then(|l| l.split_once(':'))
                    .filter(|(k, _)| matches!(*k, "firstSubMesh" | "subMeshCount"))
                {
                    // `m_StaticBatchInfo`'s two fields (a renderer of a statically batched mesh).
                    keys.insert(k, v.trim());
                } else if let Some((k, v)) = line
                    .strip_prefix("  ")
                    .filter(|l| l.starts_with("m_") || l.starts_with("_sceneBuildings:"))
                    .and_then(|l| l.split_once(':'))
                {
                    in_list =
                        matches!(k, "m_Children" | "m_Materials" | "_sceneBuildings").then_some(k);
                    keys.insert(k, v.trim());
                } else if let Some((k, v)) = line
                    .strip_prefix("  ")
                    .and_then(|l| l.split_once(':'))
                    .filter(|(k, _)| BUILDING_KEYS.contains(k))
                {
                    in_list = None;
                    keys.insert(k, v.trim());
                }
            }
        }
        for (class, id, k, lists) in docs {
            let kids = lists.get("m_Children").map_or(Ok(Vec::new()), |l| {
                l.iter().map(|v| file_id(v)).collect::<Res<Vec<_>>>()
            })?;
            let get = |key: &str| {
                k.get(key)
                    .copied()
                    .ok_or_else(|| format!("{}: &{id} has no {key}", path.display()))
            };
            match class {
                1 => {
                    let go = Go {
                        name: get("m_Name")?.to_owned(),
                        layer: get("m_Layer")?.parse()?,
                        tag: get("m_TagString")?.to_owned(),
                        active: get("m_IsActive")? == "1",
                    };
                    s.gos.insert(id, go);
                }
                // Transform / RectTransform (UI parents matter for active-in-hierarchy and paths).
                4 | 224 => {
                    let (r, p, sc) = (
                        flow(get("m_LocalRotation")?)?,
                        flow(get("m_LocalPosition")?)?,
                        flow(get("m_LocalScale")?)?,
                    );
                    let tr = Tr {
                        go: file_id(get("m_GameObject")?)?,
                        rect: class == 224,
                        father: file_id(get("m_Father")?)?,
                        children: kids,
                        pos: DVec3::new(p["x"], p["y"], p["z"]),
                        rot: DQuat::from_xyzw(r["x"], r["y"], r["z"], r["w"]),
                        scale: DVec3::new(sc["x"], sc["y"], sc["z"]),
                    };
                    s.go_tr.insert(tr.go, id);
                    s.trs.insert(id, tr);
                }
                // MeshCollider, BoxCollider, SphereCollider, CapsuleCollider.
                64 | 65 | 135 | 136 => {
                    let box_shape = if class == 65 {
                        let (c, z) = (flow(get("m_Center")?)?, flow(get("m_Size")?)?);
                        Some((
                            DVec3::new(c["x"], c["y"], c["z"]),
                            DVec3::new(z["x"], z["y"], z["z"]),
                        ))
                    } else {
                        None
                    };
                    let round_shape = match class {
                        135 => {
                            let c = flow(get("m_Center")?)?;
                            let r: f64 = get("m_Radius")?.parse()?;
                            Some((DVec3::new(c["x"], c["y"], c["z"]), r, 2.0 * r, 1))
                        }
                        136 => {
                            let c = flow(get("m_Center")?)?;
                            Some((
                                DVec3::new(c["x"], c["y"], c["z"]),
                                get("m_Radius")?.parse()?,
                                get("m_Height")?.parse()?,
                                get("m_Direction")?.parse()?,
                            ))
                        }
                        _ => None,
                    };
                    s.colliders.push(Col {
                        class,
                        go: file_id(get("m_GameObject")?)?,
                        enabled: get("m_Enabled")? == "1",
                        trigger: get("m_IsTrigger")? == "1",
                        box_shape,
                        round_shape,
                        mesh: if class == 64 {
                            Some(mesh_ref(get("m_Mesh")?)?)
                        } else {
                            None
                        },
                        convex: class == 64 && get("m_Convex")? == "1",
                    });
                }
                114 => {
                    if let Some(go) = get("m_GameObject").ok().and_then(|v| file_id(v).ok()) {
                        s.behaviours.insert(id, go);
                        if k.contains_key("IsSceneBuilding") {
                            let fields = BUILDING_KEYS
                                .iter()
                                .filter_map(|&f| Some((f.to_owned(), (*k.get(f)?).to_owned())))
                                .collect();
                            s.buildings.insert(id, Bld { go, fields });
                        }
                    }
                    if let Some(l) = lists.get("_sceneBuildings") {
                        s.scene_buildings = l.iter().map(|v| file_id(v)).collect::<Res<_>>()?;
                    }
                }
                // MeshFilter, MeshRenderer.
                33 => {
                    s.filters
                        .insert(file_id(get("m_GameObject")?)?, mesh_ref(get("m_Mesh")?)?);
                }
                23 => s.renderers.push(Rend {
                    batch: get("subMeshCount")
                        .ok()
                        .and_then(|n| n.parse::<u32>().ok())
                        .filter(|&n| n > 0)
                        .and_then(|n| Some([get("firstSubMesh").ok()?.parse().ok()?, n])),
                    go: file_id(get("m_GameObject")?)?,
                    enabled: get("m_Enabled")? == "1",
                    materials: lists
                        .get("m_Materials")
                        .map(|l| l.iter().filter_map(|v| guid(v)).collect())
                        .unwrap_or_default(),
                }),
                _ => {}
            }
        }
        Ok(s)
    }

    pub(crate) fn tr(&self, t: i64) -> Res<&Tr> {
        self.trs
            .get(&t)
            .ok_or_else(|| format!("dangling Transform &{t}").into())
    }

    pub(crate) fn name(&self, t: i64) -> Res<&str> {
        let go = self.tr(t)?.go;
        Ok(&self
            .gos
            .get(&go)
            .ok_or_else(|| format!("dangling GameObject &{go}"))?
            .name)
    }

    pub(crate) fn children(&self, t: i64) -> Res<&[i64]> {
        Ok(&self.tr(t)?.children)
    }

    /// World (position, rotation, lossy scale) in Unity space: Unity's own parent chain composition.
    /// The position goes through the parents' full rotation-and-scale matrices; the scale is Unity's
    /// `Transform.lossyScale` (the diagonal of `inverse(worldRotation) * worldRotationAndScale`), which is
    /// what a primitive collider gets: a child turned under a parent scaled unevenly (BR_City's island,
    /// `CityMap/Environment/GroundMesh/BR_Island_edited_rework`) is not the product of the local scales.
    pub(crate) fn world(&self, t: i64) -> Res<(DVec3, DQuat, DVec3)> {
        let (p, q, m) = self.world_matrix(t)?;
        let d = DMat3::from_quat(q).transpose() * m;
        Ok((p, q, DVec3::new(d.x_axis.x, d.y_axis.y, d.z_axis.z)))
    }

    /// World position, rotation and rotation-and-scale matrix (`localToWorldMatrix`'s 3x3 part).
    fn world_matrix(&self, t: i64) -> Res<(DVec3, DQuat, DMat3)> {
        let tr = self.tr(t)?;
        let m = DMat3::from_quat(tr.rot) * DMat3::from_diagonal(tr.scale);
        if tr.father == 0 {
            return Ok((tr.pos, tr.rot, m));
        }
        let (pp, pq, pm) = self.world_matrix(tr.father)?;
        Ok((pp + pm * tr.pos, pq * tr.rot, pm * m))
    }

    /// Local position (Unity space) of a Transform.
    pub(crate) fn local_pos(&self, t: i64) -> Res<DVec3> {
        Ok(self.tr(t)?.pos)
    }

    /// The Transform of the only GameObject at hierarchy path `path`.
    pub(crate) fn find(&self, path: &str) -> Res<i64> {
        let mut found = Vec::new();
        for (&go, &t) in &self.go_tr {
            if self.path(go)? == path {
                found.push(t);
            }
        }
        match found[..] {
            [t] => Ok(t),
            _ => Err(format!("{} GameObjects at {path:?}", found.len()).into()),
        }
    }

    /// `activeInHierarchy` of a GameObject.
    pub(crate) fn active(&self, go: i64) -> Res<bool> {
        let mut t = *self
            .go_tr
            .get(&go)
            .ok_or_else(|| format!("GameObject &{go} has no Transform"))?;
        loop {
            let tr = self.tr(t)?;
            if !self.gos.get(&tr.go).is_some_and(|g| g.active) {
                return Ok(false);
            }
            if tr.father == 0 {
                return Ok(true);
            }
            t = tr.father;
        }
    }

    pub(crate) fn path(&self, go: i64) -> Res<String> {
        let mut t = *self
            .go_tr
            .get(&go)
            .ok_or_else(|| format!("GameObject &{go} has no Transform"))?;
        let mut names = vec![self.name(t)?];
        while self.tr(t)?.father != 0 {
            t = self.tr(t)?.father;
            names.push(self.name(t)?);
        }
        names.reverse();
        Ok(names.join("/"))
    }
}

/// `{fileID: 123}` (possibly with `, guid: ...`) -> 123.
fn file_id(v: &str) -> Res<i64> {
    let rest = v
        .split("fileID:")
        .nth(1)
        .ok_or_else(|| format!("no fileID in {v:?}"))?;
    Ok(rest.split([',', '}']).next().unwrap_or("").trim().parse()?)
}

/// `{x: 1, y: -0, z: 2.5}` -> map of numbers.
pub(crate) fn flow(v: &str) -> Res<HashMap<&str, f64>> {
    let inner = v
        .trim()
        .strip_prefix('{')
        .and_then(|v| v.strip_suffix('}'))
        .ok_or_else(|| format!("not a flow map: {v:?}"))?;
    inner
        .split(',')
        .map(|kv| {
            let (k, n) = kv
                .split_once(':')
                .ok_or_else(|| format!("bad entry {kv:?} in {v:?}"))?;
            Ok((k.trim(), n.trim().parse()?))
        })
        .collect()
}
