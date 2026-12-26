float alone() { return 2.55; }
const vec3 SD = normalize(vec3(-.215, .060, -1.));
vec3 env(vec3 d) { float y = d.y; vec3 c = mix(vec3(.27, .105, .070), vec3(.030, .040, .105), smoothstep(-.02, .30, y)); c = mix(c, vec3(.004, .010, .028), smoothstep(.2, .95, y)); float s = max(dot(d, SD), 0.); return c + vec3(1., .44, .15) * (pow(s, 9.) * .30 + pow(s, 90.) * .75) + vec3(1., .72, .42) * smoothstep(.99865, .9990, s) * 9.; }
vec3 scene(vec2 p, vec2 q) {
  vec3 o = film(q); float s = seg(2.55, 4.05);
  if (s <= 0.) return o;
  // The last ring opens; the page lies under the water, and the water grows calm.
  vec2 cc = mix(vec2(0, -.145), vec2(0), s), v = (q - cc) * vec2(1., mix(2.5, 1., smoothstep(0., .62, s))); float e = length(v), xx = e - 1.18 * pow(s, 1.45) * max(1., R.x / R.y / 1.6);
  xx += (n2(normalize(v + 1e-4) * 2. + t) - .5) * .03 * s; float calm = 1. - smoothstep(.35, 1., s), al = smoothstep(.012, -.012, xx); vec2 di = v / max(e, .001);
  if (al > 0.) {
    float wv = cos(xx * 52.) * exp(xx * 5.5) * .030 * step(xx, 0.) * calm; vec2 of = di * wv + (vec2(n2(q * 5. + t * 1.3), n2(q * 5. - t * 1.2 + 7.)) - .5) * .05 * calm * calm; vec3 g = pg(p + of * vec2(R.y / R.x, 1.) * asp());
    float sl = sin(xx * 52.) * exp(xx * 5.5) * step(xx, 0.) * calm; g *= 1. + sl * .35 * di.y; g += vec3(1., .70, .42) * pow(max(sl * (di.y * .8 - di.x * .45), 0.), 3.) * 1.3; o = mix(o, mix(vec3(.002, .016, .024) + g * .3, g, smoothstep(0., .45, s)), al);
  }
  float w = xx > 0. ? .014 : mix(.045, .075, s), lip = exp(-pow(xx / w, 2.)) * (1. - smoothstep(.75, 1., s)); vec3 ln = normalize(vec3(di * (xx / w) * lip * 2.6, 1.)), lr = env(normalize(vec3(ln.x, abs(ln.y) * .8 + .05, -.7)));
  o = mix(o, lr * .9 + o * .25, lip * .85); return o + vec3(1., .74, .46) * pow(sat(lip), 6.) * pow(max(ln.y * .7 - ln.x * .5, 0.), 3.) * 3. * (1. - s);
}
