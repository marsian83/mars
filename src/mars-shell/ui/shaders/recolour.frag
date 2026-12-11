#version 440
#extension GL_GOOGLE_include_directive : require
#include "roundedbox.glsl"

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    float strength;
    float from;
    float radius;
    vec2 size;
    vec2 cropOrigin;
    vec2 cropSize;
    vec2 parallaxShift;
    float parallaxPush;
    vec2 depthMapSize;
};

layout(binding = 1) uniform sampler2D source;
layout(binding = 2) uniform sampler2D paletteStrip;
layout(binding = 3) uniform sampler2D depthMap;

const int ROLES = 17;
const float SIGMA = 42.0 / 255.0;
const float NEAREST_PULL = 0.6;
const float LUMA_KEEP = 0.55;
const vec3 LUMA = vec3(0.299, 0.587, 0.114);
const int MOST_DEPTH_LAYERS = 32;
const float MAP_PIXELS_PER_LAYER = 1.5;
const float EDGE_ROOM = 2.2;

vec3 recoloured(vec3 c)
{
    float total = 0.0;
    vec3 weighted = vec3(0.0);
    float nearestDistance = 1e9;
    vec3 nearest = vec3(0.0);
    for (int i = 0; i < ROLES; ++i) {
        vec3 p = texture(paletteStrip, vec2((float(i) + 0.5) / float(ROLES), 0.5)).rgb;
        vec3 d = c - p;
        float distance2 = 3.0 * dot(LUMA, d * d);
        float w = exp(-distance2 / (2.0 * SIGMA * SIGMA));
        total += w;
        weighted += w * p;
        if (distance2 < nearestDistance) {
            nearestDistance = distance2;
            nearest = p;
        }
    }
    vec3 mapped = total > 0.0
        ? (weighted + NEAREST_PULL * total * nearest) / ((1.0 + NEAREST_PULL) * total)
        : nearest;
    mapped += LUMA_KEEP * (dot(LUMA, c) - dot(LUMA, mapped));
    return clamp(mix(c, mapped, strength), 0.0, 1.0);
}

float cover()
{
    vec2 p = qt_TexCoord0 * size;
    return edgeCover(roundedBox(p, size * 0.5, size * 0.5, radius));
}

vec2 pictureAt(vec2 screen)
{
    return cropOrigin + screen * cropSize;
}

vec2 mirrored(vec2 screen)
{
    return 1.0 - abs(1.0 - abs(screen));
}

float nearness(vec2 screen)
{
    return textureLod(depthMap, pictureAt(mirrored(screen)), 0.0).r;
}

float depthLayers(vec2 shift)
{
    float mapPixels = length(shift * cropSize * depthMapSize);
    return clamp(ceil(mapPixels / MAP_PIXELS_PER_LAYER), 1.0, float(MOST_DEPTH_LAYERS));
}

vec2 crossing(vec2 before, float beforeGap, vec2 at, float gap)
{
    return mix(before, at, clamp(beforeGap / (beforeGap - gap), 0.0, 1.0));
}

vec2 parallaxed(vec2 screen)
{
    vec2 sideways = parallaxShift * vec2(1.0, size.x / size.y);
    float zoom = 1.0 + EDGE_ROOM * max(abs(sideways.x), abs(sideways.y));
    vec2 zoomed = 0.5 + (screen - 0.5) / zoom;
    vec2 shift = sideways + parallaxPush * (zoomed - 0.5);
    float layers = depthLayers(shift);
    vec2 before = zoomed - shift;
    float beforeGap = nearness(before) - 1.0;
    if (beforeGap >= 0.0)
        return before;
    for (int i = 1; i < MOST_DEPTH_LAYERS; ++i) {
        if (float(i) >= layers)
            break;
        float layer = 1.0 - float(i) / layers;
        vec2 at = zoomed - shift * layer;
        float gap = nearness(at) - layer;
        if (gap >= 0.0)
            return crossing(before, beforeGap, at, gap);
        before = at;
        beforeGap = gap;
    }
    return crossing(before, beforeGap, zoomed, nearness(zoomed));
}

vec2 drawnFrom(vec2 screen)
{
    if (parallaxShift == vec2(0.0) && parallaxPush == 0.0)
        return screen;
    return mirrored(parallaxed(screen));
}

void main()
{
    vec2 unmoved = pictureAt(qt_TexCoord0);
    vec4 texel = textureGrad(source, pictureAt(drawnFrom(qt_TexCoord0)), dFdx(unmoved), dFdy(unmoved));
    float a = texel.a * cover() * qt_Opacity;
    if (texel.a <= 0.0 || a <= 0.0) {
        fragColor = vec4(0.0);
        return;
    }
    vec3 c = texel.rgb / texel.a;
    vec3 shown = strength > 0.0 && qt_TexCoord0.x >= from ? recoloured(c) : c;
    fragColor = vec4(shown * a, a);
}
