float alone() { return .95; }
const vec3 L = vec3(4.75, 4.92, -12.);
float when(int i) { return 1.16 + float(4 - i) * .055; }
// What was watched lately, printed by the light on the mist.
vec3 cards(vec2 q, float wob) {
  vec3 c = vec3(0), o = vec3(0, 1.75 + .05 * sin(t * .9), -.25 * t), d = normalize(vec3(q, -1.32)); d.yz = rot(.075) * d.yz;
  for (int i = 0; i < 5; i++) {
    if (i >= posters) break;
    float f = float(i); vec3 P = vec3(-5.35 + f * 1.62, 3.15 + .42 * sin(f * 2.3 + .6), -10.6 - .5 * sin(f * 1.9)); float x = (P.z - o.z) / d.z; vec2 u = (o + d * x - P).xy / vec2(.70, 1.05); u.x += wob;
    vec2 a = abs(u); if (a.x > 1.25 || a.y > 1.2) continue;
    float w = when(i), g = smoothstep(w - .12, w + .06, t) * exp(-max(t - w, 0.) * .42); g += .5 * smoothstep(.2, 0., abs(t - w - 1.48)) * step(t, 3.4);
    float ed = smoothstep(1.03, .90, a.x) * smoothstep(1.02, .93, a.y), fo = .42 + 1.05 * fb3(vec3((o.xy + d.xy * x) * 1.1, t * .35)); vec3 im = pow(texture(A, vec2((clamp(u.x * .5 + .5, .01, .99) + f) / 5., .5 - u.y * .5)).rgb, vec3(2.7));
    c += im * ed * g * fo * 1.45 + vec3(1., .86, .62) * g * fo * .05 * exp(-dot(u, u) * 1.2);
  }
  return c;
}
vec3 scene(vec2 p, vec2 q) {
  float hz = -.0993 - .0005 * t; vec3 c = film(q); float s = seg(3.02, 4.35);
  if (t > .9 && t < 3.6 && q.x < .35) {
    if (q.y > hz) c += cards(q, 0.);
    else { float dn = hz - q.y; c += cards(vec2(q.x, hz + dn * 1.15 + (n2(vec2(q.x * 7., 9. / (dn + .06) + t * 1.4)) - .5) * .09), (n2(vec2(q.x * 26., 34. / (dn + .05) + t * 2.6)) - .5) * .55) * .26 * exp(-dn * 3.); }
  }
  if (s <= 0.) return c;
  // It turns to face us. The eye is blinded, and what it sees next is the page.
  vec3 o = vec3(0, 1.75, -.25 * t), d = normalize(vec3(q, -1.32)); d.yz = rot(.075) * d.yz; float e = acos(min(dot(d, normalize(L - o)), 1.));
  float wh = smoothstep(0., .13, s) * exp(-e * mix(9., 2.4, smoothstep(0., .24, s))) * 13., m = smoothstep(.16, .34, s + .10 - .16 * e);
  vec3 g = pg(p) * mix(3.2, 1., 1. - pow(1. - sat((s - .10) / .62), 3.4));
  return mix(c, g, m) + vec3(1., .93, .80) * wh * pow(1. - sat((s - .08) / .55), 4.);
}
