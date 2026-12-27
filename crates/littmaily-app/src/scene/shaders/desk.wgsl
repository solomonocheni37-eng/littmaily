struct U { time: f32, warmth: f32, _p0: f32, _p1: f32, res: vec2<f32>, _p2: vec2<f32> };
@group(0) @binding(0) var<uniform> u: U;
struct Vo { @builtin(position) p: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex fn vs(@builtin(vertex_index) i: u32) -> Vo {
  var pos = array<vec2<f32>,3>(vec2(-1.0,-1.0), vec2(3.0,-1.0), vec2(-1.0,3.0));
  var o: Vo; let p = pos[i];
  o.p = vec4(p, 0.0, 1.0); o.uv = p * 0.5 + 0.5; return o;
}

fn sd_box(p: vec2<f32>, b: vec2<f32>) -> f32 {
  let d = abs(p) - b;
  return length(max(d, vec2(0.0))) + min(max(d.x, d.y), 0.0);
}
fn rot(p: vec2<f32>, a: f32) -> vec2<f32> {
  let c = cos(a); let s = sin(a);
  return vec2(p.x*c - p.y*s, p.x*s + p.y*c);
}
fn envelope(uv: vec2<f32>, center: vec2<f32>, size: f32, angle: f32) -> f32 {
  let p = rot(uv - center, angle) / size;
  let body = sd_box(p, vec2(0.8, 0.5));
  let flap = max(abs(p.x) * 0.62 + p.y - 0.12, -p.y - 0.5);
  return min(body, flap);
}

@fragment fn fs(i: Vo) -> @location(0) vec4<f32> {
  let aspect = u.res.x / max(u.res.y, 1.0);
  let uv = vec2(i.uv.x * aspect, 1.0 - i.uv.y);

  let top = mix(vec3(0.055,0.045,0.11), vec3(0.13,0.085,0.10), u.warmth);
  let bot = mix(vec3(0.09,0.07,0.16),  vec3(0.19,0.12,0.10),  u.warmth);
  var col = mix(top, bot, uv.y);

  // desk lamp glow, upper-right
  let lamp = exp(-length(uv - vec2(aspect*0.78, 0.20)) * 3.2) * (0.30 + 0.30*u.warmth);
  col += vec3(0.95,0.66,0.30) * lamp;

  // floating envelopes
  let t = u.time * 0.14;
  for (var k = 0; k < 4; k++) {
    let fk = f32(k);
    let cx = aspect * (0.16 + 0.20*fk) + sin(t + fk*1.7) * 0.05;
    let cy = 0.30 + 0.13*fk + cos(t*0.8 + fk*2.3) * 0.035;
    let ang = sin(t*0.5 + fk) * 0.14;
    let d = envelope(uv, vec2(cx,cy), 0.065 + 0.012*fk, ang);
    let fill = smoothstep(0.004, -0.004, d);
    let edge = smoothstep(0.012, 0.0, abs(d));
    let ec = mix(vec3(0.15,0.13,0.27), vec3(0.26,0.20,0.34), u.warmth);
    col = mix(col, ec, fill * 0.55);
    col += vec3(0.42,0.36,0.62) * edge * 0.14;
  }

  let vig = smoothstep(1.45, 0.40, length(uv - vec2(aspect*0.5, 0.5)));
  col *= 0.58 + 0.42*vig;
  return vec4(pow(max(col, vec3(0.0)), vec3(2.2)), 1.0);
}
