// rusty1v1LOL character bake, output format 1 (docs/port/character.md).
// Source of truth: tools/unity-bake/Rusty1v1Bake.cs; tools/unity-bake/make_kit.py copies it into the kit.
// Menu: Rusty1v1 > Bake character. Batch: -batchmode -executeMethod Rusty1v1Bake.Run -quit
// Menu: Rusty1v1 > Bake Violet skins (the VIOLET skin pack's own rig, avatar and idle/run/crouch clips,
// docs/port/skins.md). Batch: -executeMethod Rusty1v1Bake.RunViolet
// Written for Unity 2022.3.53f1; output is raw Unity space, converted later by tools/charbake.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEngine;

public static class Rusty1v1Bake
{
    private const int FormatVersion = 1;
    private const int Fps = 30;
    // What is baked: the default skin (Run) or the Violet skin pack (RunViolet); set by Configure.
    private static string PrefabPath;
    private static string AvatarPath;
    private const string ControllerPath = "Assets/AnimatorController/PlayerAnimator.controller";
    private const string ClipFolder = "Assets/AnimationClip";
    // The avatar's bone paths start below this object, so it carries the Animator. null: the prefab's root.
    private static string RigName;
    // The renderers of the skin (its PlayerSkinPart: the body and its face), relative to the rig.
    private static string[] RendererPaths;
    // The scale the game gives the rig (PolyPlayer's root scale); 0: the prefab's own.
    private static float PlayerScale;

    private static void Configure(bool violet)
    {
        if (!violet)
        {
            PrefabPath = "Assets/Resources/PolyPlayer.prefab";
            AvatarPath = "Assets/Avatar/QuickAvatar.asset";
            RigName = "QUICK";
            RendererPaths = new[]
            {
                "SM_Chr_Quick_01",
                "Root/Hips/Spine_01/Spine_02/Spine_03/Neck/Head/SM_Chr_QuickFace_01",
            };
            PlayerScale = 0f;
            return;
        }
        PrefabPath = "Assets/Prefabs/SkinPacks/VIOLET.prefab";
        AvatarPath = "Assets/Avatar/VioletAvatar.asset";
        RigName = null;
        RendererPaths = new[]
        {
            "SM_Chr_Violet_01",
            "Root/Hips/Spine_01/Spine_02/Spine_03/Neck/Head/SM_Chr_VioletFace_01",
        };
        PlayerScale = 0.95f;
    }

    // JSON shape of character.json; JsonUtility writes the fields in this order.
    [Serializable]
    private class BakeFile
    {
        public int format_version;
        public string unity_version;
        public int fps;
        public string character;
        public float[] player_scale;
        public List<NodeInfo> nodes = new List<NodeInfo>();
        public List<MaterialInfo> materials = new List<MaterialInfo>();
        public List<MeshInfo> meshes = new List<MeshInfo>();
        public List<ClipInfo> clips = new List<ClipInfo>();
    }

    [Serializable]
    private class NodeInfo
    {
        public string name;
        public int parent;
        public float[] position;
        public float[] rotation;
        public float[] scale;
    }

    [Serializable]
    private class MaterialInfo
    {
        public string name;
        public float[] base_color;
        public string base_texture;
        public bool alpha_blend;
        public List<TextureInfo> textures = new List<TextureInfo>();
    }

    [Serializable]
    private class TextureInfo
    {
        public string property;
        public string file;
        public float[] scale;
        public float[] offset;
    }

    [Serializable]
    private class MeshInfo
    {
        public string name;
        public bool skinned;
        public int node;
        public int vertex_count;
        public string positions;
        public string normals;
        public string tangents;
        public string uvs;
        public int[] joints;
        public string bind_poses;
        public string bone_indices;
        public string bone_weights;
        public List<SubMeshInfo> submeshes = new List<SubMeshInfo>();
    }

    [Serializable]
    private class SubMeshInfo
    {
        public int material;
        public int index_count;
        public string indices;
    }

    [Serializable]
    private class ClipInfo
    {
        public string name;
        public string clip_name;
        public float length;
        public float frame_rate;
        public bool loop;
        public bool human;
        public int frames;
        public bool root_motion;
        public int animated_nodes;
        public string data;
    }

    private class BakeLog
    {
        private readonly StringBuilder text = new StringBuilder();
        public int Warnings;
        public string Text { get { return text.ToString(); } }

