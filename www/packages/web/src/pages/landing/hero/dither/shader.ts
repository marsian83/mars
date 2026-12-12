import { depthParallaxGlsl } from "../../../../lib/depthParallax";

export const vertexShader = `#version 300 es
in vec2 aPosition;
void main() {
	gl_Position = vec4(aPosition, 0.0, 1.0);
}`;

export const fragmentShader = `#version 300 es
precision highp float;

out vec4 outColor;

uniform sampler2D uImage;
uniform vec2 uResolution;
uniform float uReveal;
uniform vec3 uRamp[5];

${depthParallaxGlsl}
float bayer(ivec2 p) {
	int x = p.x & 7;
	int y = p.y & 7;
	int xy = x ^ y;
	int v = ((xy & 1) << 5) | ((x & 1) << 4) | ((xy & 2) << 2) | ((x & 2) << 1) | ((xy & 4) >> 1) | ((x & 4) >> 2);
	return (float(v) + 0.5) / 64.0;
}

void main() {
	vec2 cell = floor(gl_FragCoord.xy);
	vec2 screen = vec2(gl_FragCoord.x, uResolution.y - gl_FragCoord.y) / uResolution;

	vec2 uv = pictureAt(drawnFrom(screen, uResolution.x / uResolution.y));

	float lum = texture(uImage, uv).r;
	lum = pow(lum, 2.1);

	float aspect = uResolution.x / uResolution.y;
	float wide = smoothstep(0.85, 1.3, aspect);
	vec2 radius = vec2(mix(0.62, 0.36, wide), mix(0.3, 0.3, wide));
	float copy = 1.0 - smoothstep(0.45, 1.25, length((screen - vec2(0.5, 0.5)) / radius));
	float header = 1.0 - smoothstep(0.0, 0.16, screen.y);
	lum *= (1.0 - 0.78 * copy) * (1.0 - 0.5 * header);

	float spread = length((screen - vec2(0.5, 0.55)) * vec2(aspect, 1.0)) / max(aspect, 1.0);
	lum *= clamp(uReveal * 1.6 - spread * 0.6, 0.0, 1.0);

	float level = lum * 4.0 + bayer(ivec2(cell)) - 0.5;
	int index = int(clamp(floor(level + 0.5), 0.0, 4.0));
	outColor = vec4(uRamp[index], 1.0);
}`;
