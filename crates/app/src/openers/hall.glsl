float alone() { return 1.02; }
const float SZ = -14., SY = 3.35, FL = 1.2; const vec2 SH = vec2(4.8, 3.); const vec3 PJ = vec3(0, 6.1, 9.);
vec2 suv(vec2 p) { return vec2(p.x / SH.x, (p.y - SY) / SH.y) * .5 + .5; }
// What of the page lies on a place of the screen: the screen is filled, whatever its shape.
vec2 fit(vec2 u, float go) { float a = R.x / R.y; return (u - .5) * mix(vec2(1), vec2(1.6 / min(a, 1.6), max(1., a / 1.6)), go) + .5; }
vec3 scene(vec2 p, vec2 q) {
  float go = io(seg(1.75, 4.25)), on = smoothstep(1.02, 1.30, t) * (1. - .20 * step(1.36, t) * step(t, 1.41)) * (1. - .10 * step(1.50, t) * step(t, 1.53)), E = on * mix(1.7, 1., smoothstep(1.3, 2.2, t));
  vec3 c = film(q); if (E <= .001) return c;
  vec3 ro = mix(vec3(.95 - .10 * t, 4.62, 3.1 - .18 * t), vec3(0, SY, SZ + SH.y * 2. * FL), go), ta = mix(vec3(-.15, 3.0, SZ), vec3(0, SY, SZ), go), f = normalize(ta - ro), r = normalize(cross(f, vec3(0, 1, 0))), u = cross(r, f), rd = normalize(f * FL + r * q.x + u * q.y);
  // The picture itself lights the room, in its own colours.
  vec3 l = pgl(vec2(.17, .5), 7.6), m = pgl(vec2(.5, .5), 7.6), h = pgl(vec2(.83, .5), 7.6); c *= mix(vec3(1), mix(mix(l, m, smoothstep(-.6, 0., q.x)), h, smoothstep(0., .6, q.x)) / .35 * 1.9 + .06, on);
  float xs = (SZ - ro.z) / rd.z; vec2 su = suv((ro + rd * xs).xy), ins = smoothstep(vec2(-.001), vec2(.001), su) * smoothstep(vec2(1.001), vec2(.999), su); float scr = xs > 0. ? ins.x * ins.y * max(smoothstep(.25, .75, window(q)), step(4.2, t)) : 0.;
  vec2 w = go > .9995 ? p : fit(su, go); c = mix(c, pg(w) * E, scr * sat(E)); float vis = 1. - go * go;
  if (vis > .002) {
    // The beam overhead: every ray in it is a piece of the picture on its way to the screen.
    vec3 b = vec3(0); float mx = min(xs > 0. ? xs : 24., 22.), st = mx / 12., y = st * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))) + t * 7.);
    for (int i = 0; i < 12; i++) { vec3 K = ro + rd * y; float n = (SZ - PJ.z) / (K.z - PJ.z); vec2 z = suv((PJ + (K - PJ) * n).xy); if (K.z < PJ.z - .4 && z.x > 0. && z.x < 1. && z.y > 0. && z.y < 1.) b += pgl(z, 5.4) * (.45 + 1.0 * n3(K * vec3(.8, 1.2, .55) + vec3(t * .10, t * .05, 0))) * n * n * .055; y += st; }
    c += b * st * E * .125 * vis;
    vec3 kc = pgl(p, 6.) + .05;
    for (int i = 0; i < 3; i++) { float n = float(i), z = 9. + n * 10.; vec2 g = q * z + vec2(t * .22 + n * 4., sin(t * .5 + n) * .25 - t * .10), id = floor(g), a = h2(id + n * 21.), k = fract(g) - .5 - (a - .5) * .7; float ra = .028 + .045 * a.y * (i == 0 ? 1.3 : 1.); vec3 K = ro + rd * (2.2 + n * 2.2 + 2. * a.x); vec2 v = suv((PJ + (K - PJ) * ((SZ - PJ.z) / (K.z - PJ.z))).xy); c += kc * smoothstep(ra, ra * .35, length(k)) * step(.66, h1(id + n)) * step(0., v.x) * step(v.x, 1.) * step(0., v.y) * step(v.y, 1.) * E * 1.1 * (1. - go) * (.5 + .5 * sin(t * 2. + a.x * 20.)) * mix(1., .35, scr); }
  }
  return c;
}
