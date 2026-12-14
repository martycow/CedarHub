//! What uses what inside the Unity project, read from its files: the ids (GUID) of the `.meta`
//! files and the places that name them. Only reads; Unity is not started or asked.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::unity;
use crate::workspace::Root;

/// Files up to this size are read for the ids they name.
const READ: u64 = 64 * 1024 * 1024;
/// Entries of the project and of its packages that are walked at most.
const ENTRIES: usize = 50_000;
const PACKAGE_ENTRIES: usize = 400_000;

/// Files Unity writes as text, or that are text themselves, and that can name others.
const NAMING: [&str; 33] = ["unity", "prefab", "asset", "mat", "controller", "overridecontroller", "anim", "playable", "mask", "physicmaterial", "physicsmaterial", "physicsmaterial2d", "rendertexture", "lighting", "mixer", "spriteatlas", "spriteatlasv2", "terrainlayer", "fontsettings", "flare", "guiskin", "preset", "signal", "brush", "asmdef", "asmref", "shadergraph", "shadersubgraph", "vfx", "vfxoperator", "uxml", "uss", "tss"];
/// What code, other shaders or people use by name: nothing in the files tells whether they do.
const BY_NAME: [&str; 23] = ["raw", "cs", "asmdef", "asmref", "rsp", "dll", "so", "bundle", "a", "mm", "shader", "compute", "cginc", "hlsl", "glslinc", "txt", "md", "json", "xml", "pdf", "inputactions", "unity", "shadersubgraph"];
/// Folders whose files are taken by name or by Unity itself.
const SPECIAL: [&str; 7] = ["Resources", "StreamingAssets", "Editor", "Editor Default Resources", "Gizmos", "Plugins", "AddressableAssetsData"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// Inside the project root.
    pub path: PathBuf,
    pub guid: String,
    pub folder: bool,
    pub bytes: u64,
    /// The assets it names, by their place in [`Refs::assets`].
    uses: Vec<usize>,
    /// Ids it names that nothing goes by, each once, and the field each stands in.
    pub missing: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refs {
    pub assets: Vec<Asset>,
    /// Assets no scene, setting or special folder leads to.
    unused: Vec<usize>,
    /// What could not be told, and why.
    pub notes: Vec<String>,
}

impl Refs {
    fn at(&self, rel: &Path) -> Option<usize> {
        self.assets.binary_search_by(|a| a.path.as_path().cmp(rel)).ok()
    }

    pub fn knows(&self, rel: &Path) -> bool {
        self.at(rel).is_some()
    }

    /// The assets that name `rel`, in path order.
    pub fn used_by(&self, rel: &Path) -> Vec<&Path> {
        let Some(at) = self.at(rel) else { return Vec::new() };
        self.assets.iter().filter(|a| a.uses.contains(&at)).map(|a| a.path.as_path()).collect()
    }

    /// The assets `rel` names, in path order.
    pub fn uses(&self, rel: &Path) -> Vec<&Path> {
        self.at(rel).map(|at| self.assets[at].uses.iter().map(|i| self.assets[*i].path.as_path()).collect()).unwrap_or_default()
    }

    pub fn unused(&self) -> impl Iterator<Item = &Asset> {
        self.unused.iter().map(|i| &self.assets[*i])
    }
}

/// The ids a text names, each once, in order: 32 hexadecimal digits after the word "guid",
/// whatever stands between (`guid: `, `"guid": "`, `\"guid\":\"`, `GUID:`).
fn guids(text: &str) -> Vec<String> {
    let bytes = text.as_bytes();
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if !bytes[i].eq_ignore_ascii_case(&b'g') || !bytes[i..i + 4].eq_ignore_ascii_case(b"guid") {
            i += 1;
            continue;
        }
        i += 4;
        let gap = bytes[i..].iter().take(8).take_while(|b| !b.is_ascii_alphanumeric()).count();
        let Some(id) = bytes.get(i + gap..i + gap + 32).filter(|id| id.iter().all(u8::is_ascii_hexdigit)) else { continue };
        if bytes.get(i + gap + 32).is_some_and(u8::is_ascii_alphanumeric) {
            continue;
        }
        let id = String::from_utf8_lossy(id).to_lowercase();
        if seen.insert(id.clone()) {
            out.push(id);
        }
        i += gap + 32;
    }
    out
}

