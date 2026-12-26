float alone() { return 2.15; }
vec3 scene(vec2 p, vec2 q) {
  vec2 w1 = vec2(R.y / R.x, 1.) * asp(); float fall = seg(2.15, 3.45), k = fall * fall * (3. - 2. * fall), sp = sin(PI * fall);
  float L = mix(.80, -.80, k) + (sin(q.x * 2.3 + t * 2.6) * .035 + sin(q.x * 5.1 - t * 3.4) * .014) * (.4 + sp) + (n2(vec2(q.x * 6., t * 2.2)) - .5) * .05 * sp + .10 * q.x * sp, d = L - q.y;
  if (d > 0.) {
    float near = exp(-d * 7.) * step(.001, fall); vec2 w = (vec2(n2(q * 7. + t * 2.), n2(q * 7. - t * 2. + 9.)) - .5) * .10 * near; vec3 c = film(q + w);
    if (fall > 0.) {
      // Air dragged under by the falling edge.
      float a = fb(vec2(q.x * 5., q.y * 6. + k * 7.) + t * .6), b = 0.;
      for (int i = 0; i < 3; i++) { float z = 16. + float(i) * 19.; vec2 g = vec2(q.x * z, (q.y + k * (1.2 - .25 * float(i))) * z), id = floor(g), r = h2(id), m = fract(g) - .5 - (r - .5) * .5; float ra = .10 + .26 * r.x * r.y, e = length(m), on = step(.45, h1(id + 2.)) * step(e, ra); b += on * (smoothstep(ra * .55, ra, e) * .7 + smoothstep(ra * .5, 0., length(m - vec2(-.3, .4) * ra)) * 1.6); }
      float foam = smoothstep(.34, .72, a + near * .42 - .12) * near * sp; c = mix(c, vec3(.50, .70, .70) * (.35 + .9 * a), foam * .72); c += vec3(.5, .8, .78) * b * exp(-d * 5.5) * sp * .55;
      c *= 1. - .62 * exp(-pow((d - .012) * 60., 2.)); c += vec3(.55, .80, .78) * exp(-pow(d * 150., 2.)) * .7;
    }
    return c;
  }
  // The meniscus: a thick lens of water that climbs the glass, and what stays behind it.
  float e = -d, me = exp(-e * 26.), age = 1.35 * max(0., t - (2.15 + 1.3 * mix(.5, sat(.5 - q.y), .9)));
  vec2 off = vec2(0, -me * .16) + (vec2(n2(vec2(q.x * 13., q.y * 3. + t * 1.2)), n2(vec2(q.x * 9. + 4., q.y * 2.5 + t))) - .5) * vec2(.075, .12) * exp(-age * 4.2);
  vec4 g = glass(q, age, .46); vec3 c;
  if (g.z > .5) { c = pg(p + g.xy * w1 * 2.6) * (1. - .62 * smoothstep(.62, 1., g.w)); vec2 di = normalize(g.xy + 1e-5); c += vec3(.85, .95, 1.) * smoothstep(.50, .66, g.w) * smoothstep(.86, .70, g.w) * pow(max(dot(di, normalize(vec2(.5, -.8))), 0.), 5.) * .75; }
  else c = pg(p + off * w1);
  float edge = 1. - smoothstep(3.3, 3.5, t);
  c *= 1. - .55 * edge * exp(-pow((e - .014) * 85., 2.)); c += edge * (vec3(.75, .92, .92) * exp(-pow((e - .030) * 210., 2.)) * .55 * (.4 + .6 * n2(vec2(q.x * 8., t))) + vec3(.7, .9, .9) * exp(-e * 170.) * .4);
  return c;
}
