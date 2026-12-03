//! 3D models for the viewer: reading OBJ, STL and glTF / GLB into triangles and drawing them
//! into a small pixel buffer with flat, banded shading. No UI and no file access of its own:
//! callers hand in bytes, and other files a glTF names are asked for through a callback.

/// The most triangles a model may have to be shown.
pub const MAX_TRIANGLES: usize = 1_500_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// One colour per triangle when the file gives materials; else empty.
    pub colors: Vec<[u8; 3]>,
}

impl Mesh {
    /// The smallest and largest corner of the box around the model.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &self.positions {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        if self.positions.is_empty() { ([0.0; 3], [0.0; 3]) } else { (lo, hi) }
    }

    /// Width, height and depth of the box around the model, in the file's units.
    pub fn size(&self) -> [f32; 3] {
        let (lo, hi) = self.bounds();
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]
    }

    fn checked(mut self) -> Result<Mesh, String> {
        let count = self.positions.len() as u32;
        self.triangles.retain(|t| t.iter().all(|i| *i < count));
        if !self.positions.iter().all(|p| p.iter().all(|v| v.is_finite())) {
            return Err("The model has coordinates that are not numbers.".to_string());
        }
        if self.triangles.is_empty() {
            return Err("The file holds no triangles.".to_string());
        }
        if self.triangles.len() > MAX_TRIANGLES {
            return Err(format!("The model has {} triangles; the viewer shows up to {MAX_TRIANGLES}.", self.triangles.len()));
        }
        if self.colors.len() != self.triangles.len() {
            self.colors.clear();
        }
        Ok(self)
    }
}

/// The model formats the viewer reads, by file extension.
pub fn is_model(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".obj", ".stl", ".gltf", ".glb"].iter().any(|ext| lower.ends_with(ext))
}

/// Model formats the viewer knows but cannot read itself.
pub fn is_foreign_model(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".fbx", ".blend", ".dae", ".3ds", ".usd", ".usdz"].iter().any(|ext| lower.ends_with(ext))
}

/// Reads the model in `bytes`, picked by the extension of `name`. `sibling` returns the bytes
/// of another file a glTF names, relative to the model's folder (`None` when it may not be read).
pub fn parse(name: &str, bytes: &[u8], sibling: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Mesh, String> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".obj") {
        obj(&String::from_utf8_lossy(bytes))
    } else if lower.ends_with(".stl") {
        stl(bytes)
    } else if lower.ends_with(".gltf") || lower.ends_with(".glb") {
        gltf(bytes, sibling)
    } else {
        Err("This model format is not read by the viewer.".to_string())
    }
}

fn obj(text: &str) -> Result<Mesh, String> {
    let mut mesh = Mesh::default();
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let mut p = [0.0f32; 3];
                for v in &mut p {
                    *v = parts.next().and_then(|x| x.parse().ok()).ok_or("A vertex line of the OBJ file is not three numbers.")?;
                }
                mesh.positions.push(p);
            }
            Some("f") => {
                // `7`, `7/1`, `7/1/3` or `7//3`; a negative index counts back from the last vertex.
                let count = mesh.positions.len() as i64;
                let corners: Vec<u32> = parts
                    .filter_map(|c| c.split('/').next()?.parse::<i64>().ok())
                    .map(|i| if i < 0 { count + i } else { i - 1 })
                    .filter(|i| (0..count).contains(i))
                    .map(|i| i as u32)
                    .collect();
                // A polygon becomes a fan of triangles.
                for k in 1..corners.len().saturating_sub(1) {
                    mesh.triangles.push([corners[0], corners[k], corners[k + 1]]);
                }
            }
            _ => {}
        }
    }
    mesh.checked()
}

fn stl(bytes: &[u8]) -> Result<Mesh, String> {
    let mut mesh = Mesh::default();
    let count = bytes.get(80..84).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if let Some(count) = count.filter(|n| bytes.len() == 84 + n * 50) {
        // Binary: a normal and three corners of 12 bytes each, then two unused bytes.
        for t in 0..count {
            let at = 84 + t * 50 + 12;
            let base = mesh.positions.len() as u32;
            for c in 0..3 {
                let p = &bytes[at + c * 12..at + c * 12 + 12];
                let f = |k: usize| f32::from_le_bytes([p[k], p[k + 1], p[k + 2], p[k + 3]]);
                mesh.positions.push([f(0), f(4), f(8)]);
            }
            mesh.triangles.push([base, base + 1, base + 2]);
        }
    } else {
        for line in String::from_utf8_lossy(bytes).lines() {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("vertex") {
                let mut p = [0.0f32; 3];
                for v in &mut p {
                    *v = parts.next().and_then(|x| x.parse().ok()).ok_or("A vertex line of the STL file is not three numbers.")?;
                }
                mesh.positions.push(p);
            }
        }
        for t in 0..mesh.positions.len() / 3 {
            let base = (t * 3) as u32;
            mesh.triangles.push([base, base + 1, base + 2]);
        }
    }
    mesh.checked()
}

