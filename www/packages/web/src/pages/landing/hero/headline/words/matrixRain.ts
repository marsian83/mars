import { between, hash } from "../../../../../utils/random";

const glyphs = "01{}[]<>/\\=+*#$%&;:|~^ｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉ";
const lanesPerCell = 3;
const trail = 11;
const rampIn = 0.08;
const fadeOut = 0.75;

type Lane = { cell: number; offset: number; speed: number };

export type RainInks = { head: string; body: string; tail: string };

export type Rain = {
	draw: (elapsed: number, opensAt: number[], settlesAt: number[]) => void;
};

function envelope(elapsed: number, opensAt: number, settlesAt: number) {
	if (elapsed < opensAt) return 0;
	if (elapsed < settlesAt) return Math.min(1, (elapsed - opensAt) / rampIn);
	return Math.max(0, 1 - (elapsed - settlesAt) / fadeOut);
}

export function createRain(
	canvas: HTMLCanvasElement,
	cells: number,
	cellWidth: number,
	height: number,
	inks: RainInks,
): Rain {
	const ratio = Math.min(window.devicePixelRatio || 1, 2);
	canvas.width = Math.round(cells * cellWidth * ratio);
	canvas.height = Math.round(height * ratio);
	const context = canvas.getContext("2d");
	if (!context) return { draw: () => {} };
	context.setTransform(ratio, 0, 0, ratio, 0, 0);

	const glyphSize = cellWidth / lanesPerCell;
	const rows = Math.ceil(height / glyphSize);
	const lanes: Lane[] = Array.from(
		{ length: cells * lanesPerCell },
		(_, i) => ({
			cell: Math.floor(i / lanesPerCell),
			offset: between(-rows, rows),
			speed: between(22, 38),
		}),
	);
	const fade = context.createLinearGradient(0, 0, 0, height);
	fade.addColorStop(0, "rgba(0,0,0,0)");
	fade.addColorStop(0.28, "rgba(0,0,0,1)");
	fade.addColorStop(0.78, "rgba(0,0,0,1)");
	fade.addColorStop(1, "rgba(0,0,0,0)");

	return {
		draw(elapsed, opensAt, settlesAt) {
			context.globalCompositeOperation = "source-over";
			context.clearRect(0, 0, cells * cellWidth, height);
			context.font = `600 ${glyphSize * 1.1}px "Geist Mono Variable", monospace`;
			context.textAlign = "center";
			context.textBaseline = "top";
			lanes.forEach((lane, laneIndex) => {
				const strength = envelope(
					elapsed,
					opensAt[lane.cell] ?? 0,
					settlesAt[lane.cell] ?? 0,
				);
				if (strength <= 0) return;
				const x =
					lane.cell * cellWidth +
					((laneIndex % lanesPerCell) + 0.5) * glyphSize;
				const head = (lane.offset + lane.speed * elapsed) % (rows + trail);
				for (let step = 0; step < trail; step++) {
					const row = Math.floor(head) - step;
					if (row < 0 || row >= rows) continue;
					const flicker = Math.floor(elapsed * 18 + laneIndex * 3.7 + row);
					const glyph =
						glyphs[Math.floor(hash(laneIndex, row, flicker) * glyphs.length)] ??
						"0";
					context.globalAlpha =
						strength * (1 - step / trail) ** 0.7 * (step === 0 ? 1 : 0.9);
					context.fillStyle =
						step === 0 ? inks.head : step < 3 ? inks.body : inks.tail;
					context.fillText(glyph, x, row * glyphSize);
				}
			});
			context.globalAlpha = 1;
			context.globalCompositeOperation = "destination-in";
			context.fillStyle = fade;
			context.fillRect(0, 0, cells * cellWidth, height);
		},
	};
}
