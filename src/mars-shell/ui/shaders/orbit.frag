#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 size;
    float thickness;
    vec4 color;
};

void main()
{
    vec2 fromCentre = (qt_TexCoord0 - 0.5) * size;
    vec2 radii = 0.5 * size - thickness;
    float reach = max(length(fromCentre / radii), 1e-3);
    vec2 slope = fromCentre / (radii * radii * reach);
    float distance = abs(reach - 1.0) / max(length(slope), 1e-6);
    float pixel = max(fwidth(distance), 1e-4);
    float cover = clamp((0.5 * thickness - distance) / pixel + 0.5, 0.0, 1.0);
    fragColor = color * cover * qt_Opacity;
}
