//! 3D models for the viewer: reading OBJ, STL and glTF / GLB into triangles and drawing them
//! into a pixel buffer with smooth light and the colour textures of a glTF. No UI and no file
//! access of its own: callers hand in bytes, and other files a glTF names are asked for
//! through a callback.

/// The most triangles a model may have to be shown.
pub const MAX_TRIANGLES: usize = 1_500_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// The direction every corner of every triangle faces.
    pub normals: Vec<[[f32; 3]; 3]>,
    /// The material of every triangle when the file gives any; else empty.
    pub looks: Vec<u16>,
    pub materials: Vec<Material>,
    /// Places in the texture, one per position; empty when no texture is used.
    pub uvs: Vec<[f32; 2]>,
    pub textures: Vec<Texture>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Linear, as glTF gives it.
    pub color: [f32; 3],
    pub texture: Option<usize>,
    /// Texture pixels less opaque than this are holes; 0 for a solid material.
    pub cutoff: f32,
}

/// A colour texture and its smaller copies (each half the size), RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    levels: Vec<image::RgbaImage>,
}

impl Texture {
    /// The largest side a texture is kept at.
    const SIDE: u32 = 1024;

    fn read(bytes: &[u8]) -> Option<Texture> {
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
        let mut limits = image::Limits::default();
        (limits.max_image_width, limits.max_image_height) = (Some(16384), Some(16384));
        reader.limits(limits);
        let mut picture = reader.decode().ok()?;
        if picture.width().max(picture.height()) > Texture::SIDE {
            picture = picture.thumbnail(Texture::SIDE, Texture::SIDE);
        }
        let mut levels = vec![picture.to_rgba8()];
        while let Some(last) = levels.last().filter(|l| l.width().max(l.height()) > 4) {
            let half = image::imageops::thumbnail(last, (last.width() / 2).max(1), (last.height() / 2).max(1));
            levels.push(half);
        }
        Some(Texture { levels })
    }

    /// The colour at `uv` (the texture repeats), blended between the pixels next to it.
    fn at(&self, uv: [f32; 2], level: usize) -> [f32; 4] {
        let picture = &self.levels[level.min(self.levels.len() - 1)];
        let (w, h) = (picture.width(), picture.height());
        let place = |v: f32, n: u32| {
            let at = v.rem_euclid(1.0) * n as f32 - 0.5;
            let low = at.floor();
            ((low as i64).rem_euclid(i64::from(n)) as u32, (low as i64 + 1).rem_euclid(i64::from(n)) as u32, at - low)
        };
        let ((x0, x1, fx), (y0, y1, fy)) = (place(uv[0], w), place(uv[1], h));
        let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| picture.get_pixel(x, y).0);
        [0, 1, 2, 3].map(|k| {
            let (top, low) = (f32::from(a[k]) * (1.0 - fx) + f32::from(b[k]) * fx, f32::from(c[k]) * (1.0 - fx) + f32::from(d[k]) * fx);
            (top * (1.0 - fy) + low * fy) / 255.0
        })
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(u: [f32; 3], v: [f32; 3]) -> [f32; 3] {
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let len = dot(v, v).sqrt();
    if len > 0.0 { v.map(|k| k / len) } else { v }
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
        if !self.triangles.iter().flatten().all(|i| *i < count) {
            let good: Vec<bool> = self.triangles.iter().map(|t| t.iter().all(|i| *i < count)).collect();
            let mut at = good.iter();
            self.triangles.retain(|_| *at.next().unwrap_or(&false));
            let mut at = good.iter();
            self.looks.retain(|_| *at.next().unwrap_or(&false));
            let mut at = good.iter();
            self.normals.retain(|_| *at.next().unwrap_or(&false));
        }
        if !self.positions.iter().all(|p| p.iter().all(|v| v.is_finite())) {
            return Err("The model has coordinates that are not numbers.".to_string());
        }
        if self.triangles.is_empty() {
            return Err("The file holds no triangles.".to_string());
        }
        if self.triangles.len() > MAX_TRIANGLES {
            return Err(format!("The model has {} triangles; the viewer shows up to {MAX_TRIANGLES}.", self.triangles.len()));
        }
        if self.looks.len() != self.triangles.len() {
            self.looks.clear();
        }
        self.smooth();
        Ok(self)
    }

