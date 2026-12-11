#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec4 tileTop;
    vec4 tileBottom;
    vec4 lightInk;
    vec4 darkInk;
    vec4 sunInk;
};

layout(binding = 1) uniform sampler2D source;

void main()
{
    vec4 ink = texture(source, qt_TexCoord0);
    float bare = max(0.0, ink.a - ink.r - ink.g - ink.b);
    vec3 color = mix(tileTop, tileBottom, qt_TexCoord0.y).rgb * bare + lightInk.rgb * ink.r
        + darkInk.rgb * ink.g + sunInk.rgb * ink.b;
    fragColor = vec4(color, ink.a) * qt_Opacity;
}
