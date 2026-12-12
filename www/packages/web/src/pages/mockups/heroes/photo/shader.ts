export const vertex = `
attribute vec2 position;
varying vec2 vUv;

void main() {
	vUv = position * 0.5 + 0.5;
	gl_Position = vec4(position, 0.0, 1.0);
}
`;

export const fragment = `
precision highp float;

uniform sampler2D uColor;
uniform sampler2D uDepth;
uniform vec2 uImage;
uniform vec2 uView;
uniform vec2 uFocus;
uniform float uScroll;
varying vec2 vUv;

const float MIN_FILL = 0.62;
const float LAG = 0.06;
const float DOLLY = 0.06;
const vec3 SPACE = vec3(0.043, 0.035, 0.035);

vec2 place(vec2 uv) {
	float view = uView.x / uView.y;
	float image = uImage.x / uImage.y;
	float height = max(view / image, MIN_FILL);
	float width = height * image / view;
	float x = clamp(uFocus.x, 0.5 / width, 1.0 - 0.5 / width) + (uv.x - 0.5) / width;
	float y = clamp(uFocus.y - 0.5 / height, 0.0, max(1.0 - 1.0 / height, 0.0)) + uv.y / height;
	return vec2(x, y);
}

void main() {
	vec2 uv = place(vUv);
	float near = texture2D(uDepth, clamp(uv, 0.0, 1.0)).r;
	vec2 at = uv;
	at.y += uScroll * LAG * (1.0 - near);
	at = uFocus + (at - uFocus) / (1.0 + uScroll * DOLLY * near);
	vec3 color = texture2D(uColor, clamp(at, 0.0, 1.0)).rgb;
	float horizon = smoothstep(1.0, 0.9, at.y);
	gl_FragColor = vec4(mix(SPACE, color, horizon), 1.0);
}
`;
