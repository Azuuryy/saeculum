// Map fragment shader. The location-ID texture names the location under each
// texel (id = r | g << 8 | b << 16, alpha 0 for water); the lookup table holds
// one colour per location, laid out 256 entries per row.

import bevy_sprite_render::mesh2d::vertex_output::VertexOutput;

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var id_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var lut: texture_2d<f32>;
// x: number of lookup entries, y: selected id (or -1), z: hovered id (or -1).
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var<uniform> params: vec4<f32>;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dims = vec2<i32>(textureDimensions(id_map));
    let px = clamp(vec2<i32>(in.uv * vec2<f32>(dims)), vec2<i32>(0), dims - vec2<i32>(1));
    let texel = textureLoad(id_map, px, 0);
    if (texel.a < 0.5) {
        discard;
    }
    let r = u32(round(texel.r * 255.0));
    let g = u32(round(texel.g * 255.0));
    let b = u32(round(texel.b * 255.0));
    let id = r | (g << 8u) | (b << 16u);

    let lut_width = i32(textureDimensions(lut).x);
    var color = textureLoad(lut, vec2<i32>(i32(id) % lut_width, i32(id) / lut_width), 0);

    let fid = f32(id);
    if (fid == params.y) {
        color = vec4<f32>(mix(color.rgb, vec3<f32>(1.0), 0.45), 1.0);
    } else if (fid == params.z) {
        color = vec4<f32>(mix(color.rgb, vec3<f32>(1.0), 0.18), 1.0);
    }
    return vec4<f32>(color.rgb, 1.0);
}
