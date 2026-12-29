#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 ink;
    vec2 extent;
    vec2 from;
    vec2 tip;
};

layout(binding = 1) uniform sampler2D source;

const float lineHalf = 0.9;
const float gapHalf = 1.35;
const float fullWidthAt = 2.0;

float stripe(vec2 along, float reach, float middle, float halfWidth)
{
    vec2 past = vec2(abs(along.x - reach * 0.5) - reach * 0.5, abs(along.y - middle) - halfWidth);
    return clamp(0.5 - max(past.x, past.y) / fwidth(along.y), 0.0, 1.0);
}

void main()
{
    vec2 path = tip - from;
    float reach = length(path);
    vec4 picture = texture(source, qt_TexCoord0);
    if (reach < 0.05) {
        fragColor = picture * qt_Opacity;
        return;
    }
    vec2 way = path / reach;
    vec2 at = (qt_TexCoord0 - 0.5) * extent - from;
    vec2 along = vec2(dot(at, way), dot(at, vec2(way.y, -way.x)));
    float width = min(1.0, reach / fullWidthAt);
    float gap = stripe(along, reach, gapHalf * width, gapHalf * width);
    float line = stripe(along, reach, 0.0, lineHalf * width);
    fragColor = mix(picture * (1.0 - gap), ink, line) * qt_Opacity;
}
