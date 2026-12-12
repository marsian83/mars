import type { Ref } from "react";
import { cn } from "../../../../../utils/cn";
import { capRows, type PixelWord } from "./pixelLetters";

export function PixelText({
	word,
	shadow,
	className,
	ref,
}: {
	word: PixelWord;
	shadow?: string;
	className?: string;
	ref?: Ref<SVGSVGElement>;
}) {
	const rows = capRows + word.rowsBelow;
	return (
		<svg
			ref={ref}
			aria-hidden="true"
			viewBox={`0 0 ${word.columns} ${rows}`}
			shapeRendering="crispEdges"
			className={cn(
				"inline-block max-w-none overflow-visible [--cell:0.1em] supports-[width:round(1em,1px)]:[--cell:round(0.1em,1px)]",
				className,
			)}
			style={{
				width: `calc(var(--cell) * ${word.columns})`,
				height: `calc(var(--cell) * ${rows})`,
				verticalAlign: `calc(var(--cell) * ${-word.rowsBelow})`,
			}}
		>
			{shadow ? (
				<path d={word.path} fill={shadow} transform="translate(0.5 0.5)" />
			) : null}
			<path d={word.path} fill="currentColor" />
		</svg>
	);
}
