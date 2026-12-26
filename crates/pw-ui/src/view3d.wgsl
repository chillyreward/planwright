// The 3D view's shader. Lighting matches pw_mesh::shade exactly (the CPU renderer used by tests
// and the CLI): a sky/ground fill, one sun and a weak light along the camera's look direction,
// lit from whichever side of a face the viewer sees. The sun is shadowed through its depth map
// (same bias, normal offset and 9 taps as pw_mesh::raster::ShadowMap). Materials with a picture
// multiply it in. Colours are linear in; the output is sRGB-encoded (see encode_srgb).
//
// The shadow map is built on the CPU (pw_mesh::raster::ShadowMap, the same one the CPU renderer
// uses) whenever the model changes, and arrives as an RGBA8 image with the sun's depth packed into
// 24 bits; it is read with textureLoad. So both renderers shade from the very same map, on every
// backend, WebGL2 included.

struct Uniforms {
    view_proj: mat4x4<f32>,
    sun_view_proj: mat4x4<f32>,
    eye: vec4<f32>,
    forward: vec4<f32>,
    sun: vec4<f32>,
    // x: sky, y: ground, z: sun strength, w: camera light
    k: vec4<f32>,
    // x: one shadow-map texel, y: depth bias, z: normal offset (metres)
    shadow: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(1) @binding(0) var pictures: texture_2d_array<f32>;
@group(1) @binding(1) var picture_sampler: sampler;
@group(1) @binding(2) var shadow_map: texture_2d<f32>;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) layer: f32,
};

struct VertexOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) @interpolate(flat) layer: f32,
};

@vertex
fn vs(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    out.clip = u.view_proj * vec4<f32>(v.pos, 1.0);
    out.world = v.pos;
    out.normal = v.normal;
    out.color = v.color;
    out.uv = v.uv;
    out.layer = v.layer;
    return out;
}

fn sun_depth(x: i32, y: i32, side: i32) -> f32 {
    if (x < 0 || y < 0 || x >= side || y >= side) {
        return 2.0;
    }
    let c = textureLoad(shadow_map, vec2<i32>(x, y), 0) * 255.0;
    return (round(c.r) * 65536.0 + round(c.g) * 256.0 + round(c.b)) / 16777215.0;
}

// How much sun reaches a point: the share of 9 map texels around it that do not hide it.
fn sunlit(world: vec3<f32>, n: vec3<f32>) -> f32 {
    let p = u.sun_view_proj * vec4<f32>(world + n * u.shadow.z, 1.0);
    let ndc = p.xyz / p.w;
    let side = i32(textureDimensions(shadow_map).x);
    let cx = i32(floor((ndc.x * 0.5 + 0.5) * f32(side)));
    let cy = i32(floor((0.5 - ndc.y * 0.5) * f32(side)));
    var lit = 0.0;
    for (var dy = -1; dy <= 1; dy = dy + 1) {
        for (var dx = -1; dx <= 1; dx = dx + 1) {
            lit = lit + select(0.0, 1.0, ndc.z - u.shadow.y <= sun_depth(cx + dx, cy + dy, side));
        }
    }
    let inside = abs(ndc.x) <= 1.0 && abs(ndc.y) <= 1.0 && ndc.z <= 1.0;
    return select(1.0, lit / 9.0, inside);
}

@fragment
fn fs(i: VertexOut) -> @location(0) vec4<f32> {
    // Sample first, in uniform control flow (mipmaps need it).
    let picture = textureSample(pictures, picture_sampler, i.uv, i32(max(i.layer, 0.0)));
    let to_eye = u.eye.xyz - i.world;
    var n = normalize(i.normal);
    if (dot(n, to_eye) < 0.0) {
        n = -n;
    }
    let hemi = u.k.y + (u.k.x - u.k.y) * (n.y * 0.5 + 0.5);
    let sun = u.k.z * max(dot(n, u.sun.xyz), 0.0);
    let head = u.k.w * max(dot(n, -u.forward.xyz), 0.0);
    let vis = sunlit(i.world, n);
    let base = select(i.color.rgb, i.color.rgb * picture.rgb, i.layer >= 0.0);
    let linear = base * (hemi + head + sun * vis);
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
