// The 3D view's shader. Lighting matches pw_mesh::shade exactly (the CPU renderer used by tests
// and the CLI): a sky/ground fill, one sun and a weak light along the camera's look direction,
// lit from whichever side of a face the viewer sees. Colours are linear in; the output is sRGB-encoded
// (see encode_srgb).

struct Uniforms {
    view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    forward: vec4<f32>,
    sun: vec4<f32>,
    // x: sky, y: ground, z: sun strength, w: camera light
    k: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = u.view_proj * vec4<f32>(v.pos, 1.0);
    out.world = v.pos;
    out.normal = v.normal;
    out.color = v.color;
    return out;
}

@fragment
fn fs(i: VertexOut) -> @location(0) vec4<f32> {
    let to_eye = u.eye.xyz - i.world;
    var n = normalize(i.normal);
    if (dot(n, to_eye) < 0.0) {
        n = -n;
    }
    let hemi = u.k.y + (u.k.x - u.k.y) * (n.y * 0.5 + 0.5);
    let sun = u.k.z * max(dot(n, u.sun.xyz), 0.0);
    let head = u.k.w * max(dot(n, -u.forward.xyz), 0.0);
    let linear = i.color.rgb * (hemi + sun + head);
    return vec4<f32>(encode_srgb(linear), i.color.a);
}

// egui shows images as they are stored (gamma space), so the shader writes sRGB-encoded colour
// itself into a plain 8-bit texture. Doing it here, not through an sRGB texture, behaves the same
// on every backend (some GL drivers skip the hardware encode).
fn encode_srgb(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let lo = x * 12.92;
    let hi = 1.055 * pow(x, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, x <= vec3<f32>(0.0031308));
}
