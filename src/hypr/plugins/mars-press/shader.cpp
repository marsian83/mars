// mars-press: the dent's shader, compiled on the first dent.
#include "shader.hpp"

namespace mars_press {

    namespace {

    const char* VERT = R"#(#version 300 es
uniform mat3 proj;
in vec2 pos;
in vec2 texcoord;
out vec2 v_texcoord;
void main() {
    gl_Position = vec4(proj * vec3(pos, 1.0), 1.0);
    v_texcoord = texcoord;
})#";

    // Drawn as a full-frame quad but scissored to the dent's box, so only those
    // pixels run. With uAmount = 0 it's an exact copy, which is how we snapshot.
        const char* FRAG = R"#(#version 300 es
precision highp float;
in vec2 v_texcoord;
uniform sampler2D tex;
uniform vec2  uFbSize;   // px
uniform vec2  uCenter;   // click point, px
uniform vec4  uClip;     // window box, px: x0 y0 x1 y1 (never sample outside it)
uniform float uAmount;   // animation, 0 .. 1
uniform float uDent;     // how far content is pulled in at the click point
uniform float uRadius;   // dent radius, px
uniform float uShade;    // darkening at the bottom of the dent
layout(location = 0) out vec4 fragColor;

ivec2 lo, hi; // window box in texels, for clamping reads

vec4 at(ivec2 i) {
    return texelFetch(tex, clamp(i, lo, hi), 0);
}

// Catmull-Rom (bicubic) sample at q, in px with texel centers at +0.5.
// Bilinear would blend the 4 nearest texels and visibly soften text; this
// keeps edges crisp. The result is clamped to the 4 nearest texels so sharp
// edges don't get light/dark halos.
vec4 sampleSharp(vec2 q) {
    vec2  t = q - 0.5;
    ivec2 b = ivec2(floor(t));
    vec2  f = t - floor(t);

    vec2  w[4];
    w[0] = f * (-0.5 + f * (1.0 - 0.5 * f));
    w[1] = 1.0 + f * f * (-2.5 + 1.5 * f);
    w[2] = f * (0.5 + f * (2.0 - 1.5 * f));
    w[3] = f * f * (-0.5 + 0.5 * f);

    vec4 sum = vec4(0.0);
    for (int y = 0; y < 4; y++) {
        vec4 row = vec4(0.0);
        for (int x = 0; x < 4; x++)
            row += w[x].x * at(b + ivec2(x - 1, y - 1));
        sum += w[y].y * row;
    }

    vec4 a = at(b), c = at(b + ivec2(1, 0)), d = at(b + ivec2(0, 1)), e = at(b + ivec2(1, 1));
    return clamp(sum, min(min(a, c), min(d, e)), max(max(a, c), max(d, e)));
}

void main() {
    vec2  p = v_texcoord * uFbSize;
    vec2  d = p - uCenter;
    float r = length(d) / uRadius;
    if (r >= 1.0 || uAmount == 0.0) {
        fragColor = texelFetch(tex, ivec2(p), 0);
        return;
    }
    lo = ivec2(ceil(uClip.xy));
    hi = ivec2(floor(uClip.zw)) - 1;

    float k = 1.0 - r * r;
    float f = k * k; // 1 at the click, 0 at the edge, smooth both ends
    vec2  q = uCenter + d * (1.0 + uAmount * uDent * f);
    vec4  c = sampleSharp(q);
    c.rgb *= 1.0 - uShade * uAmount * f;
    fragColor = c;
})#";
    } // namespace

    // compiled on the first dent (needs the GL context), kept until unload (a few KB)
    bool ensureShader() {
        if (g_shader)
            return true;
        if (g_shaderFailed)
            return false;

        auto s = makeShared<CShader>();
        if (!s->createProgram(VERT, FRAG, true /* dynamic: return false instead of asserting */)) {
            g_shaderFailed = true;
            HyprlandAPI::addNotification(PHANDLE, "[mars-press] shader failed to compile, see the Hyprland log", CHyprColor{1.0, 0.2, 0.2, 1.0}, 5000);
            return false;
        }

        const auto P = s->program();
        g_loc.fbSize = glGetUniformLocation(P, "uFbSize");
        g_loc.center = glGetUniformLocation(P, "uCenter");
        g_loc.clip   = glGetUniformLocation(P, "uClip");
        g_loc.amount = glGetUniformLocation(P, "uAmount");
        g_loc.dent   = glGetUniformLocation(P, "uDent");
        g_loc.radius = glGetUniformLocation(P, "uRadius");
        g_loc.shade  = glGetUniformLocation(P, "uShade");
        g_shader     = s;
        return true;
    }

} // namespace mars_press
