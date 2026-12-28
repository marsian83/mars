#version 440
#extension GL_GOOGLE_include_directive : require
#include "roundedbox.glsl"

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float passed;
    float sheen;
    float icon;
    float reach;
    float radius;
    vec4 accent;
    vec4 light;
};

const vec2 ACROSS = vec2(0.927, 0.375);
const float SWEPT_BY = 0.88;
const float RUN_UP = 1.7;
const float RUN_OUT = 2.5;
const float WARM_AHEAD = 0.28;
const float WARM_BEHIND = 0.62;
const float WARM_ALPHA = 0.6;
const float CORE_WIDTH = 0.17;
const float CORE_ALPHA = 0.85;
const float HALO_FROM = 0.1;
const float HALO_FULL = 0.6;
const float HALO_GONE = 0.99;
const float HALO_ALPHA = 0.55;

float hill(float x)
{
    return exp(-x * x);
}

void main()
{
    vec2 fromCentre = (qt_TexCoord0 - 0.5) * (icon + 2.0 * reach);
    vec2 past = abs(fromCentre) - 0.5 * icon + radius;
    float fromEdge = cornerDistance(max(past, 0.0), radius, CORNER_POWER) + min(max(past.x, past.y), 0.0);
    float cover = screenEdgeCover(fromEdge);

    float halfAcross = 0.5 * icon * (ACROSS.x + ACROSS.y);
    float front = mix(-RUN_UP, RUN_OUT, clamp(passed / SWEPT_BY, 0.0, 1.0));
    float ahead = dot(fromCentre, ACROSS) / halfAcross - front;
    float warm = WARM_ALPHA * hill(ahead / (ahead > 0.0 ? WARM_AHEAD : WARM_BEHIND));
    float core = CORE_ALPHA * hill(ahead / CORE_WIDTH);
    vec4 shine = accent * warm * (1.0 - core) + vec4(light.rgb * core, core * core);

    float falloff = 1.0 - clamp(fromEdge / reach, 0.0, 1.0);
    float glowing = smoothstep(HALO_FROM, HALO_FULL, passed) * (1.0 - smoothstep(HALO_FULL, HALO_GONE, passed));
    vec4 halo = accent * HALO_ALPHA * glowing * falloff * falloff;

    fragColor = (shine * cover * sheen + halo * (1.0 - cover)) * qt_Opacity;
}
