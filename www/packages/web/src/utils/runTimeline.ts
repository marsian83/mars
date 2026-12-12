export function runTimeline(
	seconds: number,
	frame: (elapsed: number) => void,
	done: () => void,
): () => void {
	let handle = 0;
	const startedAt = performance.now();
	const tick = (now: number) => {
		const elapsed = (now - startedAt) / 1000;
		frame(Math.min(elapsed, seconds));
		if (elapsed >= seconds) {
			done();
			return;
		}
		handle = requestAnimationFrame(tick);
	};
	handle = requestAnimationFrame(tick);
	return () => cancelAnimationFrame(handle);
}
