// Copyright (c) Vitaly Golik (mjojo)
//
// Large glyphs from a 3-channel Chlumský MSDF atlas (RGBA8, 128 = outline, larger = inside).
// Sharp corners split adjacent edges across two-channel masks so `median(r, g, b)` preserves
// crisp apexes at arbitrary display scales and under `PushTransform` magnification.
// The field is filtered bilinearly over four `textureLoad`s clamped to the glyph's own rectangle
// so the bind group layout stays identical to the bitmap text pipeline.

const SPREAD: f32 = 8.0; // must match hey_text::SDF_SPREAD (asserted on the Rust side)

struct Globals {
    size: vec2<f32>,
    _pad: vec2<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var field: texture_2d<f32>;

struct Glyph {
    @location(0) dst: vec4<f32>,   // x, y, w, h in pixels (fractional)
    @location(1) src: vec4<f32>,   // atlas texel x, y and field size w, h
    @location(2) color: vec4<f32>, // straight alpha
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) dst: vec4<f32>,
    @location(1) src: vec4<f32>,
    @location(2) color: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Glyph) -> VOut {
    let cx = f32((vi == 1u) || (vi == 4u) || (vi == 5u));
    let cy = f32((vi == 2u) || (vi == 3u) || (vi == 5u));
    // Cover every pixel the fractional quad touches; coverage outside the field is zero anyway.
    let x0 = floor(i.dst.x);
    let y0 = floor(i.dst.y);
    let x1 = ceil(i.dst.x + i.dst.z);
    let y1 = ceil(i.dst.y + i.dst.w);
    let px = mix(x0, x1, cx);
    let py = mix(y0, y1, cy);
    var o: VOut;
    o.pos = vec4<f32>(px / g.size.x * 2.0 - 1.0, 1.0 - py / g.size.y * 2.0, 0.0, 1.0);
    o.dst = i.dst;
    o.src = i.src;
    o.color = i.color;
    return o;
}

fn texel(src: vec4<f32>, p: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2<i32>(0), vec2<i32>(src.zw) - vec2<i32>(1));
    return textureLoad(field, vec2<i32>(src.xy) + q, 0).rgb;
}

fn median3(rgb: vec3<f32>) -> f32 {
    return max(min(rgb.r, rgb.g), min(max(rgb.r, rgb.g), rgb.b));
}

@fragment
fn fs(i: VOut) -> @location(0) vec4<f32> {
    // Field texels per output pixel (uniform scale).
    let k = i.src.z / i.dst.z;
    let t = (i.pos.xy - i.dst.xy) * k - vec2<f32>(0.5);
    let base = floor(t);
    let f = t - base;
    let b = vec2<i32>(base);
    let v00 = texel(i.src, b);
    let v10 = texel(i.src, b + vec2<i32>(1, 0));
    let v01 = texel(i.src, b + vec2<i32>(0, 1));
    let v11 = texel(i.src, b + vec2<i32>(1, 1));
    let rgb = mix(mix(v00, v10, f.x), mix(v01, v11, f.x), f.y);
    let v = median3(rgb);
    // Signed distance in field texels, then in output pixels.
    let dist = (v * 255.0 - 128.0) / 127.0 * SPREAD / k;
    let cov = clamp(0.5 + dist, 0.0, 1.0);
    return vec4<f32>(i.color.rgb, i.color.a * cov);
}