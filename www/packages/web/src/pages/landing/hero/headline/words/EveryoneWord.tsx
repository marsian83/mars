import { useEffect, useRef } from "react";
import { hash } from "../../../../../utils/random";
import { runTimeline } from "../../../../../utils/runTimeline";
import { PixelText } from "./PixelText";
import { pixelWord } from "./pixelLetters";
import type { WordProps } from "./types";

const guises = [
	"pixel text-[1em] text-(--word-sky)",
	"font-mono text-[0.8em] font-semibold text-(--word-ink)",
	"font-text text-[0.92em] font-[300] italic text-(--word-sky-light)",
	"pixel text-[1em] text-(--word-ground)",
	"font-mono text-[0.8em] font-semibold text-(--word-sky)",
	"font-text text-[0.92em] font-[800] text-(--word-ground)",
];
const guiseBase =
	"group absolute bottom-0 left-1/2 -translate-x-1/2 whitespace-nowrap leading-[1.1]";
const firstAt = 0.08;
const stagger = 0.07;
const guiseSeconds = 0.075;
const guisesPerLetter = 4;
const fallSeconds = 0.16;
const wobbleSeconds = 0.3;
const waveGap = 0.1;
const waveStagger = 0.05;
const waveSeconds = 0.36;

type Pose = { y: number; sx: number; sy: number; lit: boolean };

const rest: Pose = { y: 0, sx: 1, sy: 1, lit: false };

function guiseFor(letter: number, step: number) {
	return guises[(letter * 2 + step) % guises.length] ?? "";
}

function spread(letter: number, salt: number) {
	return hash(letter, salt) * 2 - 1;
}

function hop(t: number): Pose {
	if (t < fallSeconds) {
		const fall = t / fallSeconds;
		const stretch = 0.14 * (1 - fall);
		return {
			y: -0.15 * (1 - fall * fall),
			sx: 1 - stretch * 0.5,
			sy: 1 + stretch,
			lit: false,
		};
	}
	const u = t - fallSeconds;
	const squash = 0.17 * Math.exp(-u * 13) * Math.cos(u * 32);
	return { y: 0, sx: 1 + squash * 0.6, sy: 1 - squash, lit: false };
}

function wave(t: number): Pose {
	const lift = Math.sin((Math.PI * t) / waveSeconds);
	return {
		y: -0.13 * lift,
		sx: 1 - 0.03 * lift,
		sy: 1 + 0.06 * lift,
		lit: lift > 0.3,
	};
}

export function EveryoneWord({ text, reduced, onEntered }: WordProps) {
	const letters = text.split("");
	const guiseRefs = useRef<(HTMLSpanElement | null)[]>([]);
	const finalRefs = useRef<(HTMLSpanElement | null)[]>([]);

	useEffect(() => {
		if (reduced) {
			onEntered();
			return;
		}
		const shown = letters.map(() => -2);
		const landsAt = letters.map(
			(_, i) => firstAt + i * stagger + guisesPerLetter * guiseSeconds,
		);
		const waveAt = (landsAt.at(-1) ?? 0) + fallSeconds + waveGap;
		const end = waveAt + (letters.length - 1) * waveStagger + waveSeconds;
		return runTimeline(
			end,
			(elapsed) => {
				letters.forEach((_, i) => {
					const guise = guiseRefs.current[i];
					const final = finalRefs.current[i];
					if (!guise || !final) return;
					const local = elapsed - firstAt - i * stagger;
					const step =
						local < 0
							? -1
							: Math.min(guisesPerLetter, Math.floor(local / guiseSeconds));
					if (step !== shown[i]) {
						shown[i] = step;
						if (step >= 0 && step < guisesPerLetter) {
							guise.className = `${guiseBase} ${guiseFor(i, step)}`;
							guise.style.transform = `translateY(${spread(i, step) * 0.06}em) rotate(${spread(i, step + 9) * 11}deg)`;
							guise.style.opacity = "1";
						} else {
							guise.style.opacity = "0";
						}
					}
					const landed = elapsed - (landsAt[i] ?? 0);
					const waved = elapsed - waveAt - i * waveStagger;
					const pose =
						landed < 0
							? null
							: waved >= 0 && waved <= waveSeconds
								? wave(waved)
								: landed < fallSeconds + wobbleSeconds
									? hop(landed)
									: rest;
					final.style.opacity = pose ? "1" : "0";
					if (!pose) return;
					final.style.transform = `translateY(${pose.y}em) scale(${pose.sx}, ${pose.sy})`;
					final.style.color = pose.lit ? "var(--word-sky)" : "";
				});
			},
			onEntered,
		);
	}, []);

	return (
		<span className="inline-block text-(--word-ink)">
			{letters.map((letter, i) => (
				<span
					// biome-ignore lint/suspicious/noArrayIndexKey: letters come from a fixed word and never reorder
					key={`${letter}-${i}`}
					className="relative inline-block"
				>
					<span
						ref={(element) => {
							guiseRefs.current[i] = element;
						}}
						aria-hidden
						className={`${guiseBase} opacity-0`}
					>
						<span className="group-[.pixel]:hidden">{letter}</span>
						<PixelText
							word={pixelWord(letter)}
							className="hidden group-[.pixel]:inline-block"
						/>
					</span>
					<span
						ref={(element) => {
							finalRefs.current[i] = element;
						}}
						className="inline-block origin-bottom"
						style={{ opacity: reduced ? 1 : 0 }}
					>
						{letter}
					</span>
				</span>
			))}
		</span>
	);
}
