import { useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { MarsMark } from "../../../../../brand/MarsMark";
import { cn } from "../../../../../utils/cn";
import { startTerrain, type TerrainView } from "./engine";

export function Terrain({
	className,
	onView,
}: {
	className?: string;
	onView: (view: TerrainView) => void;
}) {
	const canvasRef = useRef<HTMLCanvasElement>(null);
	const reduced = Boolean(useReducedMotion());
	const [state, setState] = useState<"loading" | "ready" | "failed">("loading");
	const viewRef = useRef(onView);
	viewRef.current = onView;

	useEffect(() => {
		const canvas = canvasRef.current;
		if (!canvas) return;
		return startTerrain(canvas, {
			reduced,
			onView: (view) => viewRef.current(view),
			onReady: () => setState("ready"),
			onFail: () => setState("failed"),
		});
	}, [reduced]);

	return (
		<div className={cn("relative", className)}>
			{state === "failed" ? (
				<MarsMark size={512} small={false} className="size-full" />
			) : (
				<canvas
					ref={canvasRef}
					aria-hidden
					data-state={state}
					className="block size-full opacity-0 transition-opacity duration-700 data-[state=ready]:opacity-100"
				/>
			)}
		</div>
	);
}
