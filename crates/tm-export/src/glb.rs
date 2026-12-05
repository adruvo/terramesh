//! Minimal binary glTF 2.0 writer.

use std::io::Write;
use std::path::Path;

use serde_json::{Value, json};
use tm_geom::Mesh;

const FLOAT: u32 = 5126;
const U16: u32 = 5123;
const U32: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// A glTF metallic-roughness material, optionally textured.
#[derive(Debug, Clone)]
pub struct MaterialDesc {
    pub name: String,
    /// Linear RGBA; multiplied with vertex colours when the mesh has them.
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub double_sided: bool,
    /// Base colour texture index from [`GlbBuilder::add_texture_rgb`].
    pub texture: Option<usize>,
    /// Tangent-space normal map (linear, from [`GlbBuilder::add_texture_linear_repeat`]).
    pub normal_texture: Option<usize>,
    /// Strength of the normal map (glTF `normalTexture.scale`).
    pub normal_scale: f32,
    /// glTF metallic-roughness texture (G roughness, B metallic). When set,
    /// the metallic and roughness factors are written as 1.0 so the texture is the value.
    pub metallic_roughness_texture: Option<usize>,
}

impl MaterialDesc {
    pub fn matte(name: &str, base_color: [f32; 4]) -> Self {
        MaterialDesc {
            name: name.into(),
            base_color,
            metallic: 0.0,
            roughness: 0.95,
            double_sided: false,
            texture: None,
            normal_texture: None,
            normal_scale: 1.0,
            metallic_roughness_texture: None,
        }
    }
}

/// Encode 8-bit RGB pixels (row 0 at the top) as PNG.
pub fn encode_png_rgb(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, width, height);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut w = enc.write_header().expect("png header to memory");
        w.write_image_data(rgb).expect("png data to memory");
    }
    png_bytes
}

#[derive(Default)]
pub struct GlbBuilder {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    materials: Vec<Value>,
    nodes: Vec<Value>,
    roots: Vec<usize>,
    images: Vec<Value>,
    textures: Vec<Value>,
    extensions_used: std::collections::BTreeSet<&'static str>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("io error writing {0}: {1}")]
    Io(String, std::io::Error),
}

