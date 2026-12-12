import { useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { cn } from "../../../../utils/cn";
import { type DitherHandle, startDither } from "./engine";

export function DitheredImage({
	src,
	depthSrc,
	focus,
	ramp,
	still = false,
	className,
}: {
	src: string;
	depthSrc: string;
	focus: [number, number];
	ramp: string[];
	still?: boolean;
	className?: string;
}) {
	const canvasRef = useRef<HTMLCanvasElement>(null);
	const reduced = Boolean(useReducedMotion()) || still;
	const [state, setState] = useState<"loading" | "ready" | "failed">("loading");
	const handle = useRef<DitherHandle | null>(null);
	const rampRef = useRef(ramp);
	rampRef.current = ramp;

	useEffect(() => {
		const canvas = canvasRef.current;
		if (!canvas) return;
		const started = startDither(canvas, {
			imageUrl: src,
			depthUrl: depthSrc,
			focus,
			ramp: rampRef.current,
			reduced,
			onReady: () => setState("ready"),
			onFail: () => setState("failed"),
		});
		handle.current = started;
		return () => {
			started.stop();
			handle.current = null;
		};
	}, [src, depthSrc, reduced]);

	const rampKey = ramp.join();
	useEffect(() => {
		handle.current?.setRamp(rampRef.current);
	}, [rampKey]);

	if (state === "failed") {
		return (
			<img
				src={src}
				alt=""
				className={cn(
					"object-cover opacity-30 mix-blend-luminosity",
					className,
				)}
				style={{ objectPosition: `${focus[0] * 100}% ${focus[1] * 100}%` }}
			/>
		);
	}

	return (
		<canvas
			ref={canvasRef}
			aria-hidden
			className={cn("block [image-rendering:pixelated]", className)}
		/>
	);
}
