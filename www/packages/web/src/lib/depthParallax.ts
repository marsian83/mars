export const depthParallaxGlsl = `
uniform sampler2D uDepth;
uniform vec2 uDepthSize;
uniform vec2 uCropOrigin;
uniform vec2 uCropSize;
uniform vec2 uParallaxShift;
uniform float uParallaxPush;
uniform float uEdgeRoom;

const int MOST_DEPTH_LAYERS = 32;
const float MAP_PIXELS_PER_LAYER = 1.5;

vec2 pictureAt(vec2 screen) {
	return uCropOrigin + screen * uCropSize;
}

float nearness(vec2 screen) {
	return textureLod(uDepth, pictureAt(screen), 0.0).r;
}

float depthLayers(vec2 shift) {
	float mapPixels = length(shift * uCropSize * uDepthSize);
	return clamp(ceil(mapPixels / MAP_PIXELS_PER_LAYER), 1.0, float(MOST_DEPTH_LAYERS));
}

vec2 crossing(vec2 before, float beforeGap, vec2 at, float gap) {
	return mix(before, at, clamp(beforeGap / (beforeGap - gap), 0.0, 1.0));
}

vec2 parallaxed(vec2 screen, float aspect) {
	vec2 sideways = uParallaxShift * vec2(1.0, aspect);
	float zoom = 1.0 + uEdgeRoom * max(abs(sideways.x), abs(sideways.y));
	vec2 zoomed = 0.5 + (screen - 0.5) / zoom;
	vec2 shift = sideways + uParallaxPush * (zoomed - 0.5);
	float layers = depthLayers(shift);
	vec2 before = zoomed - shift;
	float beforeGap = nearness(before) - 1.0;
	if (beforeGap >= 0.0) return before;
	for (int i = 1; i < MOST_DEPTH_LAYERS; ++i) {
		if (float(i) >= layers) break;
		float layer = 1.0 - float(i) / layers;
		vec2 at = zoomed - shift * layer;
		float gap = nearness(at) - layer;
		if (gap >= 0.0) return crossing(before, beforeGap, at, gap);
		before = at;
		beforeGap = gap;
	}
	return crossing(before, beforeGap, zoomed, nearness(zoomed));
}

vec2 drawnFrom(vec2 screen, float aspect) {
	if (uParallaxShift == vec2(0.0) && uParallaxPush == 0.0) return screen;
	return parallaxed(screen, aspect);
}
`;

export const parallax = {
	reach: 0.015,
	edgeRoom: 2.2,
	stepBackGrowth: 0.06,
	nudgeSeconds: 1,
	nudgeSize: 0.6,
	nudgePeakAt: 1 / 3,
	settleSeconds: 1.2,
};

export function nudgedBy(at: number) {
	const peak = parallax.nudgePeakAt;
	return (at / peak) ** 2 * ((1 - at) / (1 - peak)) ** 4;
}

export function settledFrom(at: number) {
	return (1 - at) ** 3 * (1 + 3 * at);
}

export type Crop = { origin: [number, number]; size: [number, number] };

export function coverCrop(
	view: [number, number],
	image: [number, number],
	focus: [number, number],
	overscan = 1,
): Crop {
	const scale = Math.max(view[0] / image[0], view[1] / image[1]) * overscan;
	const size: [number, number] = [
		Math.min(1, view[0] / (image[0] * scale)),
		Math.min(1, view[1] / (image[1] * scale)),
	];
	const origin: [number, number] = [
		Math.min(Math.max(focus[0] - size[0] / 2, 0), 1 - size[0]),
		Math.min(Math.max(focus[1] - size[1] / 2, 0), 1 - size[1]),
	];
	return { origin, size };
}
