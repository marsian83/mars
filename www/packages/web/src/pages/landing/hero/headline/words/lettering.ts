import { getStroke } from "perfect-freehand";

export type Lettering = {
	width: number;
	top: number;
	bottom: number;
	late: number;
	strokes: number[][];
};

type Point = [number, number, number];

type Stroke = {
	points: Point[];
	times: number[];
	startsAt: number;
	endsAt: number;
};

const brush = {
	size: 44,
	thinning: 0.74,
	smoothing: 0.55,
	streamline: 0.3,
	simulatePressure: false,
	start: { taper: 26 },
	end: { taper: 70 },
};

const mainSeconds = 1.35;
const liftSeconds = 0.08;
const lateGapSeconds = 0.16;
const lateSpeedup = 1.7;

function unpack(flat: number[]): Point[] {
	const points: Point[] = [];
	for (let i = 0; i + 2 < flat.length; i += 3) {
		points.push([flat[i] ?? 0, flat[i + 1] ?? 0, (flat[i + 2] ?? 50) / 100]);
	}
	return points;
}

function effort(points: Point[]) {
	return points.map((point, i) => {
		const before = points[i - 1];
		const after = points[i + 1];
		if (!before || !after) return 1;
		const ax = point[0] - before[0];
		const ay = point[1] - before[1];
		const bx = after[0] - point[0];
		const by = after[1] - point[1];
		const turn = Math.abs(Math.atan2(ax * by - ay * bx, ax * bx + ay * by));
		return 1 + turn * 2.4;
	});
}

export function planLettering(lettering: Lettering) {
	const unpacked = lettering.strokes.map(unpack);
	const firstLate = unpacked.length - lettering.late;
	const efforts = unpacked.map(effort);
	const mainEffort = efforts
		.slice(0, firstLate)
		.reduce((sum, list) => sum + list.reduce((a, b) => a + b, 0), 0);
	const secondsPerEffort = mainSeconds / mainEffort;

	let clock = 0;
	const strokes: Stroke[] = unpacked.map((points, index) => {
		const late = index >= firstLate;
		if (index > 0) clock += index === firstLate ? lateGapSeconds : liftSeconds;
		const pace = late ? secondsPerEffort / lateSpeedup : secondsPerEffort;
		const startsAt = clock;
		const times = (efforts[index] ?? []).map((cost) => {
			clock += cost * pace;
			return clock;
		});
		return { points, times, startsAt, endsAt: clock };
	});
	return { strokes, seconds: clock };
}

function outline(points: Point[], last: boolean) {
	const shape = getStroke(points, { ...brush, last });
	if (shape.length < 4) return "";
	const [first] = shape;
	if (!first) return "";
	let d = `M${first[0].toFixed(1)},${first[1].toFixed(1)}Q`;
	for (let i = 0; i < shape.length; i++) {
		const a = shape[i];
		const b = shape[(i + 1) % shape.length];
		if (!a || !b) continue;
		d += `${a[0].toFixed(1)},${a[1].toFixed(1)} ${((a[0] + b[0]) / 2).toFixed(1)},${((a[1] + b[1]) / 2).toFixed(1)} `;
	}
	return `${d}Z`;
}

export function strokeAt(stroke: Stroke, elapsed: number) {
	if (elapsed <= stroke.startsAt) return "";
	if (elapsed >= stroke.endsAt) return outline(stroke.points, true);
	let count = stroke.times.findIndex((time) => time > elapsed);
	if (count < 0) count = stroke.points.length;
	return outline(stroke.points.slice(0, Math.max(2, count)), false);
}

export function finishedStroke(stroke: Stroke) {
	return outline(stroke.points, true);
}