/// The field of a Unity YAML text an id stands in: "m_Mesh", or "script Outline" for a
/// component whose script is gone and that still says its name. Empty when it cannot be told.
fn field(text: &str, guid: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let Some(at) = lines.iter().position(|l| l.contains(guid)) else { return String::new() };
    let key = |line: &str| line.trim().trim_start_matches("- ").split_once(':').map(|(k, _)| k.trim().to_string()).filter(|k| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_'));
    let own = key(lines[at]).filter(|k| !k.eq_ignore_ascii_case("guid"));
    // In a list the name of the field stands over its first line.
    let name = own.or_else(|| lines[..at].iter().rev().take(200).find(|l| l.trim_end().ends_with(':')).and_then(|l| key(l))).unwrap_or_default();
    if name != "m_Script" {
        return name;
    }
    let said = lines[at..].iter().take(4).find_map(|l| l.trim().strip_prefix("m_Name:").or(l.trim().strip_prefix("m_EditorClassIdentifier:")).map(str::trim).filter(|n| !n.is_empty()));
    said.map_or("script".to_string(), |n| format!("script {n}"))
}

/// The bytes an id takes in a file Unity saved as binary: the two digits of a byte trade places.
fn raw(guid: &str) -> Option<[u8; 16]> {
    let digits: Vec<u8> = guid.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    let mut out = [0; 16];
    for (i, pair) in digits.as_chunks::<2>().0.iter().enumerate().take(16) {
        out[i] = pair[1] << 4 | pair[0];
    }
    (digits.len() == 32).then_some(out)
}

/// Ids of what is inside Unity itself, and the empty one.
fn built_in(guid: &str) -> bool {
    guid.starts_with("000000000000000")
}

fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Every file under `dir`, links and dot-entries left out; `false` when there were too many.
fn walk(base: &Path, dir: &Path, most: usize, mut file: impl FnMut(PathBuf, u64)) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(at) = stack.pop() {
        for entry in fs::read_dir(base.join(&at)).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if name.to_string_lossy().starts_with('.') || meta.file_type().is_symlink() {
                continue;
            }
            seen += 1;
            if seen > most {
                return false;
            }
            if meta.is_dir() { stack.push(at.join(name)) } else { file(at.join(name), meta.len()) }
        }
    }
    true
}

