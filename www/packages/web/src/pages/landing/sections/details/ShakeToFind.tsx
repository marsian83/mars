import {
	animate,
	motion,
	useMotionValue,
	useReducedMotion,
} from "motion/react";
import { useEffect, useRef } from "react";
import { spring } from "../../../../lib/feels";

const windowMs = 420;
const reversalsNeeded = 4;
const travelNeeded = 360;
const holdMs = 700;
const grown = 3.2;

type Sample = { at: number; x: number };

function shaken(samples: Sample[]) {
	let reversals = 0;
	let travel = 0;
	let direction = 0;
	for (let i = 1; i < samples.length; i++) {
		const step = (samples[i]?.x ?? 0) - (samples[i - 1]?.x ?? 0);
		travel += Math.abs(step);
		const sign = Math.sign(step);
		if (sign !== 0 && direction !== 0 && sign !== direction) reversals += 1;
		if (sign !== 0) direction = sign;
	}
	return reversals >= reversalsNeeded && travel >= travelNeeded;
}

export function ShakeToFind() {
	const reduced = useReducedMotion();
	const x = useMotionValue(-100);
	const y = useMotionValue(-100);
	const scale = useMotionValue(1);
	const opacity = useMotionValue(0);
	const samples = useRef<Sample[]>([]);
	const big = useRef(false);
	const timer = useRef(0);

	useEffect(() => {
		const root = document.documentElement;
		const shrink = () => {
			big.current = false;
			animate(scale, 1, spring("LEAVE"));
			animate(opacity, 0, {
				...spring("FADE"),
				onComplete: () => {
					if (!big.current) root.classList.remove("pointer-found");
				},
			});
		};
		const onMove = (event: PointerEvent) => {
			if (event.pointerType !== "mouse") return;
			x.set(event.clientX);
			y.set(event.clientY);
			const now = performance.now();
			const list = samples.current;
			list.push({ at: now, x: event.clientX });
			while (list.length && now - (list[0]?.at ?? now) > windowMs) list.shift();
			if (big.current) {
				window.clearTimeout(timer.current);
				timer.current = window.setTimeout(shrink, holdMs);
				return;
			}
			if (!shaken(list)) return;
			big.current = true;
			root.classList.add("pointer-found");
			opacity.jump(1);
			if (reduced) scale.jump(grown);
			else animate(scale, grown, spring("POP"));
			window.clearTimeout(timer.current);
			timer.current = window.setTimeout(shrink, holdMs);
		};
		window.addEventListener("pointermove", onMove, { passive: true });
		return () => {
			window.removeEventListener("pointermove", onMove);
			window.clearTimeout(timer.current);
			root.classList.remove("pointer-found");
		};
	}, [reduced]);

	return (
		<motion.div
			aria-hidden
			className="pointer-events-none fixed top-0 left-0 z-[200]"
			style={{ x, y, opacity }}
		>
			<motion.svg
				viewBox="0 0 24 24"
				width={24}
				height={24}
				className="-mt-[3px] -ml-[5px] origin-[5px_3px]"
				style={{ scale }}
			>
				<path
					d="M5.5 3.2v15.6c0 .5.6.8 1 .4l3.6-3.4 2.3 5.2c.2.4.7.6 1.1.4l1.6-.7c.4-.2.6-.7.4-1.1l-2.3-5.1 5-.4c.5 0 .7-.6.3-1L6.4 2.8c-.4-.3-.9 0-.9.4Z"
					fill="#0b0909"
					stroke="#ffffff"
					strokeWidth="1.3"
					strokeLinejoin="round"
				/>
			</motion.svg>
		</motion.div>
	);
}
