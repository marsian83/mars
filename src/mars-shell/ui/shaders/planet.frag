#version 440
#extension GL_GOOGLE_include_directive : require
#include "roundedbox.glsl"

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    vec3 dome;
    vec3 sun;
    float turn;
    float spin;
    float bump;
    float soft;
    float radius;
};

layout(binding = 1) uniform sampler2D albedo;
layout(binding = 2) uniform sampler2D relief;

const float TAU = 6.2831853;
const float PI = 3.1415927;
const float AXIS_ROLL = -0.25;
const float AXIS_TILT = 0.55;
const vec3 LUMA = vec3(0.3, 0.59, 0.11);
const float GREY_POINT = 0.37;
const float SATURATION = 1.05;
const float CONTRAST = 1.15;
const float GAMMA = 1.35;
const vec3 DUST = vec3(1.5, 0.98, 0.72);
const vec3 HALO = vec3(1.0, 0.6, 0.4);
const float HALO_NEAR_PX = 6.0;
const float HALO_NEAR = 0.42;
const float HALO_FAR_PX = 42.0;
const float HALO_FAR = 0.12;
const float BACKLIT = 1.6;
const float TERMINATOR_FROM = -0.14;
const float TERMINATOR_TO = 0.5;
const float SHADING_POWER = 0.85;
const float AMBIENT = 0.022;
const vec3 NIGHT_LIFT = vec3(0.045, 0.037, 0.033);
const vec3 RIM = vec3(1.0, 0.7, 0.52);
const float RIM_POWER = 2.6;
const float RIM_MIX = 0.4;
const float EDGE_PX = 1.2;

vec3 aroundX(vec3 v, float a)
{
    float c = cos(a), s = sin(a);
    return vec3(v.x, c * v.y - s * v.z, s * v.y + c * v.z);
}

vec3 aroundY(vec3 v, float a)
{
    float c = cos(a), s = sin(a);
    return vec3(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

vec3 aroundZ(vec3 v, float a)
{
    float c = cos(a), s = sin(a);
    return vec3(c * v.x - s * v.y, s * v.x + c * v.y, v.z);
}

vec3 toBody(vec3 v, float angle)
{
    return aroundY(aroundX(aroundZ(v, AXIS_ROLL), AXIS_TILT), angle);
}

vec3 graded(vec3 c)
{
    float l = dot(c, LUMA);
    vec3 col = (c - l) * SATURATION + (l - GREY_POINT) * CONTRAST + GREY_POINT;
    return clamp(pow(max(col, 0.0), vec3(GAMMA)) * DUST, 0.0, 1.0);
}

void main()
{
    vec2 p = qt_TexCoord0 * size;
    vec3 light = normalize(sun);
    vec2 d = vec2(p.x - dome.x, dome.y - p.y) / dome.z;
    float r = length(d);

    float facing = dot(d / max(r, 1e-4), normalize(light.xy + 1e-4));
    float lit = smoothstep(-0.45, 0.7, facing) * (1.0 + BACKLIT * max(-light.z, 0.0));
    float above = max(r - 1.0, 0.0) * dome.z;
    float glow = (exp(-above / HALO_NEAR_PX) * HALO_NEAR + exp(-above / HALO_FAR_PX) * HALO_FAR) * lit;
    vec4 color = vec4(HALO * glow, glow);

    if (r < 1.0) {
        float angle = turn + spin;
        vec3 n = vec3(d, sqrt(1.0 - r * r));
        vec3 b = toBody(n, angle);
        vec3 bodySun = toBody(light, angle);
        float lon = atan(b.x, b.z);
        float lat = asin(clamp(b.y, -1.0, 1.0));
        vec2 uv = vec2(lon / TAU + 0.5, 0.5 - lat / PI);
        vec2 across = vec2(fract(uv.x + 0.5) - 0.5, uv.y);
        bool plain = fwidth(uv.x) <= fwidth(across.x);
        vec2 u = plain ? uv : across;
        vec2 dx = dFdx(u) * soft;
        vec2 dy = dFdy(u) * soft;
        vec2 at = vec2(fract(u.x), u.y);

        vec3 c = textureGrad(albedo, at, dx, dy).rgb;
        vec3 tangent = textureGrad(relief, at, dx, dy).rgb * 2.0 - 1.0;
        tangent.xy *= bump;
        vec3 east = vec3(cos(lon), 0.0, -sin(lon));
        vec3 north = vec3(-sin(lon) * sin(lat), cos(lat), -cos(lon) * sin(lat));
        vec3 bumped = normalize(tangent.x * east + tangent.y * north + tangent.z * b);

        vec3 col = graded(c);
        float toSun = dot(b, bodySun);
        float day = smoothstep(TERMINATOR_FROM, TERMINATOR_TO, toSun);
        col *= pow(clamp(dot(bumped, bodySun), 0.0, 1.0), SHADING_POWER) * day + AMBIENT;
        col += NIGHT_LIFT * (1.0 - day);
        float rim = pow(1.0 - n.z, RIM_POWER);
        col = mix(col, RIM * smoothstep(-0.25, 0.65, toSun), rim * RIM_MIX);
        float edge = clamp((1.0 - r) * dome.z / EDGE_PX, 0.0, 1.0);
        color = mix(color, vec4(col, 1.0), edge);
    }

    float cover = screenEdgeCover(roundedBox(p, size * 0.5, size * 0.5, radius));
    fragColor = color * cover * qt_Opacity;
}
