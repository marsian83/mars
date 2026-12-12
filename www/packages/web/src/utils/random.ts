export function between(low: number, high: number) {
	return low + Math.random() * (high - low);
}

export function pick<T>(items: readonly T[]): T {
	const item = items[Math.floor(Math.random() * items.length)];
	if (item === undefined) throw new Error("pick from an empty list");
	return item;
}

export function hash(...values: number[]) {
	let h = 2166136261;
	for (const value of values) {
		h ^= Math.floor(value) * 16777619;
		h = Math.imul(h ^ (h >>> 13), 1274126177);
	}
	return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}
