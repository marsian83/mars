import { useEffect, useMemo, useRef, useState } from "react";
import { cssVar } from "../../../../../utils/cssColor";
import { runTimeline } from "../../../../../utils/runTimeline";
import { BaselineAnchor } from "./BaselineAnchor";
import { PixelText } from "./PixelText";
import { createAssembly } from "./pixelAssembly";
import { pixelWord } from "./pixelLetters";
import type { WordProps } from "./types";

export function GamersWord({ text, reduced, onEntered }: WordProps) {
	const word = useMemo(() => pixelWord(text), [text]);
	const drawingRef = useRef<SVGSVGElement>(null);
	const canvasRef = useRef<HTMLCanvasElement>(null);
	const [landed, setLanded] = useState(reduced);

	useEffect(() => {
		const drawing = drawingRef.current;
		const canvas = canvasRef.current;
		if (!drawing || !canvas) return;
		if (reduced) {
			onEntered();
			return;
		}
		const block = drawing.clientWidth / word.columns;
		const assembly = createAssembly(canvas, word, block, [
			cssVar(drawing, "--word-sky"),
			cssVar(drawing, "--word-sky"),
			cssVar(drawing, "--word-ink"),
			cssVar(drawing, "--word-ground"),
		]);
		return runTimeline(assembly.seconds, assembly.draw, () => {
			assembly.clear();
			setLanded(true);
			onEntered();
		});
	}, []);

	return (
		<span
			data-landed={landed || undefined}
			className="group relative inline-block text-(--word-ink)"
		>
			<BaselineAnchor>
				<canvas ref={canvasRef} className="absolute left-0 max-w-none" />
			</BaselineAnchor>
			<PixelText
				ref={drawingRef}
				word={word}
				shadow="var(--word-ground)"
				className="opacity-0 group-data-landed:animate-[land_0.42s_steps(6)_both]"
			/>
		</span>
	);
}
