import { useRef } from "react";
import { olympus } from "./terrain/olympus";
import { Terrain } from "./terrain/Terrain";

const ticks = Array.from({ length: 144 }, (_, i) => i);

function Caption({
	label,
	value,
	className,
}: {
	label: string;
	value: string;
	className?: string;
}) {
	return (
		<div className={className}>
			<p className="font-mono text-[0.6875rem] tracking-[0.14em] text-dust-3 uppercase">
				{label}
			</p>
			<p className="mt-1 font-mono text-[0.8125rem] text-dust-2">{value}</p>
		</div>
	);
}

export function SurveyPlate() {
	const ringRef = useRef<SVGGElement>(null);

	return (
		<figure className="relative mx-auto aspect-square w-[min(44vw,78dvh,40rem)] max-lg:w-[min(88vw,32rem)]">
			<svg
				viewBox="-110 -110 220 220"
				className="absolute inset-0 size-full overflow-visible"
				aria-hidden
			>
				<circle
					r="104"
					fill="none"
					stroke="var(--color-hairline)"
					strokeWidth="0.3"
				/>
				<g ref={ringRef}>
					{ticks.map((i) => {
						const major = i % 12 === 0;
						return (
							<line
								key={i}
								x1="0"
								y1={-104}
								x2="0"
								y2={major ? -99.5 : -102}
								stroke={major ? "var(--color-dust-3)" : "var(--color-hairline)"}
								strokeWidth={major ? 0.45 : 0.3}
								transform={`rotate(${(i * 360) / ticks.length})`}
							/>
						);
					})}
				</g>
				<circle
					r="96.5"
					fill="none"
					stroke="var(--color-hairline)"
					strokeWidth="0.3"
				/>
			</svg>
			<div className="absolute inset-[6%] overflow-hidden rounded-full">
				<Terrain
					className="size-full"
					onView={({ yaw }) => {
						ringRef.current?.setAttribute(
							"transform",
							`rotate(${(-yaw * 180) / Math.PI})`,
						);
					}}
				/>
			</div>
			<figcaption>
				<Caption
					label="Olympus Mons"
					value={`${olympus.latitude.toFixed(2)}° N  ${olympus.longitude.toFixed(2)}° E`}
					className="absolute top-[2%] -left-[2%] max-lg:hidden"
				/>
				<Caption
					label="Summit"
					value="21.2 km above datum"
					className="absolute top-[3%] right-0 text-right max-lg:hidden"
				/>
				<Caption
					label="MOLA · 64 px per degree"
					value="Contours every 1 km · 5× height"
					className="absolute -right-[4%] bottom-[1%] text-right max-lg:hidden"
				/>
			</figcaption>
		</figure>
	);
}
