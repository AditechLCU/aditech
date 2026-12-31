//! 3D models. OBJ, STL, PLY, glTF/GLB and 3MF are read and written in Rust.
//! FBX, DAE (Collada) and BLEND go through Blender when it is installed:
//! Blender turns them into GLB (or GLB into them) and Rust does the rest.

use crate::engine::jobs::{JobCtx, TaskOutput};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Read natively.
pub const READ_NATIVE: &[&str] = &["obj", "stl", "ply", "glb", "gltf", "3mf"];
/// Written natively.
pub const WRITE_NATIVE: &[&str] = &["obj", "stl", "ply", "glb", "gltf", "3mf"];
/// Need Blender (as input or output).
pub const VIA_BLENDER: &[&str] = &["fbx", "dae", "blend"];
pub const OUTPUTS: &[&str] = &["glb", "gltf", "obj", "stl", "ply", "3mf", "fbx", "dae", "blend"];

const MAX_TRIS: usize = 50_000_000;

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub name: String,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    /// base colour of the material (RGBA, 0..1)
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Default)]
pub struct Scene {
    pub meshes: Vec<Mesh>,
}

impl Scene {
    pub fn triangles(&self) -> usize {
        self.meshes.iter().map(|m| m.indices.len() / 3).sum()
    }
    pub fn vertices(&self) -> usize {
        self.meshes.iter().map(|m| m.positions.len()).sum()
    }
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut it = self.meshes.iter().flat_map(|m| m.positions.iter());
        let first = *it.next()?;
        let (mut lo, mut hi) = (first, first);
        for p in it {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    }
    fn validate(&self) -> Result<(), String> {
        if self.meshes.is_empty() || self.triangles() == 0 {
            return Err("model_empty".into());
        }
        if self.triangles() > MAX_TRIS {
            return Err("model_too_big".into());
        }
        for m in &self.meshes {
            let n = m.positions.len() as u32;
            if m.indices.iter().any(|&i| i >= n) {
                return Err("model_damaged".into());
            }
        }
        Ok(())
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

// ------------------------------------------------------------------ reading

pub fn load(path: &Path) -> Result<Scene, String> {
    let ext = ext_of(path);
    let s = match ext.as_str() {
        "obj" => load_obj(path)?,
        "stl" => load_stl(path)?,
        "ply" => load_ply(path)?,
        "glb" | "gltf" => load_gltf(path)?,
        "3mf" => load_3mf(path)?,
        _ => return Err(format!("unsupported_model:{ext}")),
    };
    s.validate()?;
    Ok(s)
}

fn load_obj(path: &Path) -> Result<Scene, String> {
    let (models, mats) = tobj::load_obj(path, &tobj::GPU_LOAD_OPTIONS).map_err(|e| format!("model_damaged: {e}"))?;
    let mats = mats.unwrap_or_default();
    let mut s = Scene::default();
    for m in models {
        let me = m.mesh;
        let pos: Vec<[f32; 3]> = me.positions.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        let nor: Vec<[f32; 3]> = if me.normals.len() == me.positions.len() { me.normals.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect() } else { vec![] };
        let uv: Vec<[f32; 2]> = if me.texcoords.len() / 2 == pos.len() { me.texcoords.chunks_exact(2).map(|c| [c[0], c[1]]).collect() } else { vec![] };
        let col: Vec<[f32; 4]> = if me.vertex_color.len() == me.positions.len() { me.vertex_color.chunks_exact(3).map(|c| [c[0], c[1], c[2], 1.0]).collect() } else { vec![] };
        let color = me.material_id.and_then(|i| mats.get(i)).and_then(|m| m.diffuse).map(|d| [d[0], d[1], d[2], 1.0]);
        s.meshes.push(Mesh { name: m.name, positions: pos, normals: nor, uvs: uv, colors: col, indices: me.indices, color });
    }
    Ok(s)
}

fn load_stl(path: &Path) -> Result<Scene, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let m = stl_io::read_stl(&mut f).map_err(|e| format!("model_damaged: {e}"))?;
    let positions: Vec<[f32; 3]> = m.vertices.iter().map(|v| [v[0], v[1], v[2]]).collect();
    let mut indices = Vec::with_capacity(m.faces.len() * 3);
    for f in &m.faces {
        for &i in &f.vertices {
            indices.push(i as u32);
        }
    }
    let name = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    Ok(Scene { meshes: vec![Mesh { name, positions, indices, ..Default::default() }] })
}

// ---- PLY (ascii, binary little / big endian)

#[derive(Clone, Copy, PartialEq, Debug)]
enum PlyType {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}

fn ply_type(s: &str) -> Option<PlyType> {
    Some(match s {
        "char" | "int8" => PlyType::I8,
        "uchar" | "uint8" => PlyType::U8,
        "short" | "int16" => PlyType::I16,
        "ushort" | "uint16" => PlyType::U16,
        "int" | "int32" => PlyType::I32,
        "uint" | "uint32" => PlyType::U32,
        "float" | "float32" => PlyType::F32,
        "double" | "float64" => PlyType::F64,
        _ => return None,
    })
}

#[derive(Debug)]
struct PlyProp {
    name: String,
    ty: PlyType,
    /// list count type
    list: Option<PlyType>,
}

struct PlyElem {
    name: String,
    count: usize,
    props: Vec<PlyProp>,
}

fn read_bin(r: &mut impl Read, t: PlyType, be: bool) -> Result<f64, String> {
    let size = match t {
        PlyType::I8 | PlyType::U8 => 1,
        PlyType::I16 | PlyType::U16 => 2,
        PlyType::I32 | PlyType::U32 | PlyType::F32 => 4,
        PlyType::F64 => 8,
    };
    let mut b = [0u8; 8];
    r.read_exact(&mut b[..size]).map_err(|_| "model_damaged".to_string())?;
    if be {
        b[..size].reverse();
    }
    Ok(match t {
        PlyType::I8 => b[0] as i8 as f64,
        PlyType::U8 => b[0] as f64,
        PlyType::I16 => i16::from_le_bytes([b[0], b[1]]) as f64,
        PlyType::U16 => u16::from_le_bytes([b[0], b[1]]) as f64,
        PlyType::I32 => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        PlyType::U32 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        PlyType::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        PlyType::F64 => f64::from_le_bytes(b),
    })
}

fn load_ply(path: &Path) -> Result<Scene, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut r = BufReader::new(f);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if line.trim() != "ply" {
        return Err("model_damaged".into());
    }
    let mut format = String::new();
    let mut elems: Vec<PlyElem> = Vec::new();
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
            return Err("model_damaged".into());
        }
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.as_slice() {
            ["format", f, ..] => format = f.to_string(),
            ["element", n, c] => elems.push(PlyElem { name: n.to_string(), count: c.parse().map_err(|_| "model_damaged")?, props: vec![] }),
            ["property", "list", ct, it, name] => {
                let e = elems.last_mut().ok_or("model_damaged")?;
                e.props.push(PlyProp { name: name.to_string(), ty: ply_type(it).ok_or("model_damaged")?, list: Some(ply_type(ct).ok_or("model_damaged")?) });
            }
            ["property", ty, name] => {
                let e = elems.last_mut().ok_or("model_damaged")?;
                e.props.push(PlyProp { name: name.to_string(), ty: ply_type(ty).ok_or("model_damaged")?, list: None });
            }
            ["end_header"] => break,
            _ => {}
        }
    }
    let ascii = format == "ascii";
    let be = format == "binary_big_endian";
    let mut mesh = Mesh { name: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), ..Default::default() };
    let mut words: std::vec::IntoIter<String> = Vec::new().into_iter();
    let mut next_ascii = |r: &mut BufReader<std::fs::File>| -> Result<f64, String> {
        loop {
            if let Some(w) = words.next() {
                return w.parse::<f64>().map_err(|_| "model_damaged".to_string());
            }
            let mut l = String::new();
            if r.read_line(&mut l).map_err(|e| e.to_string())? == 0 {
                return Err("model_damaged".into());
            }
            words = l.split_whitespace().map(String::from).collect::<Vec<_>>().into_iter();
        }
    };
    for e in &elems {
        let is_v = e.name == "vertex";
        let is_f = e.name == "face";
        if e.count > 200_000_000 {
            return Err("model_too_big".into());
        }
        for _ in 0..e.count {
            let mut vals: HashMap<&str, f64> = HashMap::new();
            let mut face: Vec<u32> = Vec::new();
            for p in &e.props {
                if let Some(ct) = p.list {
                    let n = if ascii { next_ascii(&mut r)? } else { read_bin(&mut r, ct, be)? } as usize;
                    if n > 1000 {
                        return Err("model_damaged".into());
                    }
                    for _ in 0..n {
                        let v = if ascii { next_ascii(&mut r)? } else { read_bin(&mut r, p.ty, be)? };
                        if is_f && (p.name == "vertex_indices" || p.name == "vertex_index") {
                            face.push(v as u32);
                        }
                    }
                } else {
                    let v = if ascii { next_ascii(&mut r)? } else { read_bin(&mut r, p.ty, be)? };
                    let v = if matches!(p.ty, PlyType::U8) && matches!(p.name.as_str(), "red" | "green" | "blue" | "alpha") { v / 255.0 } else { v };
                    vals.insert(p.name.as_str(), v);
                }
            }
            if is_v {
                let g = |k: &str| vals.get(k).copied().unwrap_or(0.0) as f32;
                mesh.positions.push([g("x"), g("y"), g("z")]);
                if vals.contains_key("nx") {
                    mesh.normals.push([g("nx"), g("ny"), g("nz")]);
                }
                if vals.contains_key("s") || vals.contains_key("u") || vals.contains_key("texture_u") {
                    let u = vals.get("s").or(vals.get("u")).or(vals.get("texture_u")).copied().unwrap_or(0.0) as f32;
                    let v = vals.get("t").or(vals.get("v")).or(vals.get("texture_v")).copied().unwrap_or(0.0) as f32;
                    mesh.uvs.push([u, v]);
                }
                if vals.contains_key("red") {
                    mesh.colors.push([g("red"), g("green"), g("blue"), vals.get("alpha").copied().unwrap_or(1.0) as f32]);
                }
            } else if is_f {
                for k in 1..face.len().saturating_sub(1) {
                    mesh.indices.extend_from_slice(&[face[0], face[k], face[k + 1]]);
                }
            }
        }
    }
    let n = mesh.positions.len();
    if mesh.normals.len() != n {
        mesh.normals.clear();
    }
    if mesh.uvs.len() != n {
        mesh.uvs.clear();
    }
    if mesh.colors.len() != n {
        mesh.colors.clear();
    }
    Ok(Scene { meshes: vec![mesh] })
}

