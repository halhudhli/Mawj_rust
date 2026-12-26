float alone() { return 2.5; }
vec3 scene(vec2 p, vec2 q) {
  vec3 c = film(q); if (t < 2.5) return c;
  // The sea line becomes the golden line of the page; the page follows in the wake of the ship.
  float z = seg(1.9, 4.7), sx = mix(1.0, -13.5, z * z * (1.5 - .5 * z)), shx = (sx + 2.4) / 12.5 * 1.45, u = (p.x) * 2.;
  float ly = -.0625 + .02 * sin(u * 2. * PI + 1.) + .007 * sin(u * 2. * PI * .43 + 1.7), e = q.y - ly, w = (fb(q * 3. + 5.) - .5) * .35;
  float mm = sat((q.x - shx - .10 + w - abs(e) * .55 + .18 * seg(3.4, 4.6) + 2. * seg(3.9, 4.75)) / .62) * smoothstep(2.5, 3.0, t); mm = mm * mm * (3. - 2. * mm);
  if (mm <= 0.) return c;
  return mix(c, pg(p), mm) + vec3(1., .70, .34) * (exp(-pow(e * 330., 2.)) * 1.6 + exp(-abs(e) * 38.) * .14) * sin(PI * sqrt(mm));
}
