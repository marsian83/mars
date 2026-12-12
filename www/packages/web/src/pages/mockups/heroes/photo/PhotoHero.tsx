import { useReducedMotion } from "motion/react";
import { useEffect, useRef, useState } from "react";
import colorUrl from "../../../../assets/images/hero.webp";
import depthUrl from "../../../../assets/images/hero-depth.webp";
import { cn } from "../../../../utils/cn";
import { startHero } from "./engine";

const FOCUS: [number, number] = [0.42, 0.62];

export function PhotoHero() {
	const sectionRef = useRef<HTMLElement>(null);
	const canvasRef = useRef<HTMLCanvasElement>(null);
	const [state, setState] = useState<"loading" | "ready" | "failed">("loading");
	const still = Boolean(useReducedMotion());

	useEffect(() => {
		if (!sectionRef.current || !canvasRef.current) return;
		return startHero({
			canvas: canvasRef.current,
			section: sectionRef.current,
			colorUrl,
			depthUrl,
			focus: FOCUS,
			still,
			onReady: () => setState("ready"),
			onFail: () => setState("failed"),
		});
	}, [still]);

	return (
		<section
			ref={sectionRef}
			className="relative isolate h-svh min-h-[36rem] overflow-hidden bg-space"
		>
			{state === "failed" ? (
				<img
					src={colorUrl}
					alt=""
					className="absolute inset-0 size-full object-cover object-[42%_100%]"
				/>
			) : (
				<canvas
					ref={canvasRef}
					aria-hidden
					className={cn(
						"absolute inset-0 block size-full transition-opacity duration-1000",
						state === "ready" ? "opacity-100" : "opacity-0",
					)}
				/>
			)}
			<div className="absolute inset-x-0 bottom-0 h-1/3 bg-linear-to-t from-space via-space/60 to-transparent" />

			<div className="relative flex h-full flex-col justify-end gap-6 px-6 pb-16 sm:px-12 sm:pb-20">
				<h1 className="text-6xl font-semibold tracking-tight sm:text-8xl">
					Mars
				</h1>
				<p className="max-w-md text-lg text-dust-2">
					A desktop built on Arch and Hyprland.
				</p>
				<div className="flex gap-3">
					<a
						href="#download"
						className="rounded-full bg-sky px-5 py-2.5 font-medium text-space"
					>
						Download ISO
					</a>
				</div>
			</div>
		</section>
	);
}
