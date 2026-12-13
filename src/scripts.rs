//! C# scripts for Unity to begin with: a template, a name, a namespace.

/// One template. In its text `NAME` is the name that was typed, `VALUE` the second field.
pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    /// The second field, when there is one: its label and what stands in it at first.
    pub second: Option<(&'static str, &'static str)>,
    /// It belongs into a folder called `Editor`.
    pub editor: bool,
    uses: &'static [&'static str],
    body: &'static str,
}

pub const TEMPLATES: [Template; 14] = [
    Template { id: "behaviour", name: "MonoBehaviour", about: "A component with the usual messages.", second: None, editor: false, uses: &["UnityEngine"],
        body: "public sealed class NAME : MonoBehaviour\n{\n    [SerializeField] private float speed = 1f;\n\n    private void Awake()\n    {\n    }\n\n    private void OnEnable()\n    {\n    }\n\n    private void OnDisable()\n    {\n    }\n\n    private void Update()\n    {\n    }\n}" },
    Template { id: "data", name: "ScriptableObject", about: "Data kept as an asset, with a line in the Create menu.", second: Some(("Menu", "Game")), editor: false, uses: &["UnityEngine"],
        body: "[CreateAssetMenu(fileName = \"NAME\", menuName = \"VALUE/NAME\")]\npublic sealed class NAME : ScriptableObject\n{\n    [SerializeField] private string title;\n    [SerializeField, TextArea] private string description;\n\n    public string Title => title;\n    public string Description => description;\n}" },
    Template { id: "singleton", name: "Single manager", about: "One object that lives through scenes and is found by name.", second: None, editor: false, uses: &["UnityEngine"],
        body: "[DefaultExecutionOrder(-100)]\npublic sealed class NAME : MonoBehaviour\n{\n    public static NAME Instance { get; private set; }\n\n    [RuntimeInitializeOnLoadMethod(RuntimeInitializeLoadType.SubsystemRegistration)]\n    private static void Forget() => Instance = null;\n\n    private void Awake()\n    {\n        if (Instance != null && Instance != this)\n        {\n            Destroy(gameObject);\n            return;\n        }\n        Instance = this;\n        DontDestroyOnLoad(gameObject);\n    }\n\n    private void OnDestroy()\n    {\n        if (Instance == this)\n        {\n            Instance = null;\n        }\n    }\n}" },
    Template { id: "states", name: "State machine", about: "States as classes of their own, one active at a time.", second: None, editor: false, uses: &["System", "System.Collections.Generic"],
        body: "public interface INAMEState\n{\n    void Enter();\n    void Tick(float deltaTime);\n    void Exit();\n}\n\npublic sealed class NAME\n{\n    private readonly Dictionary<Type, INAMEState> states = new Dictionary<Type, INAMEState>();\n\n    public INAMEState Current { get; private set; }\n    public event Action<INAMEState> Changed;\n\n    public void Add(INAMEState state) => states[state.GetType()] = state;\n\n    public void Go<T>() where T : INAMEState\n    {\n        if (!states.TryGetValue(typeof(T), out var next))\n        {\n            throw new InvalidOperationException($\"NAME has no state {typeof(T).Name}\");\n        }\n        if (ReferenceEquals(next, Current))\n        {\n            return;\n        }\n        Current?.Exit();\n        Current = next;\n        Current.Enter();\n        Changed?.Invoke(Current);\n    }\n\n    public void Tick(float deltaTime) => Current?.Tick(deltaTime);\n}" },
    Template { id: "event", name: "Event channel", about: "An asset that one object raises and others listen to.", second: Some(("Type of the value", "int")), editor: false, uses: &["System", "UnityEngine"],
        body: "[CreateAssetMenu(fileName = \"NAME\", menuName = \"Events/NAME\")]\npublic sealed class NAME : ScriptableObject\n{\n    private event Action<VALUE> Raised;\n\n    public void Raise(VALUE value) => Raised?.Invoke(value);\n    public void Listen(Action<VALUE> listener) => Raised += listener;\n    public void Forget(Action<VALUE> listener) => Raised -= listener;\n\n    private void OnDisable() => Raised = null;\n}" },
    Template { id: "pool", name: "Object pool", about: "Copies of a prefab that are used again instead of made anew.", second: None, editor: false, uses: &["UnityEngine", "UnityEngine.Pool"],
        body: "public sealed class NAME : MonoBehaviour\n{\n    [SerializeField] private GameObject prefab;\n    [SerializeField, Min(1)] private int size = 16;\n\n    private ObjectPool<GameObject> pool;\n\n    private void Awake()\n    {\n        pool = new ObjectPool<GameObject>(\n            () => Instantiate(prefab, transform),\n            item => item.SetActive(true),\n            item => item.SetActive(false),\n            item => Destroy(item),\n            defaultCapacity: size,\n            maxSize: size * 8);\n    }\n\n    public GameObject Take(Vector3 position, Quaternion rotation)\n    {\n        var item = pool.Get();\n        item.transform.SetPositionAndRotation(position, rotation);\n        return item;\n    }\n\n    public void Give(GameObject item) => pool.Release(item);\n\n    private void OnDestroy() => pool?.Dispose();\n}" },
    Template { id: "save", name: "Saved data", about: "A class written as JSON into the folder of the player's saves.", second: None, editor: false, uses: &["System", "System.IO", "UnityEngine"],
        body: "[Serializable]\npublic sealed class NAME\n{\n    public int version = 1;\n    public string scene;\n    public Vector3 position;\n\n    private static string FilePath => Path.Combine(Application.persistentDataPath, \"NAME.json\");\n\n    public void Save()\n    {\n        // Written beside and moved over, so a crash leaves the last save whole.\n        var part = FilePath + \".part\";\n        File.WriteAllText(part, JsonUtility.ToJson(this, true));\n        File.Copy(part, FilePath, true);\n        File.Delete(part);\n    }\n\n    public static NAME Load() =>\n        File.Exists(FilePath) ? JsonUtility.FromJson<NAME>(File.ReadAllText(FilePath)) : new NAME();\n}" },
    Template { id: "class", name: "Class", about: "Plain C# without Unity.", second: None, editor: false, uses: &[],
        body: "public sealed class NAME\n{\n}" },
    Template { id: "struct", name: "Struct", about: "A small value that Unity can show and save.", second: None, editor: false, uses: &["System"],
        body: "[Serializable]\npublic struct NAME\n{\n    public float value;\n}" },
    Template { id: "interface", name: "Interface", about: "What several classes have in common.", second: None, editor: false, uses: &[],
        body: "public interface NAME\n{\n}" },
    Template { id: "enum", name: "Enum", about: "A list of names with numbers that stay when a name is added.", second: Some(("Names", "None, First, Second")), editor: false, uses: &[],
        body: "public enum NAME\n{\nVALUE\n}" },
    Template { id: "inspector", name: "Custom inspector", about: "An inspector of your own for a component, in UI Toolkit.", second: Some(("Component", "Enemy")), editor: true, uses: &["UnityEditor", "UnityEditor.UIElements", "UnityEngine.UIElements"],
        body: "[CustomEditor(typeof(VALUE))]\npublic sealed class NAME : Editor\n{\n    public override VisualElement CreateInspectorGUI()\n    {\n        var root = new VisualElement();\n        InspectorElement.FillDefaultInspector(root, serializedObject, this);\n        root.Add(new Button(() => EditorGUIUtility.PingObject(target)) { text = \"Show\" });\n        return root;\n    }\n}" },
    Template { id: "window", name: "Editor window", about: "A window of the Unity editor, opened from its menu.", second: Some(("Menu", "Tools")), editor: true, uses: &["UnityEditor", "UnityEngine", "UnityEngine.UIElements"],
        body: "public sealed class NAME : EditorWindow\n{\n    [MenuItem(\"VALUE/NAME\")]\n    private static void Open() => GetWindow<NAME>(\"NAME\").Show();\n\n    private void CreateGUI()\n    {\n        rootVisualElement.Add(new Label(\"NAME\"));\n        rootVisualElement.Add(new Button(() => Debug.Log(\"Pressed\")) { text = \"Press\" });\n    }\n}" },
    Template { id: "test", name: "Test", about: "A test for the Test Runner.", second: None, editor: true, uses: &["System.Collections", "NUnit.Framework", "UnityEngine.TestTools"],
        body: "public sealed class NAME\n{\n    [Test]\n    public void AddsUp()\n    {\n        Assert.That(1 + 1, Is.EqualTo(2));\n    }\n\n    [UnityTest]\n    public IEnumerator WaitsAFrame()\n    {\n        yield return null;\n        Assert.Pass();\n    }\n}" },
];

