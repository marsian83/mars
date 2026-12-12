import { motion } from "motion/react";
import { spring } from "../../../../../lib/feels";
import type { WordProps } from "./types";

const ridge = [
	[100, 62],
	[70.3, 44.3],
	[62.9, 40.9],
	[55.6, 40],
	[44.5, 40],
	[37.1, 40.9],
	[29.7, 44.3],
	[0, 62],
] as const;
const cut = 6;

function polygon(points: readonly (readonly [number, number])[]) {
	return `polygon(${points.map(([x, y]) => `${x}% ${y}%`).join(", ")})`;
}

const skyFrom = polygon([
	[0, -40],
	[100, -40],
	...ridge.map(([x]) => [x, -40] as const),
]);
const skyTo = polygon([[0, -40], [100, -40], ...ridge]);
const groundClip = polygon([
	...ridge.map(([x, y]) => [x, y + cut] as const).reverse(),
	[100, 140],
	[0, 140],
]);

const letterStagger = 0.05;

function Letters({ text, reduced }: { text: string; reduced: boolean }) {
	return text.split("").map((letter, index) => (
		<motion.span
			// biome-ignore lint/suspicious/noArrayIndexKey: letters come from a fixed word and never reorder
			key={`${letter}-${index}`}
			className="inline-block"
			initial={reduced ? false : { y: "0.5em", opacity: 0 }}
			animate={{ y: 0, opacity: 1 }}
			transition={{
				y: spring("ENTER", index * letterStagger),
				opacity: spring("FADE", index * letterStagger),
			}}
		>
			{letter}
		</motion.span>
	));
}

export function YouWord({ text, reduced, onEntered }: WordProps) {
	const skyDelay = text.length * letterStagger + 0.12;
	return (
		<span className="relative inline-block pr-[0.04em]">
			<span
				className="block text-(--word-ground)"
				style={{ clipPath: groundClip }}
			>
				<Letters text={text} reduced={reduced} />
			</span>
			<motion.span
				aria-hidden
				className="absolute inset-0 block text-(--word-sky)"
				initial={reduced ? false : { clipPath: skyFrom }}
				animate={{ clipPath: skyTo }}
				transition={spring("ENTER", skyDelay)}
				onAnimationComplete={onEntered}
			>
				<Letters text={text} reduced={reduced} />
			</motion.span>
		</span>
	);
}