        public void Line(string line)
        {
            text.Append(line).Append('\n');
            Debug.Log(line);
        }

        public void Warn(string line)
        {
            Warnings++;
            text.Append("WARNING: ").Append(line).Append('\n');
            Debug.LogWarning(line);
        }
    }

    [MenuItem("Rusty1v1/Bake character")]
    public static void Run()
    {
        Configure(false);
        RunBake("BakeOutput");
    }

    [MenuItem("Rusty1v1/Bake Violet skins")]
    public static void RunViolet()
    {
        Configure(true);
        RunBake("BakeOutputViolet");
    }

    private static void RunBake(string folder)
    {
        string output = Path.GetFullPath(Path.Combine(Application.dataPath, "..", folder));
        var log = new BakeLog();
        bool ok = false;
        try
        {
            Bake(output, log);
            ok = true;
            log.Line("BAKE OK, " + log.Warnings + " warning(s)");
        }
        catch (Exception e)
        {
            log.Line("ERROR: " + e);
            log.Line("BAKE FAILED: " + e.Message.Replace('\n', ' ')); // kept last: the one line to check
            Debug.LogException(e);
        }
        Directory.CreateDirectory(output);
        File.WriteAllText(Path.Combine(output, "bake_log.txt"), log.Text, new UTF8Encoding(false));
        if (Application.isBatchMode)
        {
            if (!ok) EditorApplication.Exit(1);
            return;
        }
        string message = ok
            ? "Done with " + log.Warnings + " warning(s).\n\nCopy this folder to the server:\n" + output
            : "The bake FAILED. See bake_log.txt in\n" + output;
        EditorUtility.DisplayDialog("Rusty1v1 bake", message, "OK");
        EditorUtility.RevealInFinder(Path.Combine(output, "bake_log.txt"));
    }

    private static void Bake(string output, BakeLog log)
    {
        if (AnimationMode.InAnimationMode()) AnimationMode.StopAnimationMode();
        if (Directory.Exists(output)) Directory.Delete(output, true);
        Directory.CreateDirectory(Path.Combine(output, "textures"));
        log.Line("rusty1v1 character bake, format " + FormatVersion + ", Unity " + Application.unityVersion);

        GameObject prefab = Load<GameObject>(PrefabPath);
        Avatar avatar = Load<Avatar>(AvatarPath);
        Require(avatar.isValid && avatar.isHuman, AvatarPath + " is not a valid humanoid avatar");

        GameObject player = UnityEngine.Object.Instantiate(prefab);
        GameObject rig = null;
        try
        {
            Transform quick = RigName == null ? player.transform : player.transform.Find(RigName);
            Require(quick != null, "no " + RigName + " object in " + PrefabPath);
            var bake = new BakeFile
            {
                format_version = FormatVersion,
                unity_version = Application.unityVersion,
                fps = Fps,
                character = "PolyPlayer",
                player_scale = Floats(PlayerScale > 0f ? Vector3.one * PlayerScale : player.transform.localScale),
            };
            quick.SetParent(null, false);
            rig = quick.gameObject;
            rig.SetActive(true);
            rig.transform.localPosition = Vector3.zero;
            rig.transform.localRotation = Quaternion.identity;

            Animator animator = rig.GetComponent<Animator>();
            if (animator == null) animator = rig.AddComponent<Animator>();
            animator.runtimeAnimatorController = null;
            animator.avatar = avatar;
            animator.applyRootMotion = true; // root motion moves the rig, the bones stay in place
            animator.cullingMode = AnimatorCullingMode.AlwaysAnimate;
            animator.Rebind();

            // Nodes: the rig, then everything under Root, parents before children.
            Transform skeleton = rig.transform.Find("Root");
            Require(skeleton != null, "no Root under " + rig.name);
            var nodes = new List<Transform> { rig.transform };
            Collect(skeleton, nodes);
            var index = new Dictionary<Transform, int>();
            for (int i = 0; i < nodes.Count; i++) index[nodes[i]] = i;
            foreach (Transform node in nodes)
            {
                bake.nodes.Add(new NodeInfo
                {
                    name = node.name,
                    parent = node == rig.transform ? -1 : index[node.parent],
                    position = Floats(node.localPosition),
                    rotation = Floats(node.localRotation),
                    scale = Floats(node.localScale),
                });
            }

            Transform hips = rig.transform.Find("Root/Hips");
            Require(hips != null, "no Root/Hips under " + rig.name);
            int mapped = 0;
            for (int bone = 0; bone < (int)HumanBodyBones.LastBone; bone++)
                if (animator.GetBoneTransform((HumanBodyBones)bone) != null) mapped++;
            log.Line("nodes: " + nodes.Count + ", humanoid bones mapped: " + mapped + ", player scale: " + bake.player_scale[0].ToString(CultureInfo.InvariantCulture));
            if (!animator.isHuman || animator.GetBoneTransform(HumanBodyBones.Hips) != hips)
                log.Warn("the Animator does not report " + AvatarPath + " bound to Root/Hips; check that the clips move bones below");

            WriteMeshes(output, rig.transform, index, bake, log);
            SampleClips(output, rig, nodes, hips, bake, log);

            // Written last: a failed bake leaves no character.json for the converter to pick up.
            File.WriteAllText(Path.Combine(output, "character.json"), JsonUtility.ToJson(bake, true) + "\n", new UTF8Encoding(false));
        }
        finally
        {
            if (rig != null) UnityEngine.Object.DestroyImmediate(rig);
            UnityEngine.Object.DestroyImmediate(player);
        }
    }

