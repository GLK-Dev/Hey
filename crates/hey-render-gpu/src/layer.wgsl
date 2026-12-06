// Offscreen layer compositor (`DrawCmd::PushLayer` / `PopLayer`).
// Unpremultiplies the accumulated offscreen layer texture and composites it onto `backdrop`
// with group `opacity` and `BlendMode` (`0`=Normal, `1`=Multiply, `2`=Screen, `3`=Plus),
// matching `hey-render-cpu/src/raster.rs::composite_layer` per pixel.

struct Globals {
    size: vec2<f32>,
    hdr: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var layer_tex: texture_2d<f32>;
@group(0) @binding(2) var backdrop_tex: texture_2d<f32>;

struct LayerInst {
    @location(0) params: vec4<f32>, // x: opacity, y: blend_mode (0..3), z, w: unused
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) params: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, inst: LayerInst) -> VOut {
    let cx = f32((vi == 1u) || (vi == 4u) || (vi == 5u));
    let cy = f32((vi == 2u) || (vi == 3u) || (vi == 5u));
    var o: VOut;
    o.pos = vec4<f32>(cx * 2.0 - 1.0, 1.0 - cy * 2.0, 0.0, 1.0);
    o.params = inst.params;
    return o;
}

fn blend_ch(s: f32, d: f32, mode: u32, is_hdr: bool) -> f32 {
    if (mode == 1u) {
        return s * d;
    }
    if (mode == 2u) {
        return s + d - s * d;
    }
    if (mode == 3u) {
        if (is_hdr) {
            return s + d;
        }
        return min(s + d, 1.0);
    }
    return s;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let coord = vec2<i32>(i32(floor(in.pos.x)), i32(floor(in.pos.y)));
    let src_pm = textureLoad(layer_tex, coord, 0);
    let dst_pm = textureLoad(backdrop_tex, coord, 0);
    let op = clamp(in.params.x, 0.0, 1.0);
    let raw_sa = clamp(src_pm.a, 0.0, 1.0);
    let sa = raw_sa * op;
    if (sa <= 0.0) {
        return dst_pm;
    }
    // Recover straight source RGB from premultiplied layer buffer.
    var s = vec3<f32>(0.0);
    if (raw_sa > 0.0001) {
        s = src_pm.rgb / raw_sa;
    }
    // Recover straight destination RGB when compositing into a nested semi-transparent layer.
    let da = clamp(dst_pm.a, 0.0, 1.0);
    var d = dst_pm.rgb;
    if (da > 0.0001 && da < 0.9999) {
        d = dst_pm.rgb / da;
    }
    let mode = u32(in.params.y + 0.5);
    let is_hdr = g.hdr.x > 0.5;
    let b = vec3<f32>(
        blend_ch(s.r, d.r, mode, is_hdr),
        blend_ch(s.g, d.g, mode, is_hdr),
        blend_ch(s.b, d.b, mode, is_hdr)
    );
    let m = (1.0 - da) * s + da * b;
    let oa = sa + da * (1.0 - sa);
    // Output premultiplied when rendering into an intermediate layer? Wait:
    // For opaque root target `da == 1` -> `oa == 1`, premultiplied == straight!
    // For nested intermediate layers on GPU (`dst` is premultiplied), writing `m * sa + dst_pm.rgb * (1.0 - sa)`
    // preserves exact premultiplied invariant `out_rgb == out_straight * oa`!
    let out_pm = m * sa + dst_pm.rgb * (1.0 - sa);
    return vec4<f32>(out_pm, oa);
}