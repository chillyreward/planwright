//! glTF 2.0 export of the 3D model: one mesh with a primitive per material, the binary data
//! embedded as base64 so the whole model is a single text file (`.gltf`) that Blender, SketchUp's
//! importers, three.js and most viewers open.
//!
//! The model's axes are already glTF's: metres, Y up, right-handed (X plan right, Z plan down).

use crate::scene::{Material, Scene};
use crate::shade::{srgb_to_linear, srgba};

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(T[((n >> shift) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn material_name(m: Material) -> String {
    match m {
        Material::Paint([r, g, b]) => format!("Finish #{r:02X}{g:02X}{b:02X}"),
        Material::Texture(i) => format!("Picture {}", i + 1),
        other => format!("{other:?}"),
    }
}

/// The model as glTF JSON text.
pub fn to_gltf(scene: &Scene, name: &str) -> String {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut prims = Vec::new();
    let mut mats = Vec::new();
    // Pictures by scene texture index, with their data URLs (PNG and JPEG are glTF's own formats).
    let mut images: Vec<(u16, String)> = Vec::new();
    for (&m, mesh) in &scene.parts {
        if mesh.indices.is_empty() {
            continue;
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let start = bin.len();
        for p in &mesh.positions {
            for (i, v) in p.to_array().into_iter().enumerate() {
                lo[i] = lo[i].min(v);
                hi[i] = hi[i].max(v);
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962 }));
        let pos = accessors.len();
        accessors.push(serde_json::json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": mesh.positions.len(), "type": "VEC3", "min": lo, "max": hi }));
        let start = bin.len();
        for n in &mesh.normals {
            for v in n.normalize_or_zero().to_array() {
                bin.extend_from_slice(&v.to_le_bytes());
            }
        }
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962 }));
        let nor = accessors.len();
        accessors.push(serde_json::json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": mesh.normals.len(), "type": "VEC3" }));
        let start = bin.len();
        for i in &mesh.indices {
            bin.extend_from_slice(&i.to_le_bytes());
        }
        views.push(serde_json::json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34963 }));
        let idx = accessors.len();
        accessors.push(serde_json::json!({ "bufferView": views.len() - 1, "componentType": 5125, "count": mesh.indices.len(), "type": "SCALAR" }));
        // Texture coordinates for pictures (in tiles; the sampler repeats).
        let picture = match m {
            Material::Texture(i) => scene.textures.get(i as usize).map(|t| (i, t)),
            _ => None,
        };
        let uv = picture.map(|_| {
            let start = bin.len();
            for k in 0..mesh.positions.len() {
                let u = mesh.uvs.get(k).copied().unwrap_or_default();
                bin.extend_from_slice(&u.x.to_le_bytes());
                bin.extend_from_slice(&u.y.to_le_bytes());
            }
            views.push(serde_json::json!({ "buffer": 0, "byteOffset": start, "byteLength": bin.len() - start, "target": 34962 }));
            accessors.push(serde_json::json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": mesh.positions.len(), "type": "VEC2" }));
            accessors.len() - 1
        });
        let [r, g, b, a] = srgba(m);
        let mut mat = serde_json::json!({
            "name": material_name(m),
            "doubleSided": true,
            "pbrMetallicRoughness": {
                "baseColorFactor": [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a as f32 / 255.0],
                "metallicFactor": 0.0,
                "roughnessFactor": if m == Material::Glass { 0.05 } else { 0.8 },
            },
        });
        if m.is_transparent() {
            mat["alphaMode"] = serde_json::json!("BLEND");
        }
        let mut attributes = serde_json::json!({ "POSITION": pos, "NORMAL": nor });
        if let (Some((i, t)), Some(uv)) = (picture, uv) {
            let image = images.iter().position(|(k, _)| *k == i).unwrap_or_else(|| {
                images.push((i, t.source.clone()));
                images.len() - 1
            });
            mat["pbrMetallicRoughness"]["baseColorTexture"] = serde_json::json!({ "index": image });
            attributes["TEXCOORD_0"] = serde_json::json!(uv);
        }
        mats.push(mat);
        prims.push(
            serde_json::json!({ "attributes": attributes, "indices": idx, "material": mats.len() - 1 }),
        );
    }
    if prims.is_empty() {
        return serde_json::json!({
            "asset": { "version": "2.0", "generator": "Planwright" },
            "scene": 0,
            "scenes": [{ "name": name, "nodes": [] }],
        })
        .to_string();
    }
    let mut doc = serde_json::json!({
        "asset": { "version": "2.0", "generator": "Planwright" },
        "scene": 0,
        "scenes": [{ "name": name, "nodes": [0] }],
        "nodes": [{ "name": name, "mesh": 0 }],
        "meshes": [{ "name": name, "primitives": prims }],
        "materials": mats,
        "accessors": accessors,
        "bufferViews": views,
        "buffers": [{ "byteLength": bin.len(), "uri": format!("data:application/octet-stream;base64,{}", base64(&bin)) }],
    });
    if !images.is_empty() {
        doc["images"] = images
            .iter()
            .map(|(_, uri)| serde_json::json!({ "uri": uri }))
            .collect();
        // One texture per image, each with a repeating, mipmapped sampler.
        doc["textures"] = (0..images.len())
            .map(|i| serde_json::json!({ "source": i, "sampler": 0 }))
            .collect();
        doc["samplers"] =
            serde_json::json!([{ "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497 }]);
    }
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::base64;

    #[test]
    fn base64_matches_the_standard_examples() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