    private static void WriteMeshes(string output, Transform rig, Dictionary<Transform, int> index, BakeFile bake, BakeLog log)
    {
        var materials = new List<Material>();
        var textureFiles = new Dictionary<string, string>(); // asset path -> file in the output
        for (int m = 0; m < RendererPaths.Length; m++)
        {
            Transform holder = rig.Find(RendererPaths[m]);
            Require(holder != null, "no " + RendererPaths[m] + " under " + rig.name);
            var skin = holder.GetComponent<SkinnedMeshRenderer>();
            Mesh mesh;
            Material[] shared;
            if (skin != null)
            {
                mesh = skin.sharedMesh;
                shared = skin.sharedMaterials;
            }
            else
            {
                var filter = holder.GetComponent<MeshFilter>();
                var renderer = holder.GetComponent<MeshRenderer>();
                Require(filter != null && renderer != null, holder.name + " has no mesh");
                mesh = filter.sharedMesh;
                shared = renderer.sharedMaterials;
            }
            Require(mesh != null, holder.name + ": mesh asset is missing");
            Require(mesh.isReadable, holder.name + ": mesh is not readable (the kit sets m_IsReadable: 1)");
            int count = mesh.vertexCount;
            string prefix = "mesh" + m + "_";
            var info = new MeshInfo
            {
                name = holder.name,
                skinned = skin != null,
                node = skin != null ? -1 : index[holder],
                vertex_count = count,
                tangents = "",
                uvs = "",
                joints = new int[0],
                bind_poses = "",
                bone_indices = "",
                bone_weights = "",
            };

            Vector3[] normals = mesh.normals;
            Require(normals.Length == count, holder.name + ": mesh has no normals");
            info.positions = WriteFloats(output, prefix + "positions.bin", mesh.vertices.SelectMany(v => Floats(v)));
            info.normals = WriteFloats(output, prefix + "normals.bin", normals.SelectMany(v => Floats(v)));
            Vector4[] tangents = mesh.tangents;
            if (tangents.Length == count)
                info.tangents = WriteFloats(output, prefix + "tangents.bin", tangents.SelectMany(v => new[] { v.x, v.y, v.z, v.w }));
            Vector2[] uv = mesh.uv;
            if (uv.Length == count)
                info.uvs = WriteFloats(output, prefix + "uvs.bin", uv.SelectMany(v => new[] { v.x, v.y }));

            if (skin != null)
            {
                Transform[] bones = skin.bones;
                Matrix4x4[] bind = mesh.bindposes;
                BoneWeight[] weights = mesh.boneWeights;
                Require(bind.Length == bones.Length, holder.name + ": " + bind.Length + " bind poses for " + bones.Length + " bones");
                Require(weights.Length == count, holder.name + ": mesh has no bone weights");
                info.joints = new int[bones.Length];
                for (int b = 0; b < bones.Length; b++)
                {
                    Require(bones[b] != null && index.ContainsKey(bones[b]), holder.name + ": bone " + b + " is not under Root");
                    info.joints[b] = index[bones[b]];
                }
                // Row-major: m00 m01 m02 m03 m10 ...
                info.bind_poses = WriteFloats(output, prefix + "bindposes.bin", bind.SelectMany(p => new[]
                    { p.m00, p.m01, p.m02, p.m03, p.m10, p.m11, p.m12, p.m13, p.m20, p.m21, p.m22, p.m23, p.m30, p.m31, p.m32, p.m33 }));
                info.bone_indices = prefix + "boneindices.bin";
                using (var writer = new BinaryWriter(File.Create(Path.Combine(output, info.bone_indices))))
                {
                    foreach (BoneWeight w in weights)
                    {
                        writer.Write((ushort)w.boneIndex0);
                        writer.Write((ushort)w.boneIndex1);
                        writer.Write((ushort)w.boneIndex2);
                        writer.Write((ushort)w.boneIndex3);
                    }
                }
                info.bone_weights = WriteFloats(output, prefix + "boneweights.bin",
                    weights.SelectMany(w => new[] { w.weight0, w.weight1, w.weight2, w.weight3 }));
            }

            Require(shared.Length > 0, holder.name + ": no material");
            if (shared.Length != mesh.subMeshCount)
                log.Warn(holder.name + ": " + shared.Length + " materials for " + mesh.subMeshCount + " submeshes");
            for (int s = 0; s < mesh.subMeshCount; s++)
            {
                Require(mesh.GetTopology(s) == MeshTopology.Triangles, holder.name + ": submesh " + s + " is not triangles");
                Material material = shared[Math.Min(s, shared.Length - 1)];
                Require(material != null, holder.name + ": material asset is missing");
                if (!materials.Contains(material))
                {
                    materials.Add(material);
                    bake.materials.Add(Describe(material, output, textureFiles, log));
                }
                int[] triangles = mesh.GetTriangles(s);
                string file = prefix + "sub" + s + ".bin";
                using (var writer = new BinaryWriter(File.Create(Path.Combine(output, file))))
                    foreach (int i in triangles) writer.Write((uint)i);
                info.submeshes.Add(new SubMeshInfo { material = materials.IndexOf(material), index_count = triangles.Length, indices = file });
            }
            bake.meshes.Add(info);
            log.Line("mesh " + info.name + ": " + count + " vertices, " + mesh.subMeshCount + " submesh(es), " + info.joints.Length + " joints");
        }
    }