// ---- glTF / GLB

type Mat4 = [[f32; 4]; 4];

fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut r = [[0.0; 4]; 4];
    for c in 0..4 {
        for row in 0..4 {
            r[c][row] = (0..4).map(|k| a[k][row] * b[c][k]).sum();
        }
    }
    r
}

fn xform(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    let mut o = [0.0; 3];
    for (row, out) in o.iter_mut().enumerate() {
        *out = m[0][row] * p[0] + m[1][row] * p[1] + m[2][row] * p[2] + m[3][row];
    }
    o
}

fn xform_dir(m: &Mat4, d: [f32; 3]) -> [f32; 3] {
    // fine for rotation + uniform scale; renormalised below
    let mut o = [0.0; 3];
    for (row, out) in o.iter_mut().enumerate() {
        *out = m[0][row] * d[0] + m[1][row] * d[1] + m[2][row] * d[2];
    }
    normalize(o)
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}

fn load_gltf(path: &Path) -> Result<Scene, String> {
    let (doc, buffers, _) = gltf::import(path).map_err(|e| format!("model_damaged: {e}"))?;
    let mut s = Scene::default();
    let ident: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    fn walk(n: gltf::Node, parent: &Mat4, bufs: &[gltf::buffer::Data], out: &mut Scene, depth: u32) {
        if depth > 64 {
            return;
        }
        let m = mat_mul(parent, &n.transform().matrix());
        if let Some(mesh) = n.mesh() {
            for (pi, prim) in mesh.primitives().enumerate() {
                if prim.mode() != gltf::mesh::Mode::Triangles {
                    continue;
                }
                let r = prim.reader(|b| bufs.get(b.index()).map(|d| &d.0[..]));
                let Some(pos) = r.read_positions() else { continue };
                let positions: Vec<[f32; 3]> = pos.map(|p| xform(&m, p)).collect();
                let normals: Vec<[f32; 3]> = r.read_normals().map(|it| it.map(|d| xform_dir(&m, d)).collect()).unwrap_or_default();
                let uvs: Vec<[f32; 2]> = r.read_tex_coords(0).map(|t| t.into_f32().collect()).unwrap_or_default();
                let colors: Vec<[f32; 4]> = r.read_colors(0).map(|c| c.into_rgba_f32().collect()).unwrap_or_default();
                let indices: Vec<u32> = match r.read_indices() {
                    Some(i) => i.into_u32().collect(),
                    None => (0..positions.len() as u32).collect(),
                };
                let color = Some(prim.material().pbr_metallic_roughness().base_color_factor());
                let name = format!("{}{}", mesh.name().or(n.name()).unwrap_or("mesh"), if pi > 0 { format!("_{pi}") } else { String::new() });
                let n_ok = normals.len() == positions.len();
                let uv_ok = uvs.len() == positions.len();
                let c_ok = colors.len() == positions.len();
                out.meshes.push(Mesh { name, normals: if n_ok { normals } else { vec![] }, uvs: if uv_ok { uvs } else { vec![] }, colors: if c_ok { colors } else { vec![] }, positions, indices, color });
            }
        }
        for c in n.children() {
            walk(c, &m, bufs, out, depth + 1);
        }
    }
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).ok_or("model_empty")?;
    for n in scene.nodes() {
        walk(n, &ident, &buffers, &mut s, 0);
    }
    Ok(s)
}