    /// Gives a normal to every corner the file gave none: the faces that meet there are
    /// blended when they turn little from one to the next, and a sharp edge stays sharp.
    fn smooth(&mut self) {
        const EDGE: f32 = 0.7;
        self.normals.resize(self.triangles.len(), [[0.0; 3]; 3]);
        if self.normals.iter().flatten().all(|n| *n != [0.0; 3]) {
            return;
        }
        // Longer for a larger face, so it counts for more.
        let faces: Vec<[f32; 3]> = self.triangles.iter().map(|t| {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            cross(sub(b, a), sub(c, a))
        }).collect();
        let mut meet: std::collections::HashMap<[u32; 3], Vec<u32>> = std::collections::HashMap::new();
        for (n, t) in self.triangles.iter().enumerate() {
            for i in t {
                // `+ 0.0` makes one number of 0 and -0.
                meet.entry(self.positions[*i as usize].map(|v| (v + 0.0).to_bits())).or_default().push(n as u32);
            }
        }
        for (n, t) in self.triangles.iter().enumerate() {
            let own = unit(faces[n]);
            for (k, i) in t.iter().enumerate().filter(|(k, _)| self.normals[n][*k] == [0.0; 3]).collect::<Vec<_>>() {
                let mut sum = [0.0; 3];
                for other in meet[&self.positions[*i as usize].map(|v| (v + 0.0).to_bits())].iter().take(64) {
                    let face = faces[*other as usize];
                    if dot(unit(face), own) > EDGE {
                        sum = [sum[0] + face[0], sum[1] + face[1], sum[2] + face[2]];
                    }
                }
                let sum = unit(sum);
                self.normals[n][k] = if sum == [0.0; 3] { own } else { sum };
            }
        }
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
    let mut textures: std::collections::HashMap<usize, Option<usize>> = std::collections::HashMap::new();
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
        // A skinned mesh stands where its skeleton puts it, not where its own node is.
        let bones: Vec<Mat> = node.skin().map(|skin| {
            let mut binds = skin.reader(|b| buffers.get(b.index()).map(Vec::as_slice)).read_inverse_bind_matrices();
            skin.joints().map(|joint| {
                let bind = binds.as_mut().and_then(Iterator::next).unwrap_or(identity);
                mul(&worlds.get(joint.index()).copied().flatten().unwrap_or(identity), &bind)
            }).collect()
        }).unwrap_or_default();
        let Some(m) = node.mesh() else { continue };
        for primitive in m.primitives().filter(|p| p.mode() == ::gltf::mesh::Mode::Triangles) {
            let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let Some(positions) = reader.read_positions() else { continue };
            let base = mesh.positions.len() as u32;
            let mut pull = reader.read_joints(0).map(|j| j.into_u16()).zip(reader.read_weights(0).map(|w| w.into_f32()));
            let mut given = reader.read_normals();
            let mut normals = Vec::new();
            for p in positions {
                let mut at = world;
                if let Some(first) = bones.first() {
                    at = *first;
                    if let Some((joints, weights)) = pull.as_mut().and_then(|(j, w)| j.next().zip(w.next())) {
                        let total: f32 = weights.iter().sum();
                        if total > 0.0 {
                            at = [[0.0; 4]; 4];
                            for (joint, weight) in joints.iter().zip(weights) {
                                let bone = bones.get(usize::from(*joint)).unwrap_or(first);
                                for (to, from) in at.iter_mut().flatten().zip(bone.iter().flatten()) {
                                    *to += from * weight / total;
                                }
                            }
                        }
                    }
                }
                mesh.positions.push([0, 1, 2].map(|r| at[0][r] * p[0] + at[1][r] * p[1] + at[2][r] * p[2] + at[3][r]));
                if let Some(n) = given.as_mut().and_then(Iterator::next) {
                    // Normals turn with the surface also when it is stretched more one way.
                    let [x, y, z] = [0, 1, 2].map(|c| [at[c][0], at[c][1], at[c][2]]);
                    let (a, b, c) = (cross(y, z), cross(z, x), cross(x, y));
                    let side = if dot(x, a) < 0.0 { -1.0 } else { 1.0 };
                    normals.push(unit([0, 1, 2].map(|r| side * (a[r] * n[0] + b[r] * n[1] + c[r] * n[2]))));
                }
            }
            let added = mesh.positions.len() as u32 - base;
            let indices: Vec<u32> = match reader.read_indices() {
                Some(indices) => indices.into_u32().collect(),
                None => (0..added).collect(),
            };
            let surface = primitive.material();
            let pbr = surface.pbr_metallic_roughness();
            let mut texture = None;
            if let Some(info) = pbr.base_color_texture() {
                let source = info.texture().source();
                texture = *textures.entry(source.index()).or_insert_with(|| {
                    let read = match source.source() {
                        ::gltf::image::Source::View { view, .. } => buffers.get(view.buffer().index()).and_then(|b| b.get(view.offset()..view.offset().checked_add(view.length())?)).and_then(Texture::read),
                        ::gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => data_uri(uri).and_then(|b| Texture::read(&b)),
                        // A web address is never fetched.
                        ::gltf::image::Source::Uri { uri, .. } if uri.contains("://") => None,
                        ::gltf::image::Source::Uri { uri, .. } => sibling(&uri.replace("%20", " ")).and_then(|b| Texture::read(&b)),
                    }?;
                    mesh.textures.push(read);
                    Some(mesh.textures.len() - 1)
                });
                if texture.is_some() && let Some(uvs) = reader.read_tex_coords(info.tex_coord()) {
                    mesh.uvs.resize(base as usize, [0.0; 2]);
                    mesh.uvs.extend(uvs.into_f32().take(added as usize).map(|uv| uv.map(|v| if v.is_finite() { v } else { 0.0 })));
                }
            }
            let factor = pbr.base_color_factor();
            let cutoff = match surface.alpha_mode() {
                ::gltf::material::AlphaMode::Opaque => 0.0,
                ::gltf::material::AlphaMode::Mask => surface.alpha_cutoff().unwrap_or(0.5),
                ::gltf::material::AlphaMode::Blend => 0.3,
            };
            let look = Material { color: [0, 1, 2].map(|k| factor[k].clamp(0.0, 1.0)), texture, cutoff };
            let look = mesh.materials.iter().position(|m| *m == look).unwrap_or_else(|| {
                mesh.materials.push(look);
                mesh.materials.len() - 1
            });
            for t in indices.as_chunks::<3>().0 {
                mesh.triangles.push(t.map(|i| base.saturating_add(i)));
                mesh.looks.push(look as u16);
                mesh.normals.push(t.map(|i| normals.get(i as usize).copied().filter(|n| n.iter().all(|v| v.is_finite())).unwrap_or_default()));
            }
            if mesh.triangles.len() > MAX_TRIANGLES {
                return mesh.checked();
            }
        }
    }
    if !mesh.uvs.is_empty() {
        mesh.uvs.resize(mesh.positions.len(), [0.0; 2]);
    }
    // A file that says nothing about colour is drawn in the viewer's own.
    if mesh.materials.len() > usize::from(u16::MAX) || mesh.materials.iter().all(|m| m.texture.is_none() && m.color == [1.0; 3]) {
        mesh.looks.clear();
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

/// How many pixels are drawn for one of the picture, each way, when it may take its time.
pub const FINE: usize = 2;

/// A byte of an sRGB picture from linear light, and back.
fn encode(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8
}

fn decode(v: f32) -> f32 {
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// A corner as it is drawn: its place in the picture and how much nearer makes it larger.
#[derive(Clone, Copy, Default)]
struct Spot {
    x: f32,
    y: f32,
    /// Grows towards the camera.
    near: f32,
}

/// Draws `mesh` into `w` x `h` RGBA pixels on a clear ground, in its own colours or, when it
/// has none, in `base`. `fine` is how many samples a pixel takes each way ([`FINE`], or 1
/// while the model is turned).
pub fn render(mesh: &Mesh, view: View, w: usize, h: usize, fine: usize, base: [u8; 3]) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    if w == 0 || h == 0 || mesh.positions.is_empty() {
        return out;
    }
    let (lo, hi) = mesh.bounds();
    let centre = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0);
    // The farthest point from the centre: turned any way, the model stays in the picture.
    let radius = mesh.positions.iter().map(|p| dot(sub(*p, centre), sub(*p, centre))).fold(0.0, f32::max).sqrt();
    let fit = if radius > 0.0 { 1.0 / radius } else { 1.0 };
    let ((sy, cy), (sp, cp)) = (view.yaw.sin_cos(), view.pitch.sin_cos());
    let turn = |v: [f32; 3]| {
        let (x, z) = (v[0] * cy + v[2] * sy, -v[0] * sy + v[2] * cy);
        [x, v[1] * cp - z * sp, v[1] * sp + z * cp]
    };
    // The camera stands back on +z and looks at the centre, with a mild perspective.
    let (fw, fh) = (w * fine, h * fine);
    let (distance, scale) = (3.4f32, fw.min(fh) as f32 * 0.5 * 0.92 * view.zoom);
    let points: Vec<Spot> = mesh.positions.iter().map(|p| {
        let [x, y, z] = turn([0, 1, 2].map(|k| (p[k] - centre[k]) * fit));
        let near = distance / (distance - z).max(0.05);
        Spot { x: fw as f32 / 2.0 + x * near * scale, y: fh as f32 / 2.0 - y * near * scale, near }
    }).collect();
    let base = base.map(|v| decode(f32::from(v) / 255.0));
    let scene = Scene { mesh, points, width: fw, height: fh, base, turn: &turn };
    // The picture is cut into strips, one for every processor.
    let strips = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16).min(h);
    let rows = h.div_ceil(strips);
    std::thread::scope(|scope| {
        for (n, strip) in out.chunks_mut(rows * w * 4).enumerate() {
            let scene = &scene;
            scope.spawn(move || scene.strip(strip, n * rows, w, fine));
        }
    });
    out
}

