export const vertexShader = `#version 300 es
in vec2 aPosition;
out vec2 vUv;
void main() {
	vUv = aPosition * 0.5 + 0.5;
	gl_Position = vec4(aPosition, 0.0, 1.0);
}`;

export const fragmentShader = `#version 300 es
precision highp float;

in vec2 vUv;
out vec4 outColor;

uniform sampler2D uHeight;
uniform vec2 uResolution;
uniform vec3 uEye;
uniform vec3 uTarget;
uniform float uLens;
uniform float uMinMeters;
uniform float uMaxMeters;
uniform float uPlainMeters;
uniform float uScale;
uniform float uPixel;
uniform vec3 uSunDir;
uniform vec3 uSky;
uniform vec3 uSkyLight;
uniform vec3 uGround;
uniform vec3 uGroundDeep;
uniform vec3 uSpace;

const float SIZE = 512.0;

float sampleMeters(ivec2 texel) {
	vec3 c = texelFetch(uHeight, clamp(texel, ivec2(0), ivec2(int(SIZE) - 1)), 0).rgb;
	return mix(uMinMeters, uMaxMeters, (c.r * 65280.0 + c.g * 255.0) / 65535.0);
}

float metersAt(vec2 p) {
	vec2 texel = (p * 0.5 + 0.5) * SIZE - 0.5;
	ivec2 i = ivec2(floor(texel));
	vec2 f = texel - floor(texel);
	float a = sampleMeters(i);
	float b = sampleMeters(i + ivec2(1, 0));
	float c = sampleMeters(i + ivec2(0, 1));
	float d = sampleMeters(i + ivec2(1, 1));
	float h = mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
	float edge = max(abs(p.x), abs(p.y));
	return mix(h, uPlainMeters, smoothstep(0.9, 1.3, edge));
}

float heightAt(vec2 p) {
	return (metersAt(p) - uPlainMeters) * uScale;
}

float grain(vec2 p) {
	return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453);
}

void main() {
	vec2 q = vUv * 2.0 - 1.0;
	float radius = length(q);
	float edge = 1.5 / uResolution.y;
	float inside = 1.0 - smoothstep(1.0 - edge, 1.0, radius);
	if (inside <= 0.0) {
		outColor = vec4(0.0);
		return;
	}

	vec3 forward = normalize(uTarget - uEye);
	vec3 right = normalize(cross(forward, vec3(0.0, 1.0, 0.0)));
	vec3 up = cross(right, forward);
	vec3 rd = normalize(forward + uLens * (q.x * right + q.y * up));
	vec3 ro = uEye;

	float top = (uMaxMeters - uPlainMeters) * uScale + 0.01;
	float t = 0.0;
	float previous = 0.0;
	float clearance = 1e5;
	bool hit = false;
	for (int i = 0; i < 360; i++) {
		vec3 p = ro + rd * t;
		if (p.y > top && rd.y > 0.0) break;
		float d = p.y - heightAt(p.xz);
		if (d < 0.00015 + 0.0004 * t) {
			hit = true;
			break;
		}
		if (t > 0.02) clearance = min(clearance, d / t);
		previous = t;
		t += max(0.0012 + 0.001 * t, d * 0.4);
		if (t > 6.0) break;
	}

	vec3 sky = mix(uSkyLight, uSky, smoothstep(-0.04, 0.32, rd.y));
	float sun = max(dot(rd, uSunDir), 0.0);
	sky += uSkyLight * pow(sun, 18.0) * 0.28;
	vec3 color = sky;

	if (hit) {
		float lo = previous;
		float hi = t;
		for (int i = 0; i < 6; i++) {
			float mid = 0.5 * (lo + hi);
			vec3 p = ro + rd * mid;
			if (p.y - heightAt(p.xz) < 0.0) hi = mid; else lo = mid;
		}
		t = hi;
		vec3 pos = ro + rd * t;
		float e = 1.5 / SIZE;
		float hx = heightAt(pos.xz + vec2(e, 0.0)) - heightAt(pos.xz - vec2(e, 0.0));
		float hz = heightAt(pos.xz + vec2(0.0, e)) - heightAt(pos.xz - vec2(0.0, e));
		vec3 normal = normalize(vec3(-hx, 2.0 * e, -hz));
		float light = clamp(dot(normal, uSunDir), 0.0, 1.0);
		float meters = metersAt(pos.xz);

		vec3 surface = mix(uGroundDeep, uGround, smoothstep(0.05, 0.75, light));
		surface = mix(surface, uSky, pow(light, 4.0) * 0.5);

		float km = meters / 1000.0;
		float width = fwidth(km);
		float line = 1.0 - smoothstep(0.0, width * 1.3, abs(fract(km + 0.5) - 0.5));
		float index = 1.0 - smoothstep(0.0, width * 2.4, abs(fract(km / 5.0 + 0.5) - 0.5) * 5.0);
		float legible = 1.0 - smoothstep(0.18, 0.55, width);
		float relief = smoothstep(1.0, 2.5, km);
		float contour = max(line * 0.55, index * step(2.5, km)) * legible * relief;

		float fog = 1.0 - exp(-t * 0.55);
		surface = mix(surface, uSkyLight, contour * (1.0 - fog));
		color = mix(surface, mix(uSkyLight, uSky, 0.55), fog * 0.9);
	} else {
		float cut = 1.0 - smoothstep(uPixel * 2.2, uPixel * 3.6, clearance);
		color = mix(color, uSpace, cut);
	}

	color += (grain(gl_FragCoord.xy) - 0.5) / 160.0;
	outColor = vec4(color * inside, inside);
}`;
