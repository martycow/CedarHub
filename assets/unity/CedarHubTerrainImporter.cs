// Made by CedarHub. It turns the heights of world maps (Assets/CedarHub/Terrain/*.json with a
// .raw file beside each) into TerrainData assets and keeps them up to date. Only heights and
// size are set: layers, trees and grass painted in Unity stay. Heights changed in Unity are
// never replaced on their own.
// An export replaces this file: keep code of your own elsewhere.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using UnityEditor;
using UnityEditor.SceneManagement;
using UnityEngine;
using UnityEngine.Rendering;
using UnityEngine.SceneManagement;

namespace CedarHub.Maps.Editor
{
    public sealed class CedarHubTerrainImporter : AssetPostprocessor
    {
        const string Folder = "Assets/CedarHub/Terrain";
        const string Back = Folder + "/From Unity";
        const string Mark = "cedarhub:";

        // Metres. The first row of the .raw file is the south edge, 16 bits a height, low byte first.
        [Serializable]
        sealed class Info
        {
            public string map;
            public string id;
            public int resolution;
            public float width;
            public float length;
            public float lowest;
            public float highest;
        }

        [InitializeOnLoadMethod]
        static void AfterCompile() => EditorApplication.delayCall += () => Import(false);

        static void OnPostprocessAllAssets(string[] imported, string[] deleted, string[] moved, string[] movedFrom)
        {
            if (imported.Any(path => Path.GetDirectoryName(path)?.Replace('\\', '/') == Folder && (path.EndsWith(".json", StringComparison.Ordinal) || path.EndsWith(".raw", StringComparison.Ordinal))))
                EditorApplication.delayCall += () => Import(false);
        }

        [MenuItem("CedarHub/Terrain/Take Heights from CedarHub Again")]
        static void Again()
        {
            if (EditorUtility.DisplayDialog("CedarHub", "Take the heights of every map from CedarHub again? Heights sculpted in Unity are replaced. Layers, trees and grass stay.", "Replace heights", "Cancel"))
                Import(true);
        }

        /// Makes and updates the assets. With `replace` also those sculpted in Unity.
        public static void Import(bool replace)
        {
            if (EditorApplication.isCompiling || EditorApplication.isPlayingOrWillChangePlaymode || !AssetDatabase.IsValidFolder(Folder))
                return;
            foreach (var (path, info, raw) in Maps())
            {
                var source = Hash(raw, JsonUtility.ToJson(info));
                var data = AssetDatabase.LoadAssetAtPath<TerrainData>(path);
                if (data != null && !replace)
                {
                    var known = Known(path);
                    if (known.source == source)
                        continue;
                    if (known.heights != Heights(data))
                    {
                        Debug.LogWarning($"CedarHub: {path} was sculpted in Unity, so the new heights of the map were not taken. CedarHub > Terrain > Take Heights from CedarHub Again replaces them.", data);
                        continue;
                    }
                }
                var made = data == null;
                if (made)
                    data = new TerrainData { name = info.map };
                else
                    Undo.RegisterCompleteObjectUndo(data, "Heights from CedarHub");
                // The resolution changes the size, so it comes first.
                if (data.heightmapResolution != info.resolution)
                    data.heightmapResolution = info.resolution;
                data.size = new Vector3(info.width, info.highest - info.lowest, info.length);
                var heights = new float[info.resolution, info.resolution];
                for (int z = 0, at = 0; z < info.resolution; z++)
                    for (var x = 0; x < info.resolution; x++, at += 2)
                        heights[z, x] = (raw[at] | raw[at + 1] << 8) / 65535f;
                data.SetHeights(0, 0, heights);
                if (made)
                    AssetDatabase.CreateAsset(data, path);
                EditorUtility.SetDirty(data);
                AssetDatabase.SaveAssetIfDirty(data);
                var importer = AssetImporter.GetAtPath(path);
                importer.userData = $"{Mark}{source}:{Heights(data)}";
                EditorUtility.SetDirty(importer);
                AssetDatabase.WriteImportSettingsIfDirty(path);
                Debug.Log($"CedarHub: {path} {(made ? "was made" : "has the new heights")}.", data);
            }
        }