/// Bytes of a `data:` address with base64 content.
fn data_uri(uri: &str) -> Option<Vec<u8>> {
    let (_, encoded) = uri.strip_prefix("data:")?.split_once(";base64,")?;
    let (mut out, mut acc, mut bits) = (Vec::with_capacity(encoded.len() / 4 * 3), 0u32, 0);
    for c in encoded.bytes().filter(|c| *c != b'=' && !c.is_ascii_whitespace()) {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

type Mat = [[f32; 4]; 4];

/// `a * b` for column-major matrices, as glTF stores them.
fn mul(a: &Mat, b: &Mat) -> Mat {
    let mut m = [[0.0; 4]; 4];
    for (c, col) in m.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[k][r] * b[c][k]).sum();
        }
    }
    m
}

fn gltf(bytes: &[u8], sibling: &dyn Fn(&str) -> Option<Vec<u8>>) -> Result<Mesh, String> {
    let file = ::gltf::Gltf::from_slice(bytes).map_err(|e| format!("Cannot read the glTF file: {e}"))?;
    let mut buffers = Vec::new();
    for buffer in file.document.buffers() {
        let data = match buffer.source() {
            ::gltf::buffer::Source::Bin => file.blob.clone(),
            ::gltf::buffer::Source::Uri(uri) if uri.starts_with("data:") => data_uri(uri),
            // A web address is never fetched.
            ::gltf::buffer::Source::Uri(uri) if uri.contains("://") => None,
            ::gltf::buffer::Source::Uri(uri) => sibling(&uri.replace("%20", " ")),
        };
        buffers.push(data.ok_or("The glTF file names data that cannot be read from the project.")?);
    }
    let mut mesh = Mesh::default();
    let mut colored = false;
    let identity: Mat = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    let mut stack: Vec<(::gltf::Node, Mat)> = file.document.scenes().flat_map(|s| s.nodes().collect::<Vec<_>>()).map(|n| (n, identity)).collect();
    // Where every node of the scenes stands, then the nodes that carry a mesh.
    let mut worlds: Vec<Option<Mat>> = vec![None; file.document.nodes().len()];
    let mut meshes = Vec::new();
    let mut visited = 0;
    while let Some((node, parent)) = stack.pop() {
        visited += 1;
        if visited > 100_000 {
            return Err("The glTF file has too many nodes.".to_string());
        }
        let world = mul(&parent, &node.transform().matrix());
        for child in node.children() {
            stack.push((child, world));
        }
        worlds[node.index()] = Some(world);
        if node.mesh().is_some() {
            meshes.push((node, world));
        }
    }
    for (node, world) in meshes {
        // A skinned mesh stands where its skeleton puts it, not where its own node is: its
        // rest pose is taken from the first joint (the pose is not animated here).
        let world = node.skin().and_then(|skin| {
            let joint = worlds.get(skin.joints().next()?.index()).copied().flatten()?;
            let bind = skin.reader(|b| buffers.get(b.index()).map(Vec::as_slice)).read_inverse_bind_matrices().and_then(|mut m| m.next()).unwrap_or(identity);
            Some(mul(&joint, &bind))
        }).unwrap_or(world);
        let Some(m) = node.mesh() else { continue };
        for primitive in m.primitives().filter(|p| p.mode() == ::gltf::mesh::Mode::Triangles) {
            let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else { continue };
            let base = mesh.positions.len() as u32;
            for p in positions {
                let at = |r: usize| world[0][r] * p[0] + world[1][r] * p[1] + world[2][r] * p[2] + world[3][r];
                mesh.positions.push([at(0), at(1), at(2)]);
            }
            let added = mesh.positions.len() as u32 - base;
            let indices: Vec<u32> = match reader.read_indices() {
                Some(indices) => indices.into_u32().collect(),
                None => (0..added).collect(),
            };
            let factor = primitive.material().pbr_metallic_roughness().base_color_factor();
            let color = [0, 1, 2].map(|k| (factor[k].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
            colored |= color != [255, 255, 255];
            for t in indices.as_chunks::<3>().0 {
                mesh.triangles.push([base + t[0], base + t[1], base + t[2]]);
                mesh.colors.push(color);
            }
            if mesh.triangles.len() > MAX_TRIANGLES {
                return mesh.checked();
            }
        }
    }
    if !colored {
        mesh.colors.clear();
    }
    mesh.checked()
}

/// How the model is looked at: turned by `yaw` and `pitch` (radians) and scaled by `zoom`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for View {
    fn default() -> View {
        View { yaw: 0.6, pitch: 0.35, zoom: 1.0 }
    }
}

pub const ZOOM: (f32, f32) = (0.25, 8.0);

impl View {
    pub fn turned(self, dx: f32, dy: f32) -> View {
        View { yaw: self.yaw + dx, pitch: (self.pitch + dy).clamp(-1.5, 1.5), ..self }
    }

    pub fn zoomed(self, factor: f32) -> View {
        View { zoom: (self.zoom * factor).clamp(ZOOM.0, ZOOM.1), ..self }
    }
}

/// The shades a face can take: few, so the picture reads as pixel art.
const BANDS: f32 = 6.0;

/// Draws `mesh` into `w` x `h` RGBA pixels on `background` (RGBA, so it can be clear), faces in `base` (or their own colour)
/// shaded by how they face the light.
pub fn render(mesh: &Mesh, view: View, w: usize, h: usize, background: [u8; 4], base: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for _ in 0..w * h {
        out.extend_from_slice(&background);
    }
    if w == 0 || h == 0 || mesh.positions.is_empty() {
        return out;
    }
    let (lo, hi) = mesh.bounds();
    let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    let radius = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f32>().sqrt() / 2.0;
    let fit = if radius > 0.0 { 1.0 / radius } else { 1.0 };
    let ((sy, cy), (sp, cp)) = (view.yaw.sin_cos(), view.pitch.sin_cos());
    // The camera stands back on +z and looks at the centre, with a mild perspective.
    let (distance, scale) = (3.4f32, w.min(h) as f32 * 0.5 * 0.92 * view.zoom);
    let points: Vec<[f32; 3]> = mesh.positions.iter().map(|p| {
        let v = [0, 1, 2].map(|k| (p[k] - centre[k]) * fit);
        let (x, z) = (v[0] * cy + v[2] * sy, -v[0] * sy + v[2] * cy);
        let (y, z) = (v[1] * cp - z * sp, v[1] * sp + z * cp);
        let k = distance / (distance - z).max(0.05);
        [w as f32 / 2.0 + x * k * scale, h as f32 / 2.0 - y * k * scale, z]
    }).collect();
    let light = { let l = [0.35f32, 0.55, 0.76]; let n = (l[0] * l[0] + l[1] * l[1] + l[2] * l[2]).sqrt(); [l[0] / n, l[1] / n, l[2] / n] };
    let mut depth = vec![f32::MIN; w * h];
    for (t, tri) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = [points[tri[0] as usize], points[tri[1] as usize], points[tri[2] as usize]];
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-6 {
            continue;
        }
        let (min_x, max_x) = (a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize, a[0].max(b[0]).max(c[0]).ceil().min(w as f32 - 1.0));
        let (min_y, max_y) = (a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize, a[1].max(b[1]).max(c[1]).ceil().min(h as f32 - 1.0));
        if max_x < 0.0 || max_y < 0.0 {
            continue;
        }
        // The face normal in view space; both sides are lit, so open meshes still read.
        let (u, v) = ([(b[0] - a[0]) / scale, (a[1] - b[1]) / scale, b[2] - a[2]], [(c[0] - a[0]) / scale, (a[1] - c[1]) / scale, c[2] - a[2]]);
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        let facing = ((n[0] * light[0] + n[1] * light[1] + n[2] * light[2]) / len).abs();
        let shade = 0.28 + 0.72 * ((facing * BANDS).ceil() / BANDS);
        let tint = mesh.colors.get(t).copied().unwrap_or(base);
        let color = [0, 1, 2].map(|k| (f32::from(tint[k]) * shade).min(255.0) as u8);
        for y in min_y..=max_y as usize {
            for x in min_x..=max_x as usize {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                let at = y * w + x;
                if z > depth[at] {
                    depth[at] = z;
                    out[at * 4..at * 4 + 4].copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nf 1 2 3 4\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf -5 -8 -4 -1\n";

    fn none(_: &str) -> Option<Vec<u8>> {
        None
    }

    #[test]
    fn obj_polygons_become_triangles_and_negative_indices_count_back() {
        let mesh = parse("Cube.OBJ", CUBE.as_bytes(), &none).unwrap();
        assert_eq!((mesh.positions.len(), mesh.triangles.len()), (8, 12));
        assert_eq!(mesh.triangles[10], [3, 0, 4]);
        assert_eq!(mesh.size(), [2.0, 2.0, 2.0]);
        assert!(parse("a.obj", b"v 0 0 0\n", &none).is_err(), "no faces");
        assert!(parse("a.fbx", b"", &none).is_err());
        assert!(is_model("a.GLB") && !is_model("a.fbx") && is_foreign_model("a.blend"));
    }

    #[test]
    fn stl_is_read_in_both_forms() {
        let ascii = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid a\n";
        let mesh = parse("a.stl", ascii.as_bytes(), &none).unwrap();
        assert_eq!((mesh.positions.len(), mesh.triangles), (3, vec![[0, 1, 2]]));
        let mut binary = vec![0u8; 80];
        binary.extend_from_slice(&1u32.to_le_bytes());
        for v in [0.0f32, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0, 0.0] {
            binary.extend_from_slice(&v.to_le_bytes());
        }
        binary.extend_from_slice(&[0, 0]);
        let mesh = parse("b.stl", &binary, &none).unwrap();
        assert_eq!(mesh.positions, [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 3.0, 0.0]]);
    }

    #[test]
    fn gltf_reads_embedded_and_sibling_buffers_with_node_transforms() {
        // One triangle, moved by 10 along x by its node.
        let mut bin = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        let json = |uri: &str| format!(r#"{{"asset":{{"version":"2.0"}},"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0,"translation":[10,0,0]}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0}}}}]}}],"accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}}],"bufferViews":[{{"buffer":0,"byteLength":36}}],"buffers":[{{"uri":"{uri}","byteLength":36}}]}}"#);
        let asked = std::cell::RefCell::new(Vec::new());
        let sibling = |name: &str| {
            asked.borrow_mut().push(name.to_string());
            (name == "tri.bin").then(|| bin.clone())
        };
        let mesh = parse("tri.gltf", json("tri.bin").as_bytes(), &sibling).unwrap();
        assert_eq!(mesh.positions, [[10.0, 0.0, 0.0], [11.0, 0.0, 0.0], [10.0, 1.0, 0.0]]);
        assert_eq!(*asked.borrow(), ["tri.bin"]);
        assert!(parse("tri.gltf", json("https://example.com/tri.bin").as_bytes(), &sibling).is_err(), "nothing is fetched");
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(data_uri("data:application/octet-stream;base64,AAEC/w==").unwrap(), [0, 1, 2, 255]);
    }

    #[test]
    fn a_cube_is_drawn_in_the_middle_in_a_few_shades() {
        let mesh = parse("cube.obj", CUBE.as_bytes(), &none).unwrap();
        let (bg, base) = ([10, 20, 30, 255], [200, 100, 50]);
        let px = render(&mesh, View::default(), 64, 48, bg, base);
        assert_eq!(px.len(), 64 * 48 * 4);
        let at = |x: usize, y: usize| [px[(y * 64 + x) * 4], px[(y * 64 + x) * 4 + 1], px[(y * 64 + x) * 4 + 2], px[(y * 64 + x) * 4 + 3]];
        assert_eq!(at(0, 0), bg);
        assert_ne!(at(32, 24), bg, "the model covers the centre");
        let mut shades: Vec<[u8; 4]> = (0..64 * 48).map(|i| at(i % 64, i / 64)).filter(|c| *c != bg).collect();
        shades.sort();
        shades.dedup();
        assert!((2..=6).contains(&shades.len()), "{} shades", shades.len());
        // Turning the model changes the picture; zoom stays within its limits.
        assert_ne!(px, render(&mesh, View::default().turned(0.8, 0.0), 64, 48, bg, base));
        assert_eq!(View::default().zoomed(100.0).zoom, ZOOM.1);
    }
}