struct Scene<'a, F> {
    mesh: &'a Mesh,
    points: Vec<Spot>,
    width: usize,
    height: usize,
    base: [f32; 3],
    turn: &'a F,
}

impl<F: Fn([f32; 3]) -> [f32; 3]> Scene<'_, F> {
    /// Draws the rows of `out`, which begin at row `top` of the picture.
    fn strip(&self, out: &mut [u8], top: usize, w: usize, fine: usize) {
        let rows = out.len() / (w * 4);
        let (from, to) = (top * fine, ((top + rows) * fine).min(self.height));
        let mut depth = vec![0f32; self.width * (to - from)];
        let mut light = vec![[0f32; 3]; depth.len()];
        for (t, tri) in self.mesh.triangles.iter().enumerate() {
            let [a, b, c] = tri.map(|i| self.points[i as usize]);
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            let (left, right) = (a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
            let (high, low) = (a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            if area.abs() < 1e-9 || right < 0.0 || left >= self.width as f32 || low < from as f32 || high >= to as f32 {
                continue;
            }
            // The side that is seen is the one that is lit, so open meshes still read.
            let side = if area < 0.0 { 1.0 } else { -1.0 };
            let normals = self.mesh.normals[t].map(|n| (self.turn)(n));
            let look = self.mesh.looks.get(t).map(|i| self.mesh.materials[usize::from(*i)]);
            let texture = look.and_then(|m| m.texture).map(|i| &self.mesh.textures[i]);
            let uvs = tri.map(|i| self.mesh.uvs.get(i as usize).copied().unwrap_or_default());
            let level = texture.map_or(0, |texture| {
                // The copy whose pixels are about as large as the ones drawn.
                let (u, v) = ([uvs[1][0] - uvs[0][0], uvs[1][1] - uvs[0][1]], [uvs[2][0] - uvs[0][0], uvs[2][1] - uvs[0][1]]);
                let size = &texture.levels[0];
                let ratio = (u[0] * v[1] - u[1] * v[0]).abs() * size.width() as f32 * size.height() as f32 / area.abs();
                (ratio.max(1.0).log2() / 2.0).round().min(16.0) as usize
            });
            for y in (high.floor().max(from as f32) as usize)..=(low.ceil() as usize).min(to - 1) {
                for x in (left.floor().max(0.0) as usize)..=(right.ceil() as usize).min(self.width - 1) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) / area;
                    let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let near = w0 * a.near + w1 * b.near + w2 * c.near;
                    let at = (y - from) * self.width + x;
                    if near <= depth[at] {
                        continue;
                    }
                    // What lies on the surface is blended as perspective shows it.
                    let k = [w0 * a.near / near, w1 * b.near / near, w2 * c.near / near];
                    let mut color = look.map_or(self.base, |m| m.color);
                    if let Some(texture) = texture {
                        let texel = texture.at([0, 1].map(|i| k[0] * uvs[0][i] + k[1] * uvs[1][i] + k[2] * uvs[2][i]), level);
                        if look.is_some_and(|m| texel[3] < m.cutoff) {
                            continue;
                        }
                        color = [0, 1, 2].map(|i| color[i] * decode(texel[i]));
                    }
                    let n = unit([0, 1, 2].map(|i| side * (k[0] * normals[0][i] + k[1] * normals[1][i] + k[2] * normals[2][i])));
                    let shade = lit(n);
                    depth[at] = near;
                    light[at] = [0, 1, 2].map(|i| color[i] * shade[i]);
                }
            }
        }
        for (n, pixel) in out.chunks_mut(4).enumerate() {
            let (x, y) = (n % w * fine, n / w * fine);
            let (mut sum, mut count) = ([0f32; 3], 0);
            for sy in y..y + fine {
                for at in sy * self.width + x..sy * self.width + x + fine {
                    if depth[at] > 0.0 {
                        count += 1;
                        for (total, v) in sum.iter_mut().zip(light[at]) {
                            *total += v;
                        }
                    }
                }
            }
            if count > 0 {
                let [r, g, b] = sum.map(|v| encode(v / count as f32));
                pixel.copy_from_slice(&[r, g, b, (count * 255 / (fine * fine)) as u8]);
            }
        }
    }
}

