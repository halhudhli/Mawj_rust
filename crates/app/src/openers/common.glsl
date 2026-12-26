precision highp float; precision highp int; precision highp sampler2D;
// V the film of the scene, H the page as it is now, N noise, A the posters side by side.
uniform vec2 R; uniform float t, F, black; uniform mat4 M; uniform sampler2D H, N, A; uniform int posters;
out vec4 O;
#define PI 3.14159265
#define sat(x) clamp(x, 0., 1.)
float h1(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
vec2 h2(vec2 p) { float n = h1(p); return vec2(n, h1(p + n * 17.3 + 3.1)); }
float n2(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * f * (f * (f * 6. - 15.) + 10.); return textureLod(N, (i + f + .5) / 256., 0.).x; }
float n3(vec3 p) { vec3 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f); vec2 u = i.xy + vec2(37, 239) * i.z + f.xy; vec2 r = textureLod(N, (u + .5) / 256., 0.).yx; return mix(r.x, r.y, f.z); }
float fb(vec2 p) { float s = 0., a = .5; for (int i = 0; i < 5; i++) { s += a * n2(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p + 3.7; a *= .5; } return s; }
float fb3(vec3 p) { float s = 0., a = .5; for (int i = 0; i < 4; i++) { s += a * n3(p); p = p.yzx * 2.03 + 1.7; a *= .5; } return s; }
float seg(float a, float b) { return sat((t - a) / (b - a)); }
float io(float x) { return x * x * x * (x * (x * 6. - 15.) + 10.); }
mat2 rot(float a) { float c = cos(a), s = sin(a); return mat2(c, s, -s, c); }
// The curve of film, and the way back: a page that is left alone comes out exactly as it went in.
vec3 tone(vec3 c) { return pow(clamp(c * (2.51 * c + .03) / (c * (2.43 * c + .59) + .14), 0., 1.), vec3(.4545)); }
vec3 back(vec3 s) { vec3 y = min(pow(s, vec3(2.2)), .985), a = 2.43 * y - 2.51, b = .59 * y - .03, c = .14 * y; return (-b - sqrt(max(b * b - 4. * a * c, 0.))) / (2. * a); }
vec3 pgl(vec2 u, float l) { return back(textureLod(H, clamp(u, .001, .999), l).rgb); }
vec3 pg(vec2 u) { return pgl(u, 0.); }
// The film is sixteen to ten; a screen of another shape shows as much of it as it can.
float asp() { return max(1., R.x / R.y / 1.6); }
vec2 place(vec2 q) { return clamp(vec2(q.x / 1.6 + .5, q.y + .5), .001, .999); }
vec3 raw(vec2 u) { return texture(V, (M * vec4(u, 0., 1.)).xy).rgb; }
vec3 film(vec2 q) { vec2 u = place(q); return back(raw(vec2(u.x, (304. + u.y * 1200.) / 1504.))) * black; }
// Below the picture lies a small band that tells where the page is seen.
float window(vec2 q) { vec2 u = place(q); return raw(vec2(u.x * .25, clamp(u.y * 300., 1., 299.) / 1504.)).g; }
// Water left on the glass: where it bends the picture, how much there is, and how far from its middle.
vec4 glass(vec2 q, float age, float amt) {
  vec2 o = vec2(0); float m = 0., sh = 0.;
  for (int i = 0; i < 3; i++) {
    float z = i == 0 ? 7. : i == 1 ? 13. : 24.; vec2 g = q * z + float(i) * 7.3; float col = floor(g.x);
    g.y += i == 0 ? age * (.6 + 1.6 * h1(vec2(col, 3.))) * .9 : 0.;
    vec2 id = floor(g), r = h2(id + float(i) * 13.), c = fract(g) - .5 - (r - .5) * .55;
    c.x += sin(g.y * 2. + r.x * 9.) * .05; c.y *= i == 0 ? .72 : .9; c.y += c.x * c.x * .8;
    float life = 1. - smoothstep(.35 + r.y * .9, .75 + r.y * 1.1, age), rad = (.13 + .24 * r.y * r.x) * life * step(1. - amt, h1(id + 4.4)), d = length(c);
    if (rad > .02 && d < rad) { float k = d / rad; m = 1.; o = -c / z * (1.1 + 2.6 * k * k); sh = k; }
  }
  return vec4(o, m, sh);
}
vec3 scene(vec2 p, vec2 q);
// Until then there is only the film, which comes up out of the colour the app begins in, and nothing to work out.
float alone();
void main() {
  vec2 p = gl_FragCoord.xy / R, q = vec2((p.x - .5) * R.x / R.y, p.y - .5) / asp();
  if (t < alone() && F <= 0.) { vec2 u = place(q); O = vec4(mix(vec3(.0275, .051, .0784), raw(vec2(u.x, (304. + u.y * 1200.) / 1504.)), black), 1.); return; }
  vec3 c = tone(clamp(scene(p, q), 0., 40.)) + (h1(gl_FragCoord.xy + fract(t * 7.13) * 311.) - .5) * .014 * (1. - F);
  if (!(c.r + c.g + c.b < 9.)) c = vec3(0);
  O = vec4(mix(clamp(c, 0., 1.), textureLod(H, p, 0.).rgb, F), 1.);
}
