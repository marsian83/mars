import {
	animate,
	type MotionValue,
	motion,
	useMotionValue,
	useTransform,
} from "motion/react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { spring } from "../../../../../lib/feels";
import { hash } from "../../../../../utils/random";
import { BaselineAnchor } from "./BaselineAnchor";
import type { WordProps } from "./types";

const selectAt = 0.12;
const alignAt = 0.5;
const tidyAt = 0.88;
const deselectAt = 1.42;
const doneAt = deselectAt + 0.2;
const looseEm = 0.065;
const liftEm = 0.075;
const tiltDeg = 4.5;
const marginEm = 0.07;
const capEm = 0.7;
const slackEm = 0.08;
const guideReachEm = 0.35;
const unit = 100;
const handle =
	"absolute top-0 left-0 size-[7px] -translate-x-1/2 -translate-y-1/2 rounded-[1px] bg-space ring-1 ring-(--word-sky)";

function spread(index: number, salt: number) {
	return hash(index, salt) * 2 - 1;
}

function beats(from: number, to: number, total: number) {
	return [0, from / total, (from + 0.06) / total, to / total, 1];
}

function Letter({
	letter,
	index,
	middle,
	track,
	level,
	reduced,
}: {
	letter: string;
	index: number;
	middle: number;
	track: MotionValue<number>;
	level: MotionValue<number>;
	reduced: boolean;
}) {
	const x = useTransform(track, (t) => `${(index - middle) * looseEm * t}em`);
	const y = useTransform(level, (v) => `${spread(index, 1) * liftEm * v}em`);
	const rotate = useTransform(level, (v) => spread(index, 2) * tiltDeg * v);
	return (
		<motion.span
			className="inline-block"
			style={{ x, y, rotate }}
			initial={reduced ? false : { opacity: 0 }}
			animate={{ opacity: 1 }}
			transition={spring("FADE", index * 0.018)}
		>
			{letter}
		</motion.span>
	);
}

function Selection({
	width,
	font,
	count,
	track,
	level,
}: {
	width: number;
	font: number;
	count: number;
	track: MotionValue<number>;
	level: MotionValue<number>;
}) {
	const half = (font * looseEm * (count - 1)) / 2;
	const margin = font * marginEm;
	const left = useTransform(track, (t) => -margin - half * t);
	const right = useTransform(track, (t) => width + margin + half * t);
	const top = useTransform(
		level,
		(v) => -font * (capEm + marginEm + slackEm * Math.max(0, v)),
	);
	const bottom = useTransform(
		level,
		(v) => font * (marginEm + slackEm * Math.max(0, v)),
	);
	const rightLine = useTransform(right, (r) => r - 1);
	const bottomLine = useTransform(bottom, (b) => b - 1);
	const wide = useTransform([left, right], ([l, r]) => Number(r) - Number(l));
	const tall = useTransform([top, bottom], ([t, b]) => Number(b) - Number(t));
	const scaleX = useTransform(wide, (w) => w / unit);
	const scaleY = useTransform(tall, (h) => h / unit);
	const middle = useTransform(
		[left, right],
		([l, r]) => (Number(l) + Number(r)) / 2,
	);
	const below = useTransform(bottom, (b) => b + 6);
	const guideX = useTransform(left, (l) => l - font * guideReachEm);
	const guideScale = useTransform(
		wide,
		(w) => (w + font * guideReachEm * 2) / unit,
	);
	const label = useTransform(
		[wide, tall],
		([w, h]) =>
			`${Math.round(Number(w)).toLocaleString("en")} × ${Math.round(Number(h))}`,
	);
	const shown = deselectAt + 0.16;
	const line = "absolute top-0 left-0 bg-(--word-sky)";

	return (
		<BaselineAnchor>
			<motion.span
				className="absolute top-0 left-0"
				initial={{ opacity: 0 }}
				animate={{ opacity: [0, 0, 1, 1, 0] }}
				transition={{
					duration: shown,
					times: beats(selectAt, deselectAt, shown),
				}}
			>
				<motion.span
					className={`${line} h-px`}
					style={{ width: unit, x: left, y: top, scaleX, originX: 0 }}
				/>
				<motion.span
					className={`${line} h-px`}
					style={{ width: unit, x: left, y: bottomLine, scaleX, originX: 0 }}
				/>
				<motion.span
					className={`${line} w-px`}
					style={{ height: unit, x: left, y: top, scaleY, originY: 0 }}
				/>
				<motion.span
					className={`${line} w-px`}
					style={{ height: unit, x: rightLine, y: top, scaleY, originY: 0 }}
				/>
				{[
					[left, top],
					[right, top],
					[left, bottom],
					[right, bottom],
				].map(([x, y], i) => (
					<motion.span
						// biome-ignore lint/suspicious/noArrayIndexKey: four fixed corners
						key={i}
						className={handle}
						style={{ x, y }}
						initial={{ scale: 0 }}
						animate={{ scale: [0, 0, 1, 1, 0] }}
						transition={{
							duration: shown,
							times: beats(selectAt + 0.04 + i * 0.03, deselectAt, shown),
							ease: ["linear", "backOut", "linear", "easeIn"],
						}}
					/>
				))}
				<motion.span
					className="absolute top-0 left-0 -translate-x-1/2 rounded-[3px] bg-(--word-sky) px-1.5 py-[3px] font-mono text-[0.6875rem] leading-none font-medium tracking-normal whitespace-nowrap text-space"
					style={{ x: middle, y: below }}
				>
					{label}
				</motion.span>
			</motion.span>
			<motion.span
				className={`${line} h-px`}
				style={{ width: unit, x: guideX, scaleX: guideScale, originX: 0 }}
				initial={{ opacity: 0 }}
				animate={{ opacity: [0, 0, 1, 1, 0] }}
				transition={{
					duration: alignAt + 0.42,
					times: beats(alignAt - 0.08, alignAt + 0.3, alignAt + 0.42),
				}}
			/>
		</BaselineAnchor>
	);
}

export function ProfessionalsWord({ text, reduced, onEntered }: WordProps) {
	const letters = text.split("");
	const middle = (letters.length - 1) / 2;
	const wordRef = useRef<HTMLSpanElement>(null);
	const [box, setBox] = useState({ width: 0, font: 0 });
	const track = useMotionValue(reduced ? 0 : 1);
	const level = useMotionValue(reduced ? 0 : 1);

	useLayoutEffect(() => {
		const word = wordRef.current;
		if (!word) return;
		setBox({
			width: word.offsetWidth,
			font: Number.parseFloat(getComputedStyle(word).fontSize),
		});
	}, []);

	useEffect(() => {
		if (reduced) {
			onEntered();
			return;
		}
		const moves = [
			animate(level, 0, spring("SNAP", alignAt)),
			animate(track, 0, spring("SNAP", tidyAt)),
		];
		const timer = setTimeout(onEntered, doneAt * 1000);
		return () => {
			for (const move of moves) move.stop();
			clearTimeout(timer);
		};
	}, []);

	return (
		<span ref={wordRef} className="relative inline-block text-(--word-ink)">
			{!reduced && box.width > 0 ? (
				<Selection
					width={box.width}
					font={box.font}
					count={letters.length}
					track={track}
					level={level}
				/>
			) : null}
			{letters.map((letter, index) => (
				<Letter
					// biome-ignore lint/suspicious/noArrayIndexKey: letters come from a fixed word and never reorder
					key={`${letter}-${index}`}
					letter={letter}
					index={index}
					middle={middle}
					track={track}
					level={level}
					reduced={reduced}
				/>
			))}
		</span>
	);
}