// ---- 3MF

fn attr(e: &quick_xml::events::BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| AsRef::<str>::as_ref(&a.key.local_name()) == key).and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok().map(|v| v.to_string()))
}

fn parse_3mf_transform(s: &str) -> Option<Mat4> {
    let v: Vec<f32> = s.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() != 12 {
        return None;
    }
    // 3MF: row vectors m00 m01 m02 / m10 m11 m12 / m20 m21 m22 / m30 m31 m32
    Some([[v[0], v[1], v[2], 0.0], [v[3], v[4], v[5], 0.0], [v[6], v[7], v[8], 0.0], [v[9], v[10], v[11], 1.0]])
}

fn load_3mf(path: &Path) -> Result<Scene, String> {
    use quick_xml::events::Event;
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(f).map_err(|_| "model_damaged".to_string())?;
    let name = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().map(|f| f.name().map(|n| n.to_string()).unwrap_or_default()))
        .find(|n| n.to_lowercase().ends_with(".model"))
        .ok_or("model_damaged")?;
    let mut xml = String::new();
    z.by_name(&name).map_err(|e| e.to_string())?.take(2_000_000_000).read_to_string(&mut xml).map_err(|_| "model_damaged".to_string())?;
    struct Obj {
        mesh: Mesh,
        comps: Vec<(String, Option<Mat4>)>,
    }
    let mut objs: HashMap<String, Obj> = HashMap::new();
    let mut items: Vec<(String, Option<Mat4>)> = Vec::new();
    let mut colors: HashMap<String, [f32; 4]> = HashMap::new();
    let mut cur: Option<(String, Obj)> = None;
    let mut rd = quick_xml::Reader::from_str(&xml);
    loop {
        match rd.read_event().map_err(|_| "model_damaged".to_string())? {
            Event::Start(e) | Event::Empty(e) => {
                let ln = e.local_name();
                match AsRef::<str>::as_ref(&ln) {
                    "object" => {
                        let id = attr(&e, "id").unwrap_or_default();
                        let color = attr(&e, "pid").and_then(|p| colors.get(&p).copied());
                        cur = Some((id.clone(), Obj { mesh: Mesh { name: attr(&e, "name").unwrap_or(format!("object {id}")), color, ..Default::default() }, comps: vec![] }));
                    }
                    "vertex" => {
                        if let Some((_, o)) = cur.as_mut() {
                            let g = |k: &str| attr(&e, k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
                            o.mesh.positions.push([g("x"), g("y"), g("z")]);
                        }
                    }
                    "triangle" => {
                        if let Some((_, o)) = cur.as_mut() {
                            let g = |k: &str| attr(&e, k).and_then(|v| v.parse::<u32>().ok()).unwrap_or(u32::MAX);
                            o.mesh.indices.extend_from_slice(&[g("v1"), g("v2"), g("v3")]);
                        }
                    }
                    "component" => {
                        if let Some((_, o)) = cur.as_mut() {
                            o.comps.push((attr(&e, "objectid").unwrap_or_default(), attr(&e, "transform").and_then(|t| parse_3mf_transform(&t))));
                        }
                    }
                    "item" => items.push((attr(&e, "objectid").unwrap_or_default(), attr(&e, "transform").and_then(|t| parse_3mf_transform(&t)))),
                    "basematerials" => {}
                    "base" => {
                        // first base material colour of a group, e.g. #FF0000FF
                        if let Some(c) = attr(&e, "displaycolor") {
                            let h = c.trim_start_matches('#');
                            let p = |i: usize| u8::from_str_radix(h.get(i..i + 2).unwrap_or("ff"), 16).unwrap_or(255) as f32 / 255.0;
                            colors.entry("__last".into()).or_insert([p(0), p(2), p(4), if h.len() >= 8 { p(6) } else { 1.0 }]);
                        }
                    }
                    _ => {}
                }
                if AsRef::<str>::as_ref(&ln) == "basematerials" {
                    if let Some(id) = attr(&e, "id") {
                        colors.remove("__last");
                        colors.insert(format!("__group:{id}"), [1.0; 4]);
                    }
                }
            }
            Event::End(e) => {
                let ln = e.local_name();
                if AsRef::<str>::as_ref(&ln) == "object" {
                    if let Some((id, o)) = cur.take() {
                        objs.insert(id, o);
                    }
                } else if AsRef::<str>::as_ref(&ln) == "basematerials" {
                    if let Some(c) = colors.remove("__last") {
                        let key = colors.keys().find(|k| k.starts_with("__group:")).cloned();
                        if let Some(k) = key {
                            colors.remove(&k);
                            colors.insert(k.trim_start_matches("__group:").to_string(), c);
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let ident: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    fn emit(id: &str, m: &Mat4, objs: &HashMap<String, Obj>, out: &mut Scene, depth: u32) {
        let Some(o) = objs.get(id) else { return };
        if depth > 16 {
            return;
        }
        if !o.mesh.indices.is_empty() {
            let mut me = o.mesh.clone();
            me.positions = me.positions.iter().map(|p| xform(m, *p)).collect();
            out.meshes.push(me);
        }
        for (cid, t) in &o.comps {
            let cm = t.map(|t| mat_mul(m, &t)).unwrap_or(*m);
            emit(cid, &cm, objs, out, depth + 1);
        }
    }
    let mut s = Scene::default();
    if items.is_empty() {
        items = objs.keys().map(|k| (k.clone(), None)).collect();
    }
    for (id, t) in &items {
        emit(id, &t.unwrap_or(ident), &objs, &mut s, 0);
    }
    Ok(s)
}

// ------------------------------------------------------------------ processing

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ModelOptions {
    pub format: String,
    /// multiply all coordinates
    pub scale: f32,
    /// move the model so its bounding box is centred on the origin
    pub center: bool,
    /// "" | "y_to_z" | "z_to_y"
    pub up_axis: String,
    pub recompute_normals: bool,
    /// merge identical vertices
    pub weld: bool,
    /// STL: ascii instead of binary
    pub stl_ascii: bool,
    pub output_dir: String,
    pub suffix: String,
    #[serde(skip)]
    pub blender: Option<PathBuf>,
}

pub fn process(s: &mut Scene, o: &ModelOptions) {
    let scale = if o.scale > 0.0 && (o.scale - 1.0).abs() > 1e-9 { o.scale } else { 1.0 };
    let swap = o.up_axis.as_str();
    for m in &mut s.meshes {
        for p in &mut m.positions {
            *p = [p[0] * scale, p[1] * scale, p[2] * scale];
            match swap {
                // Y-up -> Z-up: (x, y, z) -> (x, -z, y)
                "y_to_z" => *p = [p[0], -p[2], p[1]],
                "z_to_y" => *p = [p[0], p[2], -p[1]],
                _ => {}
            }
        }
        for n in &mut m.normals {
            match swap {
                "y_to_z" => *n = [n[0], -n[2], n[1]],
                "z_to_y" => *n = [n[0], n[2], -n[1]],
                _ => {}
            }
        }
    }
    if o.center {
        if let Some((lo, hi)) = s.bounds() {
            let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
            for m in &mut s.meshes {
                for p in &mut m.positions {
                    *p = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
                }
            }
        }
    }
    for m in &mut s.meshes {
        if o.weld {
            weld(m);
        }
        if o.recompute_normals || (m.normals.is_empty() && needs_normals(&o.format)) {
            smooth_normals(m);
        }
    }
}

fn needs_normals(fmt: &str) -> bool {
    matches!(fmt, "glb" | "gltf" | "obj" | "fbx" | "dae" | "blend")
}

pub fn weld(m: &mut Mesh) {
    let q = |v: f32| (v * 1e5).round() as i64;
    let mut map: HashMap<Vec<i64>, u32> = HashMap::new();
    let mut remap = vec![0u32; m.positions.len()];
    let mut nm = Mesh { name: m.name.clone(), color: m.color, ..Default::default() };
    for i in 0..m.positions.len() {
        let mut key: Vec<i64> = m.positions[i].iter().map(|&v| q(v)).collect();
        if let Some(n) = m.normals.get(i) {
            key.extend(n.iter().map(|&v| q(v)));
        }
        if let Some(t) = m.uvs.get(i) {
            key.extend(t.iter().map(|&v| q(v)));
        }
        if let Some(c) = m.colors.get(i) {
            key.extend(c.iter().map(|&v| q(v)));
        }
        let idx = *map.entry(key).or_insert_with(|| {
            nm.positions.push(m.positions[i]);
            if let Some(n) = m.normals.get(i) {
                nm.normals.push(*n);
            }
            if let Some(t) = m.uvs.get(i) {
                nm.uvs.push(*t);
            }
            if let Some(c) = m.colors.get(i) {
                nm.colors.push(*c);
            }
            nm.positions.len() as u32 - 1
        });
        remap[i] = idx;
    }
    nm.indices = m.indices.iter().map(|&i| remap[i as usize]).collect();
    // drop triangles that collapsed to a line
    let mut keep = Vec::with_capacity(nm.indices.len());
    for t in nm.indices.chunks_exact(3) {
        if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
            keep.extend_from_slice(t);
        }
    }
    nm.indices = keep;
    *m = nm;
}

pub fn smooth_normals(m: &mut Mesh) {
    let mut acc = vec![[0.0f32; 3]; m.positions.len()];
    for t in m.indices.chunks_exact(3) {
        let (a, b, c) = (m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for &i in t {
            let s = &mut acc[i as usize];
            s[0] += n[0];
            s[1] += n[1];
            s[2] += n[2];
        }
    }
    m.normals = acc.into_iter().map(normalize).collect();
}

fn face_normal(m: &Mesh, t: &[u32]) -> [f32; 3] {
    let (a, b, c) = (m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]);
    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
}

// ------------------------------------------------------------------ writing

pub fn write(s: &Scene, fmt: &str, dest: &Path, o: &ModelOptions) -> Result<Vec<PathBuf>, String> {
    let mut extra = Vec::new();
    let data = match fmt {
        "glb" => to_glb(s)?,
        "gltf" => to_gltf_embedded(s)?.into_bytes(),
        "stl" => {
            if o.stl_ascii {
                to_stl_ascii(s).into_bytes()
            } else {
                to_stl_binary(s)
            }
        }
        "ply" => to_ply(s),
        "3mf" => to_3mf(s)?,
        "obj" => {
            let mtl_name = format!("{}.mtl", dest.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or("model".into()));
            let (obj, mtl) = to_obj(s, &mtl_name);
            if let Some(mtl) = mtl {
                let p = dest.with_file_name(&mtl_name);
                crate::converters::image::write_atomic(&p, mtl.as_bytes())?;
                extra.push(p);
            }
            obj.into_bytes()
        }
        _ => return Err(format!("unsupported_model:{fmt}")),
    };
    crate::converters::image::write_atomic(dest, &data)?;
    let mut v = vec![dest.to_path_buf()];
    v.extend(extra);
    Ok(v)
}

fn to_obj(s: &Scene, mtl_name: &str) -> (String, Option<String>) {
    use std::fmt::Write as _;
    let mut o = String::from("# Aditech AllConvert\n");
    let any_color = s.meshes.iter().any(|m| m.color.is_some());
    let mut mtl = String::new();
    if any_color {
        let _ = writeln!(o, "mtllib {mtl_name}");
    }
    let (mut vb, mut tb, mut nb) = (1u32, 1u32, 1u32);
    for (mi, m) in s.meshes.iter().enumerate() {
        let _ = writeln!(o, "o {}", if m.name.is_empty() { format!("mesh{mi}") } else { m.name.replace(char::is_whitespace, "_") });
        for (i, p) in m.positions.iter().enumerate() {
            if let Some(c) = m.colors.get(i) {
                let _ = writeln!(o, "v {} {} {} {} {} {}", p[0], p[1], p[2], c[0], c[1], c[2]);
            } else {
                let _ = writeln!(o, "v {} {} {}", p[0], p[1], p[2]);
            }
        }
        for t in &m.uvs {
            let _ = writeln!(o, "vt {} {}", t[0], t[1]);
        }
        for n in &m.normals {
            let _ = writeln!(o, "vn {} {} {}", n[0], n[1], n[2]);
        }
        if let Some(c) = m.color {
            let _ = writeln!(o, "usemtl mat{mi}");
            let _ = writeln!(mtl, "newmtl mat{mi}\nKd {} {} {}\nd {}\n", c[0], c[1], c[2], c[3]);
        }
        let (hn, ht) = (!m.normals.is_empty(), !m.uvs.is_empty());
        for t in m.indices.chunks_exact(3) {
            o.push('f');
            for &i in t {
                let (v, tt, n) = (vb + i, tb + i, nb + i);
                let _ = match (ht, hn) {
                    (true, true) => write!(o, " {v}/{tt}/{n}"),
                    (false, true) => write!(o, " {v}//{n}"),
                    (true, false) => write!(o, " {v}/{tt}"),
                    _ => write!(o, " {v}"),
                };
            }
            o.push('\n');
        }
        vb += m.positions.len() as u32;
        tb += m.uvs.len() as u32;
        nb += m.normals.len() as u32;
    }
    (o, if any_color { Some(mtl) } else { None })
}

fn to_stl_binary(s: &Scene) -> Vec<u8> {
    let tris = s.triangles();
    let mut out = Vec::with_capacity(84 + tris * 50);
    let mut header = [0u8; 80];
    let h = b"Aditech AllConvert binary STL";
    header[..h.len()].copy_from_slice(h);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(tris as u32).to_le_bytes());
    for m in &s.meshes {
        for t in m.indices.chunks_exact(3) {
            let n = face_normal(m, t);
            for v in n.iter().chain(t.iter().flat_map(|&i| m.positions[i as usize].iter())) {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&[0, 0]);
        }
    }
    out
}

fn to_stl_ascii(s: &Scene) -> String {
    use std::fmt::Write as _;
    let mut o = String::from("solid aditech\n");
    for m in &s.meshes {
        for t in m.indices.chunks_exact(3) {
            let n = face_normal(m, t);
            let _ = writeln!(o, "  facet normal {:e} {:e} {:e}\n    outer loop", n[0], n[1], n[2]);
            for &i in t {
                let p = m.positions[i as usize];
                let _ = writeln!(o, "      vertex {:e} {:e} {:e}", p[0], p[1], p[2]);
            }
            o.push_str("    endloop\n  endfacet\n");
        }
    }
    o.push_str("endsolid aditech\n");
    o
}

fn to_ply(s: &Scene) -> Vec<u8> {
    let nv = s.vertices();
    let nf = s.triangles();
    let hn = s.meshes.iter().all(|m| !m.normals.is_empty());
    let ht = s.meshes.iter().all(|m| !m.uvs.is_empty());
    let hc = s.meshes.iter().all(|m| !m.colors.is_empty() || m.color.is_some());
    let mut h = format!("ply\nformat binary_little_endian 1.0\ncomment Aditech AllConvert\nelement vertex {nv}\nproperty float x\nproperty float y\nproperty float z\n");
    if hn {
        h.push_str("property float nx\nproperty float ny\nproperty float nz\n");
    }
    if ht {
        h.push_str("property float s\nproperty float t\n");
    }
    if hc {
        h.push_str("property uchar red\nproperty uchar green\nproperty uchar blue\nproperty uchar alpha\n");
    }
    h.push_str(&format!("element face {nf}\nproperty list uchar uint vertex_indices\nend_header\n"));
    let mut out = h.into_bytes();
    for m in &s.meshes {
        for i in 0..m.positions.len() {
            for v in m.positions[i] {
                out.extend_from_slice(&v.to_le_bytes());
            }
            if hn {
                for v in m.normals[i] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            if ht {
                for v in m.uvs[i] {
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
            if hc {
                let c = m.colors.get(i).copied().or(m.color).unwrap_or([1.0; 4]);
                for v in c {
                    out.push((v.clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
        }
    }
    let mut base = 0u32;
    for m in &s.meshes {
        for t in m.indices.chunks_exact(3) {
            out.push(3);
            for &i in t {
                out.extend_from_slice(&(base + i).to_le_bytes());
            }
        }
        base += m.positions.len() as u32;
    }
    out
}

fn to_3mf(s: &Scene) -> Result<Vec<u8>, String> {
    use std::fmt::Write as _;
    let mut model = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<model unit=\"millimeter\" xml:lang=\"en-US\" xmlns=\"http://schemas.microsoft.com/3dmanufacturing/core/2015/02\">\n <resources>\n");
    let colored = s.meshes.iter().any(|m| m.color.is_some());
    if colored {
        model.push_str("  <basematerials id=\"1000\">\n");
        for m in &s.meshes {
            let c = m.color.unwrap_or([0.8, 0.8, 0.8, 1.0]);
            let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let _ = writeln!(model, "   <base name=\"{}\" displaycolor=\"#{:02X}{:02X}{:02X}{:02X}\"/>", xml_esc(&m.name), b(c[0]), b(c[1]), b(c[2]), b(c[3]));
        }
        model.push_str("  </basematerials>\n");
    }
    for (i, m) in s.meshes.iter().enumerate() {
        let id = i + 1;
        let mat = if colored { format!(" pid=\"1000\" pindex=\"{i}\"") } else { String::new() };
        let _ = writeln!(model, "  <object id=\"{id}\" name=\"{}\" type=\"model\"{mat}>\n   <mesh>\n    <vertices>", xml_esc(&m.name));
        for p in &m.positions {
            let _ = writeln!(model, "     <vertex x=\"{}\" y=\"{}\" z=\"{}\"/>", p[0], p[1], p[2]);
        }
        model.push_str("    </vertices>\n    <triangles>\n");
        for t in m.indices.chunks_exact(3) {
            let _ = writeln!(model, "     <triangle v1=\"{}\" v2=\"{}\" v3=\"{}\"/>", t[0], t[1], t[2]);
        }
        model.push_str("    </triangles>\n   </mesh>\n  </object>\n");
    }
    model.push_str(" </resources>\n <build>\n");
    for i in 0..s.meshes.len() {
        let _ = writeln!(model, "  <item objectid=\"{}\"/>", i + 1);
    }
    model.push_str(" </build>\n</model>\n");
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let files = [
            ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/></Types>\n".to_string()),
            ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Target=\"/3D/3dmodel.model\" Id=\"rel0\" Type=\"http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel\"/></Relationships>\n".to_string()),
            ("3D/3dmodel.model", model),
        ];
        for (n, d) in files {
            z.start_file(n, opt).map_err(|e| e.to_string())?;
            z.write_all(d.as_bytes()).map_err(|e| e.to_string())?;
        }
        z.finish().map_err(|e| e.to_string())?;
    }
    Ok(buf.into_inner())
}

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// glTF JSON + one binary buffer.
fn gltf_parts(s: &Scene) -> Result<(serde_json::Value, Vec<u8>), String> {
    use serde_json::json;
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accs = Vec::new();
    let mut meshes = Vec::new();
    let mut nodes = Vec::new();
    let mut mats = Vec::new();
    let mut push_view = |bin: &mut Vec<u8>, data: &[u8], target: u32| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let off = bin.len();
        bin.extend_from_slice(data);
        views.push(json!({"buffer": 0, "byteOffset": off, "byteLength": data.len(), "target": target}));
        views.len() - 1
    };
    for (mi, m) in s.meshes.iter().enumerate() {
        let f32s = |v: &mut Vec<u8>, xs: &[f32]| xs.iter().for_each(|x| v.extend_from_slice(&x.to_le_bytes()));
        let mut attrs = serde_json::Map::new();
        // positions with min / max (required)
        let mut d = Vec::with_capacity(m.positions.len() * 12);
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &m.positions {
            f32s(&mut d, p);
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let v = push_view(&mut bin, &d, 34962);
        accs.push(json!({"bufferView": v, "componentType": 5126, "count": m.positions.len(), "type": "VEC3", "min": lo, "max": hi}));
        attrs.insert("POSITION".into(), json!(accs.len() - 1));
        if !m.normals.is_empty() {
            let mut d = Vec::new();
            m.normals.iter().for_each(|n| f32s(&mut d, n));
            let v = push_view(&mut bin, &d, 34962);
            accs.push(json!({"bufferView": v, "componentType": 5126, "count": m.normals.len(), "type": "VEC3"}));
            attrs.insert("NORMAL".into(), json!(accs.len() - 1));
        }
        if !m.uvs.is_empty() {
            let mut d = Vec::new();
            m.uvs.iter().for_each(|n| f32s(&mut d, n));
            let v = push_view(&mut bin, &d, 34962);
            accs.push(json!({"bufferView": v, "componentType": 5126, "count": m.uvs.len(), "type": "VEC2"}));
            attrs.insert("TEXCOORD_0".into(), json!(accs.len() - 1));
        }
        if !m.colors.is_empty() {
            let mut d = Vec::new();
            m.colors.iter().for_each(|n| f32s(&mut d, n));
            let v = push_view(&mut bin, &d, 34962);
            accs.push(json!({"bufferView": v, "componentType": 5126, "count": m.colors.len(), "type": "VEC4"}));
            attrs.insert("COLOR_0".into(), json!(accs.len() - 1));
        }
        let mut d = Vec::with_capacity(m.indices.len() * 4);
        m.indices.iter().for_each(|i| d.extend_from_slice(&i.to_le_bytes()));
        let v = push_view(&mut bin, &d, 34963);
        accs.push(json!({"bufferView": v, "componentType": 5125, "count": m.indices.len(), "type": "SCALAR"}));
        let c = m.color.unwrap_or([0.8, 0.8, 0.8, 1.0]);
        mats.push(json!({"name": format!("mat{mi}"), "pbrMetallicRoughness": {"baseColorFactor": c, "metallicFactor": 0.0, "roughnessFactor": 0.8}, "doubleSided": true}));
        meshes.push(json!({"name": m.name, "primitives": [{"attributes": attrs, "indices": accs.len() - 1, "material": mi}]}));
        nodes.push(json!({"name": m.name, "mesh": mi}));
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let node_ids: Vec<usize> = (0..nodes.len()).collect();
    let j = json!({
        "asset": {"version": "2.0", "generator": "Aditech AllConvert"},
        "scene": 0,
        "scenes": [{"nodes": node_ids}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": mats,
        "accessors": accs,
        "bufferViews": views,
        "buffers": [{"byteLength": bin.len()}],
    });
    Ok((j, bin))
}

pub fn to_glb(s: &Scene) -> Result<Vec<u8>, String> {
    let (j, bin) = gltf_parts(s)?;
    let mut js = serde_json::to_vec(&j).map_err(|e| e.to_string())?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

fn to_gltf_embedded(s: &Scene) -> Result<String, String> {
    let (mut j, bin) = gltf_parts(s)?;
    let uri = format!("data:application/octet-stream;base64,{}", base64::engine::general_purpose::STANDARD.encode(&bin));
    j["buffers"][0]["uri"] = serde_json::Value::String(uri);
    serde_json::to_string_pretty(&j).map_err(|e| e.to_string())
}

// ------------------------------------------------------------------ Blender bridge

const BLENDER_SCRIPT: &str = r#"
import bpy, sys, os
argv = sys.argv[sys.argv.index("--") + 1:]
src, dst = argv[0], argv[1]
ie = os.path.splitext(src)[1].lower()
oe = os.path.splitext(dst)[1].lower()
def has(mod, name):
    return name in dir(mod)
if ie == ".blend":
    bpy.ops.wm.open_mainfile(filepath=src)
else:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if ie in (".glb", ".gltf"):
        bpy.ops.import_scene.gltf(filepath=src)
    elif ie == ".fbx":
        bpy.ops.import_scene.fbx(filepath=src)
    elif ie == ".dae":
        if not has(bpy.ops.wm, "collada_import"):
            print("ALLCONVERT_ERROR dae_unsupported_blender"); sys.exit(3)
        bpy.ops.wm.collada_import(filepath=src)
    elif ie == ".obj":
        bpy.ops.wm.obj_import(filepath=src)
    elif ie == ".stl":
        (bpy.ops.wm.stl_import if has(bpy.ops.wm, "stl_import") else bpy.ops.import_mesh.stl)(filepath=src)
    elif ie == ".ply":
        bpy.ops.wm.ply_import(filepath=src)
    else:
        print("ALLCONVERT_ERROR unsupported_input"); sys.exit(3)
if oe == ".glb":
    bpy.ops.export_scene.gltf(filepath=dst, export_format="GLB")
elif oe == ".fbx":
    bpy.ops.export_scene.fbx(filepath=dst)
elif oe == ".dae":
    if not has(bpy.ops.wm, "collada_export"):
        print("ALLCONVERT_ERROR dae_unsupported_blender"); sys.exit(3)
    bpy.ops.wm.collada_export(filepath=dst)
elif oe == ".blend":
    bpy.ops.wm.save_as_mainfile(filepath=dst, compress=True)
elif oe == ".obj":
    bpy.ops.wm.obj_export(filepath=dst)
else:
    print("ALLCONVERT_ERROR unsupported_output"); sys.exit(3)
print("ALLCONVERT_OK")
"#;

/// Runs Blender in the background to convert `src` into `dst` (by extension).
pub fn blender_convert(blender: &Path, src: &Path, dst: &Path, scratch: &Path, ctx: Option<&JobCtx>) -> Result<(), String> {
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let script = scratch.join("allconvert_blender.py");
    std::fs::write(&script, BLENDER_SCRIPT).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(blender);
    cmd.arg("-b").arg("--factory-startup").arg("--python-exit-code").arg("2").arg("-P").arg(&script).arg("--").arg(src).arg(dst);
    cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).stdin(std::process::Stdio::null());
    crate::engine::deps::hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| format!("cannot start Blender: {e}"))?;
    let out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut o) = out {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let err = child.stderr.take();
    let ereader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut o) = err {
            let _ = o.read_to_string(&mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    let status = loop {
        if let Some(c) = ctx {
            if c.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(crate::engine::jobs::CANCELLED.into());
            }
            let t = start.elapsed().as_secs_f32();
            c.progress((0.1 + 0.7 * (t / (t + 20.0))).min(0.85), "blender");
        }
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st;
        }
        if start.elapsed() > Duration::from_secs(900) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("timeout".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let so = reader.join().unwrap_or_default();
    let se = ereader.join().unwrap_or_default();
    if let Some(l) = so.lines().find(|l| l.starts_with("ALLCONVERT_ERROR ")) {
        return Err(l.trim_start_matches("ALLCONVERT_ERROR ").trim().to_string());
    }
    if !status.success() || !dst.is_file() {
        let tail: String = se.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
        return Err(format!("blender_failed: {tail}"));
    }
    Ok(())
}

/// Loads anything we know, using Blender for FBX / DAE / BLEND.
pub fn load_any(src: &Path, blender: Option<&Path>, scratch: &Path, ctx: Option<&JobCtx>) -> Result<Scene, String> {
    let ext = ext_of(src);
    if VIA_BLENDER.contains(&ext.as_str()) {
        let b = blender.ok_or_else(|| format!("need_engine:blender:{}", ext.to_uppercase()))?;
        let glb = scratch.join("via-blender.glb");
        blender_convert(b, src, &glb, scratch, ctx)?;
        let s = load(&glb)?;
        Ok(s)
    } else {
        load(src)
    }
}

// ------------------------------------------------------------------ info / preview / task

#[derive(Debug, Serialize)]
pub struct ModelInfo {
    pub format: String,
    pub meshes: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub size: [f32; 3],
    pub has_normals: bool,
    pub has_uvs: bool,
    pub has_colors: bool,
    pub materials: usize,
    pub names: Vec<String>,
}

pub fn info(s: &Scene, format: &str) -> ModelInfo {
    let (lo, hi) = s.bounds().unwrap_or(([0.0; 3], [0.0; 3]));
    let mut cols: Vec<[u32; 4]> = s.meshes.iter().filter_map(|m| m.color).map(|c| c.map(|v| (v * 1000.0) as u32)).collect();
    cols.sort();
    cols.dedup();
    ModelInfo {
        format: format.into(),
        meshes: s.meshes.len(),
        vertices: s.vertices(),
        triangles: s.triangles(),
        min: lo,
        max: hi,
        size: [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
        has_normals: s.meshes.iter().any(|m| !m.normals.is_empty()),
        has_uvs: s.meshes.iter().any(|m| !m.uvs.is_empty()),
        has_colors: s.meshes.iter().any(|m| !m.colors.is_empty()),
        materials: cols.len(),
        names: s.meshes.iter().take(50).map(|m| m.name.clone()).collect(),
    }
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub info: ModelInfo,
    /// GLB as base64, ready for three.js
    pub glb: String,
}

pub fn preview(src: &Path, blender: Option<&Path>, scratch: &Path) -> Result<Preview, String> {
    let mut s = load_any(src, blender, scratch, None)?;
    let inf = info(&s, &ext_of(src));
    for m in &mut s.meshes {
        if m.normals.is_empty() {
            smooth_normals(m);
        }
    }
    if s.triangles() > 3_000_000 {
        return Err("preview_too_big".into());
    }
    let glb = to_glb(&s)?;
    let _ = std::fs::remove_dir_all(scratch);
    Ok(Preview { info: inf, glb: base64::engine::general_purpose::STANDARD.encode(glb) })
}

#[derive(Debug, Serialize)]
pub struct ModelResult {
    pub files: Vec<String>,
    pub triangles: usize,
    pub vertices: usize,
    pub size_before: u64,
    pub size_after: u64,
}

pub fn convert(src: &Path, o: &ModelOptions, default_dir: &str, scratch: &Path, ctx: Option<&JobCtx>) -> Result<ModelResult, String> {
    let fmt = o.format.to_lowercase();
    if !OUTPUTS.contains(&fmt.as_str()) {
        return Err(format!("unsupported_model:{fmt}"));
    }
    std::fs::create_dir_all(scratch).map_err(|e| e.to_string())?;
    let size_before = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    if let Some(c) = ctx {
        c.progress(0.05, "reading");
    }
    let mut s = load_any(src, o.blender.as_deref(), scratch, ctx)?;
    if let Some(c) = ctx {
        c.check()?;
        c.progress(0.6, "processing");
    }
    process(&mut s, o);
    let dest = crate::converters::image::output_path(src, &o.output_dir, default_dir, &fmt, &o.suffix)?;
    let files = if VIA_BLENDER.contains(&fmt.as_str()) {
        let b = o.blender.as_deref().ok_or_else(|| format!("need_engine:blender:{}", fmt.to_uppercase()))?;
        let glb = scratch.join("to-blender.glb");
        std::fs::write(&glb, to_glb(&s)?).map_err(|e| e.to_string())?;
        let tmp = scratch.join(format!("out.{fmt}"));
        blender_convert(b, &glb, &tmp, scratch, ctx)?;
        std::fs::copy(&tmp, &dest).map_err(|e| e.to_string())?;
        vec![dest.clone()]
    } else {
        if let Some(c) = ctx {
            c.progress(0.8, "writing");
        }
        write(&s, &fmt, &dest, o)?
    };
    let size_after = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    Ok(ModelResult { files: files.iter().map(|p| p.display().to_string()).collect(), triangles: s.triangles(), vertices: s.vertices(), size_before, size_after })
}

pub fn task(src: PathBuf, o: ModelOptions, default_dir: String) -> impl FnMut(&JobCtx) -> Result<TaskOutput, String> + Send + 'static {
    move |ctx: &JobCtx| {
        let scratch = ctx.temp_dir()?;
        let r = convert(&src, &o, &default_dir, &scratch, Some(ctx))?;
        Ok(TaskOutput { output: r.files.first().cloned().unwrap_or_default(), bytes_out: r.size_after, result: serde_json::to_value(&r).map_err(|e| e.to_string())? })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Scene {
        let p = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.], [0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]];
        let idx = [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 1, 2, 6, 1, 6, 5, 0, 4, 7, 0, 7, 3];
        Scene { meshes: vec![Mesh { name: "cube".into(), positions: p.to_vec(), indices: idx.to_vec(), color: Some([1.0, 0.0, 0.0, 1.0]), ..Default::default() }] }
    }

    #[test]
    fn round_trip_all_native_formats() {
        let d = tempfile::tempdir().unwrap();
        let s = cube();
        for fmt in WRITE_NATIVE {
            for ascii in [false, true] {
                if ascii && *fmt != "stl" {
                    continue;
                }
                let o = ModelOptions { format: fmt.to_string(), stl_ascii: ascii, ..Default::default() };
                let p = d.path().join(format!("cube{}.{fmt}", if ascii { "-a" } else { "" }));
                let mut s2 = s.clone();
                process(&mut s2, &o);
                write(&s2, fmt, &p, &o).unwrap();
                let back = load(&p).unwrap_or_else(|e| panic!("{fmt}: {e}"));
                assert_eq!(back.triangles(), 12, "{fmt}");
                let (lo, hi) = back.bounds().unwrap();
                for k in 0..3 {
                    assert!((lo[k] - 0.0).abs() < 1e-4 && (hi[k] - 1.0).abs() < 1e-4, "{fmt} bounds {lo:?} {hi:?}");
                }
                if *fmt != "stl" {
                    assert!(back.meshes.iter().any(|m| m.color.is_some() || !m.colors.is_empty()), "{fmt} lost colour");
                }
            }
        }
    }

    #[test]
    fn processing() {
        let mut s = cube();
        process(&mut s, &ModelOptions { scale: 2.0, center: true, up_axis: "y_to_z".into(), recompute_normals: true, weld: true, ..Default::default() });
        let (lo, hi) = s.bounds().unwrap();
        assert!((hi[0] - lo[0] - 2.0).abs() < 1e-5);
        assert!((lo[0] + 1.0).abs() < 1e-5 && (hi[2] - 1.0).abs() < 1e-5);
        assert_eq!(s.meshes[0].normals.len(), s.meshes[0].positions.len());
    }

    #[test]
    fn damaged_and_empty_files() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("bad.ply");
        std::fs::write(&p, b"ply\nformat ascii 1.0\nelement vertex 3\nproperty float x\nend_header\n1 2").unwrap();
        assert!(load(&p).is_err());
        let p = d.path().join("bad.glb");
        std::fs::write(&p, b"glTF\x02\0\0\0garbage").unwrap();
        assert!(load(&p).is_err());
        let p = d.path().join("empty.obj");
        std::fs::write(&p, b"# nothing\n").unwrap();
        assert_eq!(load(&p).unwrap_err(), "model_empty");
        let p = d.path().join("oob.obj");
        std::fs::write(&p, b"v 0 0 0\nv 1 0 0\nf 1 2 9\n").unwrap();
        assert!(load(&p).is_err());
    }

    #[test]
    fn blender_required_message() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.fbx");
        std::fs::write(&p, b"Kaydara FBX Binary  \0").unwrap();
        let e = load_any(&p, None, d.path(), None).unwrap_err();
        assert!(e.starts_with("need_engine:blender"), "{e}");
    }

    #[test]
    fn preview_is_valid_glb() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.stl");
        write(&cube(), "stl", &p, &ModelOptions::default()).unwrap();
        let pv = preview(&p, None, &d.path().join("s")).unwrap();
        assert_eq!(pv.info.triangles, 12);
        let glb = base64::engine::general_purpose::STANDARD.decode(pv.glb).unwrap();
        let g = gltf::Gltf::from_slice(&glb).unwrap();
        assert_eq!(g.meshes().count(), 1);
    }
}

#[cfg(test)]
mod blender_tests {
    use super::*;
    /// Runs only where Blender is installed (`blender` on PATH).
    #[test]
    fn blender_round_trip() {
        let Ok(b) = which::which("blender") else { return };
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("cube.obj");
        let s = Scene { meshes: vec![Mesh { name: "c".into(), positions: vec![[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]], indices: vec![0, 1, 2, 0, 2, 3], ..Default::default() }] };
        write(&s, "obj", &src, &ModelOptions::default()).unwrap();
        for fmt in ["fbx", "blend", "dae"] {
            let o = ModelOptions { format: fmt.into(), output_dir: d.path().display().to_string(), blender: Some(b.clone()), ..Default::default() };
            match convert(&src, &o, "", &d.path().join(format!("s-{fmt}")), None) {
                Ok(r) => {
                    let back = load_any(Path::new(&r.files[0]), Some(&b), &d.path().join(format!("r-{fmt}")), None).unwrap();
                    assert_eq!(back.triangles(), 2, "{fmt}");
                }
                Err(e) if fmt == "dae" && e == "dae_unsupported_blender" => {}
                Err(e) => panic!("{fmt}: {e}"),
            }
        }
    }
}
