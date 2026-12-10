#version 440
#extension GL_GOOGLE_include_directive : require
#include "roundedbox.glsl"

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float radius;
    vec2 size;
    vec4 box;
    vec4 color;
};

const float LINE = 1.0;
const float SHOULDER = 0.45;
const float SHOULDER_LIGHT = 0.4;

float lightAt(float share)
{
    return share < SHOULDER ? mix(1.0, SHOULDER_LIGHT, share / SHOULDER)
                            : SHOULDER_LIGHT * max(0.0, (1.0 - share) / (1.0 - SHOULDER));
}

void main()
{
    vec2 p = qt_TexCoord0 * size;
    float fromEdge = roundedBox(p, box.xy + box.zw * 0.5, box.zw * 0.5, radius);
    float line = edgeCover(fromEdge) - edgeCover(fromEdge + LINE);
    float share = abs(qt_TexCoord0.x - 0.5) * 2.0;
    fragColor = color * line * lightAt(share) * qt_Opacity;
}
