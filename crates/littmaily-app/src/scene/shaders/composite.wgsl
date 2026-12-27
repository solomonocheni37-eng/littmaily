@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
struct Vo { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex fn vs(@builtin(vertex_index) i: u32) -> Vo {
  var pos = array<vec2<f32>,4>(vec2(-1.,-1.), vec2(1.,-1.), vec2(-1.,1.), vec2(1.,1.));
  var o: Vo; let p = pos[i];
  o.p = vec4(p,0.,1.); o.uv = vec2(p.x*0.5+0.5, 0.5-p.y*0.5); return o;
}
@fragment fn fs(i: Vo) -> @location(0) vec4<f32> {
  let c = textureSample(t, s, i.uv);
  return vec4(c.rgb * c.a, c.a);
}
