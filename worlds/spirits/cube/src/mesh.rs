//! MeshDesc v1 and MaterialDesc v1 records (TOML `[[world_v1.records]]`),
//! built as little-endian u32 words so they are 4-byte aligned in memory.
//!
//! Meshes use vertex_format 2: position f32[3] + normal f32[3] + uv f32[2]
//! (stride 32), u32 indices, counter-clockwise front faces seen from
//! outside (glTF convention).

/// MeshDesc / MaterialDesc record version.
pub const DESC_VERSION: u32 = 1;
/// vertex_format: position + normal + uv.
pub const VERTEX_FORMAT_PNU: u32 = 2;
/// Fixed MeshDesc size before the tail.
pub const MESH_DESC_BYTES: u32 = 24;
/// MaterialDesc size.
pub const MATERIAL_DESC_BYTES: u32 = 24;

/// Cube base colour `#e8c25a` (Univrs gold), byte 0 = R.
pub const CUBE_RGBA8: u32 = u32::from_le_bytes([0xE8, 0xC2, 0x5A, 0xFF]);
/// Ground base colour `#143c3c` (Univrs teal), byte 0 = R.
pub const GROUND_RGBA8: u32 = u32::from_le_bytes([0x14, 0x3C, 0x3C, 0xFF]);
/// Sun colour `#f3ecd8` (Univrs cream), byte 0 = R.
pub const SUN_RGBA8: u32 = u32::from_le_bytes([0xF3, 0xEC, 0xD8, 0xFF]);

type V3 = [f32; 3];

/// One quad face: normal `n`, in-plane axes `u`, `v` with `u × v = n`,
/// centred at `c`, side 1.
fn face(words: &mut Vec<f32>, idx: &mut Vec<u32>, c: V3, n: V3, u: V3, v: V3) {
    let base = (words.len() / 8) as u32;
    let corners = [
        (-0.5, -0.5, [0.0, 1.0]),
        (0.5, -0.5, [1.0, 1.0]),
        (0.5, 0.5, [1.0, 0.0]),
        (-0.5, 0.5, [0.0, 0.0]),
    ];
    for (a, b, uv) in corners {
        for k in 0..3 {
            words.push(c[k] + a * u[k] + b * v[k]);
        }
        words.extend_from_slice(&n);
        words.extend_from_slice(&uv);
    }
    idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

fn mesh_desc(vertices: &[f32], indices: &[u32]) -> Vec<u32> {
    let vc = (vertices.len() / 8) as u32;
    let size = MESH_DESC_BYTES + 4 * (vertices.len() + indices.len()) as u32;
    let mut d = vec![
        DESC_VERSION, // version u16 = 1, flags u16 = 0
        size,
        VERTEX_FORMAT_PNU,
        vc,
        indices.len() as u32,
        0,
    ];
    d.extend(vertices.iter().map(|f| f.to_bits()));
    d.extend_from_slice(indices);
    d
}

/// Unit cube centred at the origin (24 vertices, 36 indices).
pub fn cube() -> Vec<u32> {
    let (mut w, mut i) = (Vec::new(), Vec::new());
    let faces: [(V3, V3, V3); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (n, u, v) in faces {
        let c = [n[0] * 0.5, n[1] * 0.5, n[2] * 0.5];
        face(&mut w, &mut i, c, n, u, v);
    }
    mesh_desc(&w, &i)
}

/// Unit ground quad in the y = 0 plane, facing +Y (scaled per item).
pub fn ground() -> Vec<u32> {
    let (mut w, mut i) = (Vec::new(), Vec::new());
    face(
        &mut w,
        &mut i,
        [0.0; 3],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, -1.0],
    );
    mesh_desc(&w, &i)
}

/// MaterialDesc v1: untextured, opaque.
pub fn material(rgba8: u32, metallic: u8, roughness: u8) -> [u32; 6] {
    [
        DESC_VERSION,
        MATERIAL_DESC_BYTES,
        0, // base_color_texture: none
        rgba8,
        u32::from_le_bytes([metallic, roughness, 0, 0]), // alpha_mode 0, reserved0
        0,                                               // reserved1
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(d: &[u32], i: usize) -> f32 {
        f32::from_bits(d[i])
    }

    #[test]
    fn cube_layout_and_winding() {
        let d = cube();
        assert_eq!(&d[..6], &[1, 24 + 24 * 32 + 36 * 4, 2, 24, 36, 0]);
        assert_eq!(d.len() * 4, d[1] as usize);
        let vert = |k: u32| -> ([f32; 3], [f32; 3]) {
            let at = 6 + 8 * k as usize;
            (
                [f(&d, at), f(&d, at + 1), f(&d, at + 2)],
                [f(&d, at + 3), f(&d, at + 4), f(&d, at + 5)],
            )
        };
        let idx = &d[6 + 24 * 8..];
        for tri in idx.chunks(3) {
            let (a, n) = vert(tri[0]);
            let (b, _) = vert(tri[1]);
            let (c, _) = vert(tri[2]);
            let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let x = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            // CCW from outside: the geometric normal points along n, and
            // every vertex of the face lies on the cube surface.
            assert!(x[0] * n[0] + x[1] * n[1] + x[2] * n[2] > 0.0);
            assert!(a.iter().all(|v| v.abs() == 0.5));
        }
        let g = ground();
        assert_eq!(&g[..6], &[1, 24 + 4 * 32 + 6 * 4, 2, 4, 6, 0]);
        assert_eq!(material(CUBE_RGBA8, 1, 2)[4], 0x0201);
        assert_eq!(CUBE_RGBA8.to_le_bytes(), [0xE8, 0xC2, 0x5A, 0xFF]);
    }
}
