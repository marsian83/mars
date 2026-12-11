#version 440
#extension GL_GOOGLE_include_directive : require
#include "roundedbox.glsl"

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    vec4 corners;
    vec4 base;
    vec4 second;
    vec4 third;
};

const vec3 WHITE = vec3(1.0);
const vec3 BLACK = vec3(0.0);
const float TOP_LIGHT = 0.08;
const float THIRD_LIGHT = 0.15;
const float BASE_SHADE = 0.25;

float pool(vec2 uv, vec2 centre, vec2 reach, float fadeEnd)
{
    return 1.0 - clamp(length((uv - centre) / reach) / fadeEnd, 0.0, 1.0);
}

vec3 over(vec3 under, vec3 colour, float alpha)
{
    return mix(under, colour, alpha);
}

float cornerAt(vec2 uv)
{
    if (uv.y < 0.5)
        return uv.x < 0.5 ? corners.x : corners.y;
    return uv.x < 0.5 ? corners.w : corners.z;
}

void main()
{
    vec2 uv = qt_TexCoord0;
    vec3 c = mix(mix(base.rgb, WHITE, TOP_LIGHT), base.rgb, uv.y);
    c = over(c, mix(base.rgb, BLACK, BASE_SHADE), pool(uv, vec2(0.30, 1.00), vec2(0.90, 0.70), 0.75));
    c = over(c, second.rgb, 0.85 * pool(uv, vec2(0.85, 0.70), vec2(0.80, 0.60), 0.72));
    c = over(c, mix(third.rgb, WHITE, THIRD_LIGHT), 0.80 * pool(uv, vec2(0.22, 0.18), vec2(0.70, 0.55), 0.70));
    vec2 p = uv * size;
    float cover = edgeCover(roundedBox(p, size * 0.5, size * 0.5, cornerAt(uv)));
    fragColor = vec4(c, 1.0) * cover * qt_Opacity;
}
