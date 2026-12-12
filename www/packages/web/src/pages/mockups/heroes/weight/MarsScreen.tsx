import { AnimatePresence, motion } from "motion/react";
import { type ReactNode, useRef, useState } from "react";
import { MarsMark, markPaths } from "../../../../brand/MarsMark";
import { spring } from "../../../../lib/feels";
import { Icon } from "../../../../ui/Icon";
import { CalculatorApp } from "./apps/CalculatorApp";
import { StoreApp } from "./apps/StoreApp";
import { TerminalApp } from "./apps/TerminalApp";
import { ThrowableWindow } from "./ThrowableWindow";

const windows: {
	id: string;
	place: { x: number; y: number };
	content: ReactNode;
}[] = [
	{ id: "terminal", place: { x: 0.06, y: 0.2 }, content: <TerminalApp /> },
	{ id: "store", place: { x: 0.9, y: 0.12 }, content: <StoreApp /> },
	{ id: "calculator", place: { x: 0.62, y: 0.95 }, content: <CalculatorApp /> },
];

function Wallpaper() {
	return (
		<div aria-hidden className="absolute inset-0 overflow-hidden bg-space">
			<svg
				aria-hidden
				viewBox="0 0 256 256"
				className="absolute top-1/2 left-1/2 h-[135%] -translate-x-1/2 -translate-y-[46%]"
			>
				<path fill="var(--color-sky)" d={markPaths.sky} />
				<path fill="var(--color-ground)" d={markPaths.ground} />
			</svg>
			<div className="grain absolute inset-0 opacity-[0.07] mix-blend-overlay" />
			<div className="absolute inset-0 bg-[radial-gradient(120%_80%_at_50%_0%,transparent_40%,rgb(11_9_9/0.55))]" />
		</div>
	);
}

function Bar() {
	return (
		<div className="squircle absolute inset-x-3 top-3 z-[100] flex h-9 items-center gap-3 rounded-[10px] bg-glass px-3 ring-1 ring-white/10 backdrop-blur-2xl ring-inset">
			<MarsMark size={16} />
			<div className="flex items-center gap-1.5">
				{[1, 2, 3, 4, 5].map((n) => (
					<span
						key={n}
						className={
							n === 2
								? "h-1.5 w-5 rounded-full bg-sky"
								: "size-1.5 rounded-full bg-dust/35"
						}
					/>
				))}
			</div>
			<span className="absolute left-1/2 -translate-x-1/2 font-text text-[0.75rem] font-medium text-dust tabular-nums">
				Wed 2 Dec 17:42
			</span>
			<span className="ml-auto flex items-center gap-2.5 font-mono text-[0.6875rem] text-dust-2">
				<span className="flex items-end gap-[2px]">
					{[4, 6, 8, 10].map((h) => (
						<span
							key={h}
							className="w-[3px] rounded-[1px] bg-dust/80"
							style={{ height: h }}
						/>
					))}
				</span>
				86%
			</span>
		</div>
	);
}

export function MarsScreen() {
	const room = useRef<HTMLDivElement>(null);
	const [order, setOrder] = useState(windows.map((w) => w.id));
	const [thrown, setThrown] = useState(false);
	const raise = (id: string) =>
		setOrder((current) => [...current.filter((w) => w !== id), id]);

	return (
		<div className="squircle relative h-[min(74dvh,44rem)] w-full overflow-hidden rounded-card ring-1 ring-hairline">
			<Wallpaper />
			<Bar />
			<div ref={room} className="absolute inset-x-3 top-15 bottom-3">
				{windows.map((w) => (
					<ThrowableWindow
						key={w.id}
						room={room}
						place={w.place}
						layer={order.indexOf(w.id) + 1}
						active={order.at(-1) === w.id}
						onRaise={() => raise(w.id)}
						onThrow={() => setThrown(true)}
					>
						{w.content}
					</ThrowableWindow>
				))}
			</div>
			<AnimatePresence>
				{thrown ? null : (
					<motion.p
						initial={{ opacity: 0, y: 8 }}
						animate={{ opacity: 1, y: 0 }}
						exit={{ opacity: 0, transition: spring("FADE") }}
						transition={spring("ENTER", 1.2)}
						className="pointer-events-none absolute bottom-5 left-5 z-[100] flex items-center gap-2 rounded-full bg-space/80 px-3.5 py-2 font-mono text-xs text-dust-2 ring-1 ring-hairline backdrop-blur-xl"
					>
						<Icon name="grab" size={15} className="text-sky" />
						Grab a window and throw it
					</motion.p>
				)}
			</AnimatePresence>
		</div>
	);
}