    // Shaders are not in the kit, so colours and textures are read from the saved material properties.
    private static MaterialInfo Describe(Material material, string output, Dictionary<string, string> textureFiles, BakeLog log)
    {
        var info = new MaterialInfo { name = material.name, base_color = new[] { 1f, 1f, 1f, 1f }, base_texture = "" };
        var serialized = new SerializedObject(material);
        SerializedProperty queue = serialized.FindProperty("m_CustomRenderQueue");
        info.alpha_blend = queue != null && queue.intValue >= 3000;

        SerializedProperty colors = serialized.FindProperty("m_SavedProperties.m_Colors");
        foreach (string wanted in new[] { "_Color", "_BaseColor" })
        {
            for (int i = 0; colors != null && i < colors.arraySize; i++)
            {
                SerializedProperty entry = colors.GetArrayElementAtIndex(i);
                if (entry.FindPropertyRelative("first").stringValue != wanted) continue;
                Color c = entry.FindPropertyRelative("second").colorValue;
                info.base_color = new[] { c.r, c.g, c.b, c.a };
            }
        }

        SerializedProperty textures = serialized.FindProperty("m_SavedProperties.m_TexEnvs");
        for (int i = 0; textures != null && i < textures.arraySize; i++)
        {
            SerializedProperty entry = textures.GetArrayElementAtIndex(i);
            var texture = entry.FindPropertyRelative("second.m_Texture").objectReferenceValue as Texture;
            if (texture == null) continue;
            string asset = AssetDatabase.GetAssetPath(texture);
            if (string.IsNullOrEmpty(asset) || !asset.StartsWith("Assets/", StringComparison.Ordinal))
            {
                log.Warn("material " + material.name + ": texture " + texture.name + " is not a project asset");
                continue;
            }
            string file;
            if (!textureFiles.TryGetValue(asset, out file))
            {
                file = "textures/" + Path.GetFileName(asset);
                if (textureFiles.ContainsValue(file)) file = "textures/" + textureFiles.Count + "_" + Path.GetFileName(asset);
                File.Copy(Path.GetFullPath(Path.Combine(Application.dataPath, "..", asset)), Path.Combine(output, file), true);
                textureFiles[asset] = file;
            }
            info.textures.Add(new TextureInfo
            {
                property = entry.FindPropertyRelative("first").stringValue,
                file = file,
                scale = Floats(entry.FindPropertyRelative("second.m_Scale").vector2Value),
                offset = Floats(entry.FindPropertyRelative("second.m_Offset").vector2Value),
            });
        }
        foreach (string wanted in new[] { "_BaseMap", "_MainTex" })
        {
            TextureInfo found = info.textures.Find(t => t.property == wanted);
            if (found != null)
            {
                info.base_texture = found.file;
                break;
            }
        }
        if (info.base_texture == "") log.Warn("material " + material.name + ": no base colour texture found");
        log.Line("material " + info.name + ": base texture " + info.base_texture + ", textures " + info.textures.Count + (info.alpha_blend ? ", alpha blended" : ""));
        return info;
    }