/// Reads the references of the Unity project of the root, when it has one.
pub fn read(root: &Root) -> Option<Refs> {
    let (dir, _) = unity::locate(root)?;
    let base = root.path();
    let mut out = Refs::default();
    let mut sizes: BTreeMap<PathBuf, u64> = BTreeMap::new();
    if !walk(base, &dir.join("Assets"), ENTRIES, |rel, bytes| { sizes.insert(rel, bytes); }) {
        out.notes.push(format!("Assets holds more than {ENTRIES} entries; only a part of it was read, so nothing is called missing or unused."));
    }
    let whole = out.notes.is_empty();
    let text = |rel: &Path| fs::metadata(base.join(rel)).ok().filter(|m| m.len() <= READ).and_then(|_| fs::read(base.join(rel)).ok());

    // Who goes by which id. What the `.meta` names beside its own id is used by its asset.
    let mut named: Vec<Vec<String>> = Vec::new();
    for meta in sizes.keys().filter(|p| ext(p) == "meta") {
        let path = meta.with_extension("");
        let Some(bytes) = text(meta) else { continue };
        let mut ids = guids(&String::from_utf8_lossy(&bytes));
        if ids.is_empty() {
            continue;
        }
        let folder = !sizes.contains_key(&path);
        if folder && !base.join(&path).is_dir() {
            continue;
        }
        let guid = ids.remove(0);
        out.assets.push(Asset { bytes: sizes.get(&path).copied().unwrap_or_default(), path, guid, folder, uses: Vec::new(), missing: Vec::new() });
        named.push(ids);
    }
    let mut order: Vec<usize> = (0..out.assets.len()).collect();
    order.sort_by(|a, b| out.assets[*a].path.cmp(&out.assets[*b].path));
    let named: Vec<Vec<String>> = order.iter().map(|i| std::mem::take(&mut named[*i])).collect();
    out.assets.sort_by(|a, b| a.path.cmp(&b.path));
    let ids: HashMap<String, usize> = out.assets.iter().enumerate().map(|(i, a)| (a.guid.clone(), i)).collect();

    // The ids of the packages, so that what they bring is not called missing.
    let mut packages: HashSet<String> = HashSet::new();
    let cache = dir.join("Library/PackageCache");
    for place in [dir.join("Packages"), cache.clone()] {
        walk(base, &place, PACKAGE_ENTRIES, |rel, _| {
            if ext(&rel) == "meta" && let Some(id) = text(&rel).and_then(|b| guids(&String::from_utf8_lossy(&b)).into_iter().next()) {
                packages.insert(id);
            }
        });
    }
    let packages_known = base.join(&cache).is_dir();
    if !packages_known {
        out.notes.push("Library/PackageCache is not there (Unity makes it when it opens the project), so missing references are not told.".to_string());
    }

    let raw_ids: HashMap<[u8; 16], usize> = ids.iter().filter_map(|(id, i)| Some((raw(id)?, *i))).collect();
    for (i, more) in named.into_iter().enumerate() {
        let mut ids_here = more;
        let (mut uses, mut missing, mut said) = (Vec::new(), Vec::new(), String::new());
        if !out.assets[i].folder && NAMING.contains(&ext(&out.assets[i].path).as_str()) && let Some(bytes) = text(&out.assets[i].path) {
            if bytes.contains(&0) {
                // Saved as binary: the known ids are looked for, one that is gone cannot be told.
                uses.extend(bytes.windows(16).filter_map(|w| raw_ids.get(w).copied()).filter(|at| *at != i));
            } else {
                said = String::from_utf8_lossy(&bytes).into_owned();
                ids_here.extend(guids(&said));
            }
        }
        for id in ids_here {
            match ids.get(&id) {
                Some(at) if *at != i => uses.push(*at),
                Some(_) => {}
                None if whole && packages_known && !built_in(&id) && !packages.contains(&id) && !missing.iter().any(|(m, _)| *m == id) => {
                    let place = field(&said, &id);
                    missing.push((id, place));
                }
                None => {}
            }
        }
        uses.sort();
        uses.dedup();
        (out.assets[i].uses, out.assets[i].missing) = (uses, missing);
    }

    if whole {
        // From the scenes, the settings and the special folders, along what each names.
        let mut reached = vec![false; out.assets.len()];
        let mut queue: Vec<usize> = Vec::new();
        walk(base, &dir.join("ProjectSettings"), ENTRIES, |rel, _| {
            if let Some(bytes) = text(&rel) {
                queue.extend(guids(&String::from_utf8_lossy(&bytes)).iter().filter_map(|id| ids.get(id)));
            }
        });
        queue.extend(out.assets.iter().enumerate().filter(|(_, a)| !a.folder && (BY_NAME.contains(&ext(&a.path).as_str()) || a.path.components().any(|c| SPECIAL.iter().any(|s| c.as_os_str() == *s)))).map(|(i, _)| i));
        while let Some(i) = queue.pop() {
            if std::mem::replace(&mut reached[i], true) {
                continue;
            }
            queue.extend(&out.assets[i].uses);
            if out.assets[i].folder {
                // A folder that is named (a sprite atlas, a label) brings what lies in it.
                queue.extend(out.assets.iter().enumerate().filter(|(_, a)| a.path != out.assets[i].path && a.path.starts_with(&out.assets[i].path)).map(|(n, _)| n));
            }
        }
        out.unused = (0..out.assets.len()).filter(|i| !reached[*i] && !out.assets[*i].folder).collect();
    }
    Some(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A Unity project with a scene that uses a prefab, a material nobody uses, and a script
    /// that is gone.
    pub(crate) fn sample(base: &Path) {
        let write = |rel: &str, text: &str| {
            let at = base.join("Game").join(rel);
            fs::create_dir_all(at.parent().unwrap()).unwrap();
            fs::write(at, text).unwrap();
        };
        let id = |c: char| c.to_string().repeat(32);
        let asset = |rel: &str, c: char, text: &str| {
            write(rel, text);
            write(&format!("{rel}.meta"), &format!("fileFormatVersion: 2\nguid: {}\n", id(c)));
        };
        write("ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.6.4f1\n");
        asset("Assets/Main.unity", 'a', &format!("%YAML 1.1\n  m_SourcePrefab: {{fileID: 1, guid: {}, type: 3}}\n  m_Script: {{fileID: 1, guid: {}, type: 3}}\n  m_Mesh: {{fileID: 1, guid: 0000000000000000e000000000000000, type: 0}}\n  m_Text: {{fileID: 1, guid: {}, type: 3}}\n", id('b'), id('9'), id('8')));
        asset("Assets/Lamp.prefab", 'b', &format!("%YAML 1.1\n  m_Script: {{fileID: 1, guid: {}, type: 3}}\n", id('c')));
        asset("Assets/Lamp.cs", 'c', "class Lamp {}\n");
        asset("Assets/Old.mat", 'd', "%YAML 1.1\n");
        asset("Assets/Resources/Icon.png", 'e', "png");
        asset("Assets/Glow.shadergraph", 'f', &format!("{{\"m\": \"{{\\\"texture\\\":{{\\\"guid\\\":\\\"{}\\\"}}}}\"}}", id('e')));
        write("Library/PackageCache/com.unity.ugui/Text.cs.meta", &format!("guid: {}\n", id('8')));
    }

    #[test]
    fn the_field_of_a_lost_reference_is_named() {
        let text = "MonoBehaviour:\n  m_Script: {fileID: 1, guid: aa, type: 3}\n  m_Name: Outline\n  m_Materials:\n  - {fileID: 2, guid: bb, type: 2}\n  - {fileID: 2, guid: cc, type: 2}\n  shader: {fileID: 4, guid: dd,\n    type: 3}\n";
        assert_eq!(["aa", "bb", "cc", "dd", "ee"].map(|id| field(text, id)), ["script Outline", "m_Materials", "m_Materials", "shader", ""]);
        assert_eq!(raw("0123456789abcdef0123456789abcdef").unwrap()[..4], [0x10, 0x32, 0x54, 0x76]);
    }

    #[test]
    fn who_uses_whom_what_is_gone_and_what_nobody_uses() {
        let tmp = tempfile::tempdir().unwrap();
        sample(tmp.path());
        let root = Root::open(tmp.path()).unwrap();
        let refs = read(&root).unwrap();
        let p = Path::new;
        assert_eq!(refs.used_by(p("Game/Assets/Lamp.cs")), [p("Game/Assets/Lamp.prefab")]);
        assert_eq!(refs.uses(p("Game/Assets/Main.unity")), [p("Game/Assets/Lamp.prefab")]);
        assert_eq!(refs.uses(p("Game/Assets/Glow.shadergraph")), [p("Game/Assets/Resources/Icon.png")]);
        let missing: Vec<_> = refs.assets.iter().filter(|a| !a.missing.is_empty()).map(|a| (a.path.as_path(), a.missing.clone())).collect();
        assert_eq!(missing, [(p("Game/Assets/Main.unity"), vec![("9".repeat(32), "script".to_string())])], "built in and from a package are not missing");
        assert_eq!(refs.unused().map(|a| a.path.as_path()).collect::<Vec<_>>(), [p("Game/Assets/Glow.shadergraph"), p("Game/Assets/Old.mat")]);
        assert!(refs.notes.is_empty());

        // Without the packages nothing is called missing.
        fs::remove_dir_all(tmp.path().join("Game/Library")).unwrap();
        let refs = read(&root).unwrap();
        assert!(refs.assets.iter().all(|a| a.missing.is_empty()) && refs.notes.len() == 1);
        assert_eq!(read(&Root::open(&tmp.path().join("Game/Assets")).unwrap()), None);
    }
}
