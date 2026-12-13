// Made by CedarHub. It turns the tables next to it (Assets/CedarHub/Data/*.json) into
// ScriptableObject assets, one per row, and keeps them up to date. It runs by itself when a
// table changes; CedarHub > Import Data Tables does the same by hand.
// An export replaces this file: keep code of your own elsewhere.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using UnityEditor;
using UnityEngine;

namespace CedarHub.Data.Editor
{
    public sealed class CedarHubDataImporter : AssetPostprocessor
    {
        const string Folder = "Assets/CedarHub/Data";

        [Serializable] sealed class Table { public string table; public string type; public Row[] rows; }
        [Serializable] sealed class Row { public string id; public Cell[] cells; }
        [Serializable] sealed class Cell { public string field; public string kind; public string value; }

        // New classes are there only after the scripts were compiled, so look again then.
        [InitializeOnLoadMethod]
        static void AfterCompile() => EditorApplication.delayCall += () => Import(false);

        static void OnPostprocessAllAssets(string[] imported, string[] deleted, string[] moved, string[] movedFrom)
        {
            if (imported.Any(path => path.StartsWith(Folder + "/", StringComparison.Ordinal) && path.EndsWith(".json", StringComparison.Ordinal)))
                EditorApplication.delayCall += () => Import(false);
        }

        [MenuItem("CedarHub/Import Data Tables")]
        static void ImportNow() => Import(true);

        public static void Import(bool tell)
        {
            if (EditorApplication.isCompiling || EditorApplication.isPlayingOrWillChangePlaymode || !AssetDatabase.IsValidFolder(Folder))
                return;
            var tables = new List<(Table table, Type type)>();
            foreach (var path in Directory.GetFiles(Folder, "*.json"))
            {
                var table = JsonUtility.FromJson<Table>(File.ReadAllText(path));
                if (table == null || string.IsNullOrEmpty(table.type) || table.rows == null)
                    continue;
                var type = TypeCache.GetTypesDerivedFrom<ScriptableObject>().FirstOrDefault(t => t.FullName == table.type);
                if (type == null)
                    Debug.LogWarning($"CedarHub: the class {table.type} of the table {table.table} is not compiled yet.");
                else
                    tables.Add((table, type));
            }

            // Every asset first, so that rows can point at each other.
            int made = 0, changed = 0;
            foreach (var (table, type) in tables)
            {
                var folder = $"{Folder}/{table.table}";
                if (!AssetDatabase.IsValidFolder(folder))
                    AssetDatabase.CreateFolder(Folder, table.table);
                foreach (var row in table.rows)
                {
                    var path = $"{folder}/{row.id}.asset";
                    if (AssetDatabase.LoadAssetAtPath(path, type) != null)
                        continue;
                    AssetDatabase.CreateAsset(ScriptableObject.CreateInstance(type), path);
                    made++;
                }
                var known = new HashSet<string>(table.rows.Select(row => row.id));
                foreach (var file in Directory.GetFiles(folder, "*.asset"))
                    if (!known.Contains(Path.GetFileNameWithoutExtension(file)))
                        Debug.LogWarning($"CedarHub: {file} is not in the table {table.table} any more. Delete it when nothing uses it.");
            }
            foreach (var (table, type) in tables)
                foreach (var row in table.rows)
                {
                    var asset = AssetDatabase.LoadAssetAtPath($"{Folder}/{table.table}/{row.id}.asset", type);
                    if (asset == null)
                        continue;
                    var target = new SerializedObject(asset);
                    target.FindProperty("id").stringValue = row.id;
                    foreach (var cell in row.cells)
                    {
                        var property = target.FindProperty(cell.field);
                        if (property != null)
                            Set(property, cell);
                    }
                    if (target.ApplyModifiedPropertiesWithoutUndo())
                        changed++;
                }
            if (made + changed > 0)
                AssetDatabase.SaveAssets();
            if (tell || made + changed > 0)
                Debug.Log($"CedarHub: {tables.Count} table(s) read, {made} asset(s) made, {changed} changed.");
        }

        static void Set(SerializedProperty property, Cell cell)
        {
            switch (cell.kind)
            {
                case "int":
                    property.longValue = long.TryParse(cell.value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var whole) ? whole : 0;
                    break;
                case "float":
                    property.doubleValue = double.TryParse(cell.value, NumberStyles.Float, CultureInfo.InvariantCulture, out var number) ? number : 0;
                    break;
                case "bool":
                    property.boolValue = cell.value == "true";
                    break;
                case "choice":
                    property.enumValueIndex = Math.Max(0, Array.IndexOf(property.enumNames, cell.value));
                    break;
                case "ref":
                    property.objectReferenceValue = cell.value == "" ? null : AssetDatabase.LoadAssetAtPath<ScriptableObject>($"{Folder}/{cell.value}.asset");
                    break;
                case "file":
                    property.objectReferenceValue = cell.value == "" ? null : AssetDatabase.LoadMainAssetAtPath(cell.value);
                    break;
                default:
                    property.stringValue = cell.value;
                    break;
            }
        }
    }
}
