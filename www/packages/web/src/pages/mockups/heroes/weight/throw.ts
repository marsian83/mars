export const throwRules = {
	sampleSeconds: 0.07,
	throwSpeed: 500,
	carrySeconds: 0.3,
	lift: 1.02,
};

export type Sample = { at: number; x: number; y: number };

export function releaseVelocity(samples: Sample[]) {
	const last = samples.at(-1);
	if (!last) return { x: 0, y: 0 };
	const window = samples.filter(
		(sample) => last.at - sample.at <= throwRules.sampleSeconds,
	);
	const first = window[0] ?? last;
	const seconds = last.at - first.at;
	if (seconds <= 0) return { x: 0, y: 0 };
	return { x: (last.x - first.x) / seconds, y: (last.y - first.y) / seconds };
}

export function restingPlace(
	from: { x: number; y: number },
	velocity: { x: number; y: number },
	room: { width: number; height: number },
) {
	const clamp = (value: number, max: number) =>
		Math.min(Math.max(value, 0), Math.max(max, 0));
	return {
		x: clamp(from.x + velocity.x * throwRules.carrySeconds, room.width),
		y: clamp(from.y + velocity.y * throwRules.carrySeconds, room.height),
	};
}