    private static void SampleClips(string output, GameObject rig, List<Transform> nodes, Transform hips, BakeFile bake, BakeLog log)
    {
        List<string> paths = AssetDatabase.FindAssets("t:AnimationClip", new[] { ClipFolder })
            .Select(guid => AssetDatabase.GUIDToAssetPath(guid))
            .Distinct()
            .OrderBy(path => path, StringComparer.Ordinal)
            .ToList();
        Require(paths.Count > 0, "no clips in " + ClipFolder);
        var controller = AssetDatabase.LoadAssetAtPath<RuntimeAnimatorController>(ControllerPath);
        if (controller == null)
        {
            log.Warn("cannot load " + ControllerPath + " to cross-check the clip list");
        }
        else
        {
            List<string> used = controller.animationClips.Select(c => AssetDatabase.GetAssetPath(c)).Distinct().ToList();
            log.Line("clips in " + ClipFolder + ": " + paths.Count + ", referenced by the controller: " + used.Count);
            foreach (string missing in used.Except(paths).OrderBy(p => p, StringComparer.Ordinal))
                log.Warn("the controller uses " + missing + " which is not in " + ClipFolder);
        }

        var restPositions = nodes.Select(n => n.localPosition).ToArray();
        var restRotations = nodes.Select(n => n.localRotation).ToArray();
        var restScales = nodes.Select(n => n.localScale).ToArray();
        Action rest = () =>
        {
            for (int i = 0; i < nodes.Count; i++)
            {
                nodes[i].localPosition = restPositions[i];
                nodes[i].localRotation = restRotations[i];
                nodes[i].localScale = restScales[i];
            }
        };

        int totalFrames = 0;
        int animatingClips = 0;
        AnimationMode.StartAnimationMode();
        try
        {
            for (int c = 0; c < paths.Count; c++)
            {
                AnimationClip clip = Load<AnimationClip>(paths[c]);
                string name = Path.GetFileNameWithoutExtension(paths[c]);
                float[] times = SampleTimes(clip.length);
                var pose = new List<float>(times.Length * nodes.Count * 10);
                var root = new List<float>(times.Length * 7);
                // The prefab's rest pose is not the avatar's, so only change within the clip shows that
                // it animates. The hips do not count: the body can travel without any muscle moving.
                var first = new Quaternion[nodes.Count];
                var animated = new HashSet<int>();
                float rootDistance = 0f;
                bool rootMoves = false;
                Vector3 hipsStart = Vector3.zero;
                float drift = 0f;
                for (int f = 0; f < times.Length; f++)
                {
                    rest();
                    AnimationMode.BeginSampling();
                    AnimationMode.SampleAnimationClip(rig, clip, times[f]);
                    AnimationMode.EndSampling();

                    Transform r = nodes[0];
                    root.AddRange(Floats(r.localPosition));
                    root.AddRange(Floats(r.localRotation));
                    rootDistance = Mathf.Max(rootDistance, r.localPosition.magnitude);
                    if (r.localPosition.magnitude > 0.001f || Quaternion.Angle(Quaternion.identity, r.localRotation) > 0.1f)
                        rootMoves = true;
                    Vector3 hipsInRig = r.InverseTransformPoint(hips.position);
                    if (f == 0) hipsStart = hipsInRig;
                    // The furthest point: a looping clip may end where it began.
                    drift = Mathf.Max(drift, new Vector2(hipsInRig.x - hipsStart.x, hipsInRig.z - hipsStart.z).magnitude);

                    for (int i = 0; i < nodes.Count; i++)
                    {
                        // Node 0 is the rig: its motion is the root track, its pose stays at rest.
                        Vector3 p = i == 0 ? restPositions[0] : nodes[i].localPosition;
                        Quaternion q = i == 0 ? restRotations[0] : nodes[i].localRotation;
                        Vector3 s = i == 0 ? restScales[0] : nodes[i].localScale;
                        pose.AddRange(Floats(p));
                        pose.AddRange(Floats(q));
                        pose.AddRange(Floats(s));
                        if (f == 0) first[i] = q;
                        else if (i > 0 && nodes[i] != hips && Quaternion.Angle(q, first[i]) > 0.5f) animated.Add(i);
                    }
                }
                string file = "clip" + c.ToString("D3", CultureInfo.InvariantCulture) + ".bin";
                WriteFloats(output, file, times.Concat(pose).Concat(root));
                bool loop = AnimationUtility.GetAnimationClipSettings(clip).loopTime;
                bake.clips.Add(new ClipInfo
                {
                    name = name,
                    clip_name = clip.name,
                    length = clip.length,
                    frame_rate = clip.frameRate,
                    loop = loop,
                    human = clip.humanMotion,
                    frames = times.Length,
                    root_motion = rootMoves,
                    animated_nodes = animated.Count,
                    data = file,
                });
                totalFrames += times.Length;
                if (animated.Count > 0) animatingClips++;
                log.Line(string.Format(CultureInfo.InvariantCulture,
                    "clip {0:D3} {1}: {2} frames, {3:F3} s{4}, {5} nodes animate, root motion {6:F2} m, hips travel {7:F2} m",
                    c, name, times.Length, clip.length, loop ? ", loops" : "", animated.Count, rootDistance, drift));
                if (!clip.humanMotion) log.Warn(name + " was not imported as a humanoid clip");
                // The game's static poses are all shorter than this.
                if (animated.Count == 0 && clip.length > 0.2f) log.Warn(name + " does not change over its length");
                if (!rootMoves && drift > 0.5f) log.Warn(name + " moves the hips " + drift.ToString("F2", CultureInfo.InvariantCulture) + " m without root motion");
            }
        }
        finally
        {
            AnimationMode.StopAnimationMode();
            rest();
        }
        log.Line("clips: " + bake.clips.Count + ", frames: " + totalFrames + " at " + Fps + " fps, clips that animate the skeleton: " + animatingClips);
        Require(animatingClips > 0, "no clip animates the skeleton: the humanoid retargeting did not work");
    }