impl GlbBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserve the binary buffer up front, so it is not reallocated (and held
    /// twice) while it grows to hundreds of megabytes.
    pub fn reserve(&mut self, bytes: usize) {
        self.bin.reserve(bytes);
    }

    fn view(&mut self, bytes: &[u8], target: Option<u32>, stride: Option<usize>) -> usize {
        while !self.bin.len().is_multiple_of(4) {
            self.bin.push(0);
        }
        let mut v = json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()});
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        if let Some(s) = stride {
            v["byteStride"] = json!(s);
        }
        self.bin.extend_from_slice(bytes);
        self.views.push(v);
        self.views.len() - 1
    }

    fn vec_accessor<const N: usize>(&mut self, data: &[[f32; N]], with_bounds: bool) -> usize {
        self.vec_accessor_in(data, with_bounds, Some(ARRAY_BUFFER))
    }

    fn vec_accessor_in<const N: usize>(
        &mut self,
        data: &[[f32; N]],
        with_bounds: bool,
        target: Option<u32>,
    ) -> usize {
        let mut bytes = Vec::with_capacity(data.len() * N * 4);
        let mut lo = [f32::MAX; N];
        let mut hi = [f32::MIN; N];
        for v in data {
            for k in 0..N {
                bytes.extend_from_slice(&v[k].to_le_bytes());
                lo[k] = lo[k].min(v[k]);
                hi[k] = hi[k].max(v[k]);
            }
        }
        let view = self.view(&bytes, target, None);
        let ty = match N {
            2 => "VEC2",
            3 => "VEC3",
            _ => "VEC4",
        };
        let mut a = json!({"bufferView": view, "componentType": FLOAT, "count": data.len(), "type": ty});
        if with_bounds {
            a["min"] = json!(lo.to_vec());
            a["max"] = json!(hi.to_vec());
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn index_accessor(&mut self, idx: &[u32], vertex_count: usize) -> usize {
        let (bytes, ty) = if vertex_count <= u16::MAX as usize {
            (
                idx.iter()
                    .flat_map(|i| (*i as u16).to_le_bytes())
                    .collect::<Vec<u8>>(),
                U16,
            )
        } else {
            (idx.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), U32)
        };
        let view = self.view(&bytes, Some(ELEMENT_ARRAY_BUFFER), None);
        self.accessors
            .push(json!({"bufferView": view, "componentType": ty, "count": idx.len(), "type": "SCALAR"}));
        self.accessors.len() - 1
    }

    /// Embed an 8-bit sRGB RGB image as PNG and return its texture index.
    /// The texture is clamped at its edges (for per-chunk ground textures).
    pub fn add_texture_rgb(&mut self, name: &str, rgb: &[u8], width: u32, height: u32) -> usize {
        self.add_texture(name, rgb, width, height, false)
    }

    /// Like [`Self::add_texture_rgb`] but repeating (for facades and roofs).
    pub fn add_texture_rgb_repeat(&mut self, name: &str, rgb: &[u8], width: u32, height: u32) -> usize {
        self.add_texture(name, rgb, width, height, true)
    }

    /// Embed linear 8-bit RGB data (normal or metallic-roughness map) as a
    /// repeating PNG texture. glTF reads these images as linear values.
    pub fn add_texture_linear_repeat(&mut self, name: &str, rgb: &[u8], width: u32, height: u32) -> usize {
        self.add_texture(name, rgb, width, height, true)
    }

    fn add_texture(&mut self, name: &str, rgb: &[u8], width: u32, height: u32, repeat: bool) -> usize {
        self.add_texture_png(name, &encode_png_rgb(rgb, width, height), repeat)
    }

    /// Embed an already encoded PNG (from [`encode_png_rgb`]) and return its
    /// texture index. `repeat` picks the repeating sampler instead of clamping.
    pub fn add_texture_png(&mut self, name: &str, png_bytes: &[u8], repeat: bool) -> usize {
        let view = self.view(png_bytes, None, None);
        self.images
            .push(json!({"name": name, "bufferView": view, "mimeType": "image/png"}));
        // Sampler 0: linear filtering, clamp to edge (set in to_bytes).
        self.textures
            .push(json!({"source": self.images.len() - 1, "sampler": usize::from(repeat)}));
        self.textures.len() - 1
    }

    /// A JPEG image as a repeating texture (bytes stored as they are).
    pub fn add_texture_jpeg(&mut self, name: &str, jpeg_bytes: &[u8]) -> usize {
        let view = self.view(jpeg_bytes, None, None);
        self.images
            .push(json!({"name": name, "bufferView": view, "mimeType": "image/jpeg"}));
        self.textures
            .push(json!({"source": self.images.len() - 1, "sampler": 1}));
        self.textures.len() - 1
    }

    pub fn add_material(&mut self, m: &MaterialDesc) -> usize {
        let (metallic, roughness) = match m.metallic_roughness_texture {
            Some(_) => (1.0, 1.0),
            None => (m.metallic, m.roughness),
        };
        let mut mat = json!({
            "name": m.name,
            "pbrMetallicRoughness": {
                "baseColorFactor": m.base_color,
                "metallicFactor": metallic,
                "roughnessFactor": roughness,
            },
            "doubleSided": m.double_sided,
        });
        if let Some(tex) = m.texture {
            mat["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": tex});
        }
        if let Some(tex) = m.metallic_roughness_texture {
            mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index": tex});
        }
        if let Some(tex) = m.normal_texture {
            mat["normalTexture"] = json!({"index": tex, "scale": m.normal_scale});
        }
        self.materials.push(mat);
        self.materials.len() - 1
    }

    /// Add a mesh with one primitive. Returns the mesh index, or `None` for an empty mesh.
    pub fn add_mesh(&mut self, name: &str, mesh: &Mesh, material: usize) -> Option<usize> {
        self.add_mesh_multi(name, &[(mesh, material)])
    }

    fn primitive(&mut self, mesh: &Mesh, material: usize) -> Value {
        let pos = self.vec_accessor(&mesh.positions, true);
        let mut attrs = json!({"POSITION": pos});
        if mesh.normals.len() == mesh.positions.len() {
            attrs["NORMAL"] = json!(self.vec_accessor(&mesh.normals, false));
        }
        if mesh.colors.len() == mesh.positions.len() {
            attrs["COLOR_0"] = json!(self.vec_accessor(&mesh.colors, false));
        }
        if mesh.uvs.len() == mesh.positions.len() {
            attrs["TEXCOORD_0"] = json!(self.vec_accessor(&mesh.uvs, false));
        }
        let ind = self.index_accessor(&mesh.indices, mesh.positions.len());
        json!({"attributes": attrs, "indices": ind, "material": material, "mode": 4})
    }

    /// Add a mesh with one primitive per (mesh, material). Empty meshes are
    /// skipped; returns `None` when nothing is left.
    pub fn add_mesh_multi(&mut self, name: &str, parts: &[(&Mesh, usize)]) -> Option<usize> {
        let prims: Vec<Value> = parts
            .iter()
            .filter(|(m, _)| !m.is_empty())
            .map(|(m, mat)| self.primitive(m, *mat))
            .collect();
        if prims.is_empty() {
            return None;
        }
        self.meshes.push(json!({"name": name, "primitives": prims}));
        Some(self.meshes.len() - 1)
    }

    /// Add a node. `parent` None makes it a scene root.
    pub fn add_node(
        &mut self,
        name: &str,
        mesh: Option<usize>,
        translation: [f64; 3],
        parent: Option<usize>,
    ) -> usize {
        let mut n = json!({"name": name});
        if translation != [0.0; 3] {
            n["translation"] = json!(translation);
        }
        if let Some(m) = mesh {
            n["mesh"] = json!(m);
        }
        self.nodes.push(n);
        let id = self.nodes.len() - 1;
        match parent {
            Some(p) => {
                let children = self.nodes[p]
                    .as_object_mut()
                    .expect("node is an object")
                    .entry("children")
                    .or_insert_with(|| json!([]));
                children.as_array_mut().expect("children array").push(json!(id));
            }
            None => self.roots.push(id),
        }
        id
    }

    /// Add a node drawing `mesh` once per instance with `EXT_mesh_gpu_instancing`
    /// (marked optional: loaders without it show a single copy at the node).
    pub fn add_instanced_node(
        &mut self,
        name: &str,
        mesh: usize,
        translation: &[[f32; 3]],
        rotation: &[[f32; 4]],
        scale: &[[f32; 3]],
        parent: Option<usize>,
    ) -> usize {
        let t = self.vec_accessor_in(translation, false, None);
        let r = self.vec_accessor_in(rotation, false, None);
        let s = self.vec_accessor_in(scale, false, None);
        let id = self.add_node(name, Some(mesh), [0.0; 3], parent);
        self.nodes[id]["extensions"] = json!({"EXT_mesh_gpu_instancing": {
            "attributes": {"TRANSLATION": t, "ROTATION": r, "SCALE": s}
        }});
        self.extensions_used.insert("EXT_mesh_gpu_instancing");
        id
    }

    fn json_chunk(&self, generator: &str, copyright: &str) -> Vec<u8> {
        let mut doc = json!({
            "asset": {"version": "2.0", "generator": generator, "copyright": copyright},
            "scene": 0,
            "scenes": [{"name": "terramesh", "nodes": self.roots}],
            "nodes": self.nodes,
        });
        if !self.meshes.is_empty() {
            doc["meshes"] = json!(self.meshes);
            doc["materials"] = json!(self.materials);
            doc["accessors"] = json!(self.accessors);
            doc["bufferViews"] = json!(self.views);
            doc["buffers"] = json!([{"byteLength": self.bin.len()}]);
        }
        if !self.extensions_used.is_empty() {
            doc["extensionsUsed"] = json!(self.extensions_used);
        }
        if !self.textures.is_empty() {
            doc["images"] = json!(self.images);
            doc["textures"] = json!(self.textures);
            doc["samplers"] = json!([
                {"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071},
                {"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497},
            ]);
        }
        let mut js = serde_json::to_vec(&doc).expect("json serialises");
        while !js.len().is_multiple_of(4) {
            js.push(b' ');
        }
        js
    }

    /// Write the GLB to any writer without copying the binary buffer.
    pub fn write_to(&self, out: &mut impl Write, generator: &str, copyright: &str) -> std::io::Result<()> {
        let js = self.json_chunk(generator, copyright);
        let has_bin = !self.meshes.is_empty();
        let pad = (4 - self.bin.len() % 4) % 4;
        let bin_len = self.bin.len() + pad;
        let total = 12 + 8 + js.len() + if has_bin { 8 + bin_len } else { 0 };
        if total > u32::MAX as usize {
            return Err(std::io::Error::other(format!("glb too large ({total} bytes)")));
        }
        out.write_all(b"glTF")?;
        out.write_all(&2u32.to_le_bytes())?;
        out.write_all(&(total as u32).to_le_bytes())?;
        out.write_all(&(js.len() as u32).to_le_bytes())?;
        out.write_all(b"JSON")?;
        out.write_all(&js)?;
        if has_bin {
            out.write_all(&(bin_len as u32).to_le_bytes())?;
            out.write_all(b"BIN\0")?;
            out.write_all(&self.bin)?;
            out.write_all(&[0u8; 3][..pad])?;
        }
        Ok(())
    }

    /// Serialise to GLB bytes.
    pub fn to_bytes(&self, generator: &str, copyright: &str) -> Result<Vec<u8>, ExportError> {
        let mut v = Vec::new();
        self.write_to(&mut v, generator, copyright)
            .map_err(|e| ExportError::Io("memory".into(), e))?;
        Ok(v)
    }

    pub fn write(&self, path: &Path, generator: &str, copyright: &str) -> Result<(), ExportError> {
        let err = |e| ExportError::Io(path.display().to_string(), e);
        let f = std::fs::File::create(path).map_err(err)?;
        let mut w = std::io::BufWriter::with_capacity(1 << 20, f);
        self.write_to(&mut w, generator, copyright).map_err(err)?;
        w.flush().map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_glb_layout() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            colors: vec![[0.5, 0.5, 0.5]; 3],
            uvs: vec![],
            indices: vec![0, 1, 2],
        };
        let mut b = GlbBuilder::new();
        let tex = b.add_texture_rgb("ground", &[255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9], 2, 2);
        let mut desc = MaterialDesc::matte("ground", [1.0; 4]);
        desc.texture = Some(tex);
        let mat = b.add_material(&desc);
        let m = b.add_mesh("terrain", &mesh, mat).unwrap();
        let root = b.add_node("chunk_0_0", None, [256.0, 0.0, -512.0], None);
        b.add_node("terrain", Some(m), [0.0; 3], Some(root));
        let bytes = b.to_bytes("test", "(c) test").unwrap();
        assert_eq!(&bytes[0..4], b"glTF");
        let total = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        assert_eq!(total, bytes.len());
        let jlen = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bytes[20..20 + jlen]).unwrap();
        assert_eq!(doc["nodes"][0]["children"][0], 1);
        assert_eq!(doc["accessors"][0]["max"][0], 1.0);
        assert_eq!(doc["accessors"].as_array().unwrap().len(), 4);
        assert_eq!(
            doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["index"],
            0
        );
        assert_eq!(doc["images"][0]["mimeType"], "image/png");
        assert_eq!(&bytes[20 + jlen + 4..20 + jlen + 8], b"BIN\0");
        assert!(b.add_mesh("empty", &Mesh::default(), mat).is_none());
        assert!(doc["materials"][0].get("normalTexture").is_none());
    }

    #[test]
    fn writes_pbr_texture_slots() {
        let mut b = GlbBuilder::new();
        let px = [128u8, 128, 255, 128, 128, 255, 128, 128, 255, 128, 128, 255];
        let albedo = b.add_texture_rgb_repeat("a", &px, 2, 2);
        let normal = b.add_texture_linear_repeat("n", &px, 2, 2);
        let mr = b.add_texture_linear_repeat("mr", &px, 2, 2);
        let mut desc = MaterialDesc::matte("pbr", [0.5, 0.5, 0.5, 1.0]);
        desc.texture = Some(albedo);
        desc.normal_texture = Some(normal);
        desc.normal_scale = 0.8;
        desc.metallic_roughness_texture = Some(mr);
        let mat = b.add_material(&desc);
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
            normals: vec![[0.0, 1.0, 0.0]; 3],
            colors: vec![],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            indices: vec![0, 1, 2],
        };
        let m = b.add_mesh("m", &mesh, mat).unwrap();
        b.add_node("m", Some(m), [0.0; 3], None);
        let bytes = b.to_bytes("test", "(c) test").unwrap();
        let jlen = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bytes[20..20 + jlen]).unwrap();
        let m = &doc["materials"][0];
        assert_eq!(m["normalTexture"]["index"], 1);
        assert!((m["normalTexture"]["scale"].as_f64().unwrap() - 0.8).abs() < 1e-6);
        let pbr = &m["pbrMetallicRoughness"];
        assert_eq!(pbr["metallicRoughnessTexture"]["index"], 2);
        assert_eq!(pbr["metallicFactor"], 1.0);
        assert_eq!(pbr["roughnessFactor"], 1.0);
        assert_eq!(doc["textures"][1]["sampler"], 1);
    }
}