        /// Puts a Terrain for every map that has none into the open scene, with the sea at height 0.
        [MenuItem("CedarHub/Terrain/Place in the Open Scene")]
        public static void Place()
        {
            Import(false);
            var there = UnityEngine.Object.FindObjectsByType<Terrain>(FindObjectsInactive.Include).Select(t => t.terrainData).ToList();
            foreach (var (path, info, _) in Maps())
            {
                var data = AssetDatabase.LoadAssetAtPath<TerrainData>(path);
                if (data == null || there.Contains(data))
                    continue;
                var ground = Terrain.CreateTerrainGameObject(data);
                ground.name = info.map;
                ground.transform.position = new Vector3(0, info.lowest, 0);
                var terrain = ground.GetComponent<Terrain>();
                var pipeline = GraphicsSettings.currentRenderPipeline;
                if (terrain.materialTemplate == null && pipeline != null)
                    terrain.materialTemplate = pipeline.defaultTerrainMaterial;
                Undo.RegisterCreatedObjectUndo(ground, "Place a map of CedarHub");
                Selection.activeGameObject = ground;
                EditorSceneManager.MarkSceneDirty(SceneManager.GetActiveScene());
            }
        }

        [MenuItem("CedarHub/Terrain/Send Selected Terrain to CedarHub", true)]
        static bool CanSend() => Selection.activeGameObject != null && Selection.activeGameObject.TryGetComponent<Terrain>(out var t) && t.terrainData != null;

        [MenuItem("CedarHub/Terrain/Send Selected Terrain to CedarHub")]
        static void Send() => Send(Selection.activeGameObject.GetComponent<Terrain>());

        /// Writes the heights of a terrain into `From Unity`, where CedarHub can take them in.
        public static void Send(Terrain terrain)
        {
            var data = terrain.terrainData;
            var low = terrain.transform.position.y;
            var info = new Info { map = terrain.name, id = "", resolution = data.heightmapResolution, width = data.size.x, length = data.size.z, lowest = low, highest = low + data.size.y };
            var heights = data.GetHeights(0, 0, info.resolution, info.resolution);
            var raw = new byte[info.resolution * info.resolution * 2];
            for (int z = 0, at = 0; z < info.resolution; z++)
                for (var x = 0; x < info.resolution; x++, at += 2)
                {
                    var value = (ushort)Mathf.Clamp(Mathf.RoundToInt(heights[z, x] * 65535f), 0, 65535);
                    raw[at] = (byte)value;
                    raw[at + 1] = (byte)(value >> 8);
                }
            var name = string.Concat(terrain.name.Select(c => Path.GetInvalidFileNameChars().Contains(c) || "/\\:*?\"<>|".Contains(c) ? '-' : c));
            Directory.CreateDirectory(Back);
            File.WriteAllBytes($"{Back}/{name}.raw", raw);
            File.WriteAllText($"{Back}/{name}.json", JsonUtility.ToJson(info, true));
            AssetDatabase.Refresh();
            Debug.Log($"CedarHub: {Back}/{name}.raw was written. In CedarHub: World Maps, Relief, Take heights from a file.");
        }

        static List<(string path, Info info, byte[] raw)> Maps()
        {
            var maps = new List<(string, Info, byte[])>();
            foreach (var file in Directory.GetFiles(Folder, "*.json"))
            {
                var name = Path.GetFileNameWithoutExtension(file);
                try
                {
                    var info = JsonUtility.FromJson<Info>(File.ReadAllText(file));
                    var raw = File.ReadAllBytes($"{Folder}/{name}.raw");
                    var side = info.resolution;
                    if (side < 33 || side > 4097 || !Mathf.IsPowerOfTwo(side - 1) || raw.Length != side * side * 2 || !(info.width > 0) || !(info.length > 0) || !(info.highest > info.lowest))
                        throw new InvalidDataException("the size of the heights and their description do not fit");
                    maps.Add(($"{Folder}/{name}.asset", info, raw));
                }
                catch (Exception e) when (e is IOException || e is ArgumentException)
                {
                    Debug.LogWarning($"CedarHub: {file} was passed over: {e.Message}");
                }
            }
            return maps;
        }

        // What the asset was made from, and its heights right after: kept in its .meta file.
        static (string source, string heights) Known(string path)
        {
            var parts = (AssetImporter.GetAtPath(path)?.userData ?? "").Split(':');
            return parts.Length == 3 && parts[0] + ":" == Mark ? (parts[1], parts[2]) : ("", "");
        }

        static string Heights(TerrainData data)
        {
            var side = data.heightmapResolution;
            var heights = data.GetHeights(0, 0, side, side);
            var bytes = new byte[side * side * 4];
            Buffer.BlockCopy(heights, 0, bytes, 0, bytes.Length);
            return Hash(bytes, "");
        }

        static string Hash(byte[] bytes, string more)
        {
            using var sha = System.Security.Cryptography.SHA1.Create();
            var tail = Encoding.UTF8.GetBytes(more);
            sha.TransformBlock(bytes, 0, bytes.Length, null, 0);
            sha.TransformFinalBlock(tail, 0, tail.Length);
            return string.Concat(sha.Hash.Select(b => b.ToString("x2", CultureInfo.InvariantCulture)));
        }
    }
}