    // Every 1/30 s from 0, plus the clip's last instant.
    private static float[] SampleTimes(float length)
    {
        if (length <= 0.0001f) return new[] { 0f };
        var times = new List<float>();
        for (int k = 0; k / (float)Fps < length - 0.0001f; k++) times.Add(k / (float)Fps);
        times.Add(length);
        return times.ToArray();
    }

    private static void Collect(Transform node, List<Transform> into)
    {
        into.Add(node);
        for (int i = 0; i < node.childCount; i++) Collect(node.GetChild(i), into);
    }

    private static string WriteFloats(string folder, string file, IEnumerable<float> values)
    {
        using (var writer = new BinaryWriter(File.Create(Path.Combine(folder, file))))
        {
            foreach (float v in values)
            {
                if (float.IsNaN(v) || float.IsInfinity(v)) throw new InvalidOperationException("non-finite value in " + file);
                writer.Write(v); // BinaryWriter is little-endian on every platform
            }
        }
        return file;
    }

    private static float[] Floats(Vector2 v) { return new[] { v.x, v.y }; }
    private static float[] Floats(Vector3 v) { return new[] { v.x, v.y, v.z }; }
    private static float[] Floats(Quaternion q) { return new[] { q.x, q.y, q.z, q.w }; }

    private static T Load<T>(string path) where T : UnityEngine.Object
    {
        T asset = AssetDatabase.LoadAssetAtPath<T>(path);
        Require(asset != null, "missing asset " + path);
        return asset;
    }

    private static void Require(bool condition, string message)
    {
        if (!condition) throw new InvalidOperationException(message);
    }
}
