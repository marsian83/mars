import { between, pick } from "../../../../../utils/random";
import { capRows, type PixelWord } from "./pixelLetters";

const stepsPerSecond = 14;
const travel = 0.38;
const sweep = 0.5;
const roomAbove = 4;
const roomBelow = 4;
const roomBeside = 2;

type Block = {
	x: number;
	y: number;
	fromX: number;
	fromY: number;
	at: number;
	ink: string;
};

export type Assembly = {
	seconds: number;
	draw: (elapsed: number) => void;
	clear: () => void;
};

function ease(progress: number) {
	const p = Math.min(1, Math.max(0, progress));
	return 1 - (1 - p) ** 3;
}

export function createAssembly(
	canvas: HTMLCanvasElement,
	word: PixelWord,
	block: number,
	inks: string[],
): Assembly {
	const ink = word.columns * block;
	const scatter = capRows * block;
	const above = (capRows + roomAbove) * block;
	const width = ink + roomBeside * block;
	const height = above + roomBelow * block;
	const ratio = Math.min(window.devicePixelRatio || 1, 2);
	canvas.width = Math.round(width * ratio);
	canvas.height = Math.round(height * ratio);
	canvas.style.width = `${width}px`;
	canvas.style.height = `${height}px`;
	canvas.style.transform = `translateY(${-above}px)`;
	const context = canvas.getContext("2d");
	if (!context) return { seconds: 0, draw: () => {}, clear: () => {} };

	const blocks: Block[] = word.cells.map((cell) => {
		const x = cell.x * block;
		const y = (cell.y + roomAbove) * block;
		return {
			x,
			y,
			fromX: x + between(-1.8, 1.8) * scatter,
			fromY: y + between(0.6, 2.3) * scatter,
			at: (x / ink) * sweep + between(0, 0.22),
			ink: pick(inks),
		};
	});

	const snap = (value: number) => Math.round(value / block) * block;
	context.setTransform(ratio, 0, 0, ratio, 0, 0);

	return {
		seconds: sweep + 0.22 + travel,
		draw(elapsed) {
			const stepped = Math.floor(elapsed * stepsPerSecond) / stepsPerSecond;
			context.clearRect(0, 0, width, height);
			for (const b of blocks) {
				const progress = (stepped - b.at) / travel;
				if (progress <= 0) continue;
				const t = ease(progress);
				context.globalAlpha = Math.min(1, progress * 3);
				context.fillStyle = b.ink;
				context.fillRect(
					snap(b.fromX + (b.x - b.fromX) * t),
					snap(b.fromY + (b.y - b.fromY) * t),
					block,
					block,
				);
			}
			context.globalAlpha = 1;
		},
		clear() {
			context.clearRect(0, 0, width, height);
		},
	};
}