const WORDS: &str = "abstract as base bool break byte case catch char checked class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach goto if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly ref return sbyte sealed short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using virtual void volatile while";

fn identifier(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_') && text.chars().all(|c| c.is_alphanumeric() || c == '_') && !WORDS.split(' ').any(|w| w == text)
}

/// The file: its name and its text. Says what cannot be a name of C#.
pub fn script(template: &Template, name: &str, space: &str, second: &str) -> Result<(String, String), String> {
    let (name, space, second) = (name.trim(), space.trim(), second.trim());
    if name.is_empty() { return Err("Give the class a name.".to_string()); }
    if !identifier(name) { return Err(format!("\"{name}\" cannot be a name in C#: letters, digits and _, not a digit first, not a word of C#.")); }
    if !space.is_empty() && !space.split('.').all(identifier) { return Err(format!("\"{space}\" cannot be a namespace in C#.")); }
    let value = match template.second {
        None => String::new(),
        Some(_) if template.id == "enum" => {
            let names: Vec<&str> = second.split([',', '\n', ' ']).map(str::trim).filter(|n| !n.is_empty()).collect();
            if let Some(bad) = names.iter().find(|n| !identifier(n)) { return Err(format!("\"{bad}\" cannot be a name in C#.")); }
            names.iter().enumerate().map(|(i, n)| format!("    {n} = {i},")).collect::<Vec<_>>().join("\n")
        }
        Some((label, first)) => {
            let value = if second.is_empty() { first } else { second };
            if value.contains(['"', '\\', '\n', ';', '{', '}']) { return Err(format!("{label}: \"{value}\" holds a character that has no place there.")); }
            value.to_string()
        }
    };
    let body = template.body.replace("NAME", name).replace("VALUE", &value);
    let body = if space.is_empty() { body } else {
        let inner: Vec<String> = body.lines().map(|l| if l.is_empty() { String::new() } else { format!("    {l}") }).collect();
        format!("namespace {space}\n{{\n{}\n}}", inner.join("\n"))
    };
    let uses: String = template.uses.iter().map(|u| format!("using {u};\n")).collect();
    Ok((format!("{name}.cs"), format!("{uses}{}{body}\n", if uses.is_empty() { "" } else { "\n" })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_filled_in_and_names_are_checked() {
        for t in &TEMPLATES {
            let (file, text) = script(t, "Gate", "Cedar.World", t.second.map_or("", |s| s.1)).unwrap();
            assert_eq!(file, "Gate.cs");
            assert!(!text.contains("NAME") && !text.contains("VALUE") && text.contains("Gate") && text.contains("namespace Cedar.World\n{\n"), "{text}");
            assert_eq!(text.matches('{').count(), text.matches('}').count());
        }
        let of = |id: &str| TEMPLATES.iter().find(|t| t.id == id).unwrap();
        assert_eq!(script(of("enum"), "Door", "", "Open, Shut").unwrap().1, "public enum Door\n{\n    Open = 0,\n    Shut = 1,\n}\n");
        assert!(script(of("class"), "1st", "", "").is_err());
        assert!(script(of("class"), "class", "", "").is_err());
        assert!(script(of("class"), "A", "a..b", "").is_err());
        assert!(script(of("window"), "A", "", "x\"y").is_err());
    }

    /// Writes every template into the folder `CEDARHUB_SCRIPTS`, to be compiled in a real Unity.
    #[test]
    #[ignore = "writes files for a check in the real Unity"]
    fn real_unity_scripts() {
        let dir = std::path::PathBuf::from(std::env::var("CEDARHUB_SCRIPTS").unwrap());
        for t in &TEMPLATES {
            let at = if t.editor { dir.join("Editor") } else { dir.clone() };
            std::fs::create_dir_all(&at).unwrap();
            let name = format!("Sample{}", t.name.replace(' ', ""));
            let second = if t.id == "inspector" { "SampleMonoBehaviour" } else { t.second.map_or("", |s| s.1) };
            let (file, text) = script(t, &name, "Cedar", second).unwrap();
            std::fs::write(at.join(file), text).unwrap();
        }
        // What the tools copy as C#: a gradient, a colour, and the lines beside the vectors. The
        // script says in the log when Unity counts another answer.
        use crate::numbers::{Rgba, Said, Writing, between, quaternion, short};
        let gradient = crate::craft::Craft::default().gradient().csharp().unwrap();
        let colour = Rgba::from_bytes([12, 200, 77, 128]);
        let (a, b) = ([4.0, 1.0, 2.0], [2.0, 3.0, -1.0]);
        let v = |v: [f64; 3]| format!("new Vector3({}f, {}f, {}f)", short(v[0], 5), short(v[1], 5), short(v[2], 5));
        let mut lines = String::new();
        for (name, said, code) in between(a, b, 0.5, 1.0) {
            match said {
                Said::Number(n) if !code.is_empty() => lines += &format!("        Same(\"{name}\", Mathf.Abs(({code}) - {}f) < 0.001f);\n", short(n, 5)),
                Said::Vector(p) if !code.is_empty() => lines += &format!("        Same(\"{name}\", Vector3.Distance({code}, {}) < 0.001f);\n", v(p)),
                _ => {}
            }
        }
        let q = quaternion([30.0, 45.0, 60.0]).map(|v| format!("{}f", short(v, 5))).join(", ");
        lines += &format!("        var q = Quaternion.Euler(30f, 45f, 60f);\n        Same(\"Quaternion \" + q.ToString(\"F5\"), Vector4.Distance(new Vector4(q.x, q.y, q.z, q.w), new Vector4({q})) < 0.0001f);\n");
        let text = format!("using UnityEngine;\n\npublic static class Pasted\n{{\n    static void Same(string what, bool same) {{ Debug.Log((same ? \"PASTED OK \" : \"PASTED WRONG \") + what); }}\n    public static void Run()\n    {{\n        {}\n        Same(\"Gradient\", gradient.colorKeys.Length == 2);\n        Same(\"Color\", (Color32){} is Color32 c && c.g == {}.g);\n        Vector3 a = {}, b = {};\n        float t = 0.5f, cell = 1f;\n{lines}    }}\n}}\n", gradient.replace('\n', "\n        "), Writing::CSharp.of(colour), Writing::CSharp32.of(colour), v(a), v(b));
        std::fs::create_dir_all(dir.join("Editor")).unwrap();
        std::fs::write(dir.join("Editor/Pasted.cs"), text).unwrap();
    }
}
