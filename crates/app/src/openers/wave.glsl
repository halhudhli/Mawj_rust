float alone() { return 2.35; }
vec3 scene(vec2 p, vec2 q) {
  float s = seg(2.35, 3.45); vec3 c = t < 3.45 ? film(q) : vec3(0); if (s <= 0.) return c;
  // Out of the wave, into the light, and the light is the page.
  vec2 w1 = vec2(R.y / R.x, 1.) * asp(); float age = max(t - 3.05, 0.), ex = mix(4.5, 1., smoothstep(0., 1., seg(2.5, 3.9))), all = smoothstep(3.10, 3.42, t), m = max(all, all < 1. ? window(q) * smoothstep(0., 1., s * 1.35 - .10) : 0.);
  vec3 G = pg(p + (vec2(n2(q * 6. + t * 2.), n2(q * 6. - t * 2. + 9.)) - .5) * .06 * (1. - smoothstep(.4, 1., s)) * w1) * ex; vec3 o = mix(c, G, m);
  if (t > 2.95) { vec4 g = glass(q, age * 1.6, .20 * smoothstep(2.9, 3.1, t)); if (g.z > .5) { vec3 k = pg(p + g.xy * w1 * 2.6) * ex * (1. - .6 * smoothstep(.62, 1., g.w)); vec2 di = normalize(g.xy + 1e-5); k += vec3(1., .9, .75) * smoothstep(.50, .66, g.w) * smoothstep(.86, .70, g.w) * pow(max(dot(di, normalize(vec2(-.4, -.8))), 0.), 5.) * .8; o = mix(o, k, m); } }
  return o;
}