/// The light on a surface that faces `n` (towards the camera is +z): the sky and the ground,
/// a main light from above on the right, a weak one from the left and a cool one behind.
fn lit(n: [f32; 3]) -> [f32; 3] {
    let sky = 0.5 + 0.5 * n[1];
    let main = dot(n, [0.4, 0.6, 0.69]).max(0.0) * 0.72;
    let left = dot(n, [-0.85, 0.15, 0.5]).max(0.0) * 0.16;
    let back = dot(n, [-0.3, 0.45, -0.84]).max(0.0) * 0.5;
    [(0.2, 0.15), (0.21, 0.15), (0.25, 0.15)].map(|(high, low): (f32, f32)| low + (high - low) * sky + main + left + back)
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
    fn a_cube_is_drawn_in_the_middle_with_flat_sides_and_a_ball_is_smooth() {
        let mesh = parse("cube.obj", CUBE.as_bytes(), &none).unwrap();
        let base = [200, 100, 50];
        let px = render(&mesh, View::default(), 64, 48, 1, base);
        assert_eq!(px.len(), 64 * 48 * 4);
        let at = |x: usize, y: usize| &px[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(32, 24)[3], 255, "the model covers the centre");
        let mut shades: Vec<&[u8]> = px.chunks(4).filter(|c| c[3] > 0).collect();
        shades.sort();
        shades.dedup();
        assert_eq!(shades.len(), 3, "three sides are seen, each in one shade");
        // Finer samples only soften the outline.
        let soft = render(&mesh, View::default(), 64, 48, FINE, base);
        assert!(soft.chunks(4).any(|c| c[3] > 0 && c[3] < 255));
        // Turning the model changes the picture; zoom stays within its limits.
        assert_ne!(px, render(&mesh, View::default().turned(0.8, 0.0), 64, 48, 1, base));
        assert_eq!(View::default().zoomed(100.0).zoom, ZOOM.1);

        // A low dome: its faces turn little, so the light runs over their edges.
        let dome = parse("dome.obj", b"v 0 1.2 0\nv 1 1 1\nv 1 1 -1\nv -1 1 -1\nv -1 1 1\nf 1 2 3\nf 1 3 4\nf 1 4 5\nf 1 5 2\n", &none).unwrap();
        assert!((dome.normals[0][0][1] - 1.0).abs() < 1e-5 && dome.normals[0][0] == dome.normals[2][0]);
        assert_ne!(dome.normals[0][1], dome.normals[0][0]);
    }

    #[test]
    fn a_texture_is_read_from_a_file_beside_the_model_and_its_holes_are_clear() {
        // The left half of the texture is red, the right half is a hole.
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(16, 16, |x, _| if x < 8 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 255, 0]) }).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let mut bin = Vec::new();
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0] {
            bin.extend_from_slice(&v.to_le_bytes());
        }
        for i in [0u16, 1, 2, 2, 1, 3] {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        let json = r#"{"asset":{"version":"2.0"},"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],"meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":1},"indices":2,"material":0}]}],"materials":[{"alphaMode":"MASK","pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],"textures":[{"source":0}],"images":[{"uri":"skin.png"}],"accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},{"bufferView":1,"componentType":5126,"count":4,"type":"VEC2"},{"bufferView":2,"componentType":5123,"count":6,"type":"SCALAR"}],"bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":32},{"buffer":0,"byteOffset":80,"byteLength":12}],"buffers":[{"uri":"a.bin","byteLength":92}]}"#;
        let mesh = parse("a.gltf", json.as_bytes(), &|name| match name { "a.bin" => Some(bin.clone()), "skin.png" => Some(png.get_ref().clone()), _ => None }).unwrap();
        assert_eq!((mesh.textures.len(), mesh.uvs.len(), mesh.looks.len()), (1, 4, 2));
        let px = render(&mesh, View { yaw: 0.0, pitch: 0.0, zoom: 1.0 }, 64, 64, 1, [0, 255, 0]);
        let at = |x: usize| &px[(32 * 64 + x) * 4..(32 * 64 + x) * 4 + 4];
        assert!(at(20)[0] > 100 && at(20)[1] == 0 && at(20)[3] == 255, "{:?}", at(20));
        assert_eq!(at(44)[3], 0, "a hole");
        // Without the picture the model still shows.
        assert!(parse("a.gltf", json.as_bytes(), &|name| (name == "a.bin").then(|| bin.clone())).unwrap().textures.is_empty());
    }
}
