import { useEffect, useId, useMemo, useRef } from "react";
import { runTimeline } from "../../../../../utils/runTimeline";
import artistsLettering from "./artists.lettering.json";
import { finishedStroke, planLettering, strokeAt } from "./lettering";
import type { WordProps } from "./types";

const emPerUnit = 1.02 / (artistsLettering.bottom - artistsLettering.top);
const pad = 60;
const box = {
	x: -pad,
	y: artistsLettering.top - pad,
	width: artistsLettering.width + pad * 2,
	height: artistsLettering.bottom - artistsLettering.top + pad * 2,
};

export function ArtistsWord({ reduced, onEntered }: WordProps) {
	const id = useId();
	const plan = useMemo(() => planLettering(artistsLettering), []);
	const pathRefs = useRef<(SVGPathElement | null)[]>([]);

	useEffect(() => {
		if (reduced) {
			onEntered();
			return;
		}
		const drawn = plan.strokes.map(() => false);
		return runTimeline(
			plan.seconds,
			(elapsed) => {
				plan.strokes.forEach((stroke, i) => {
					const path = pathRefs.current[i];
					if (!path || drawn[i] || elapsed < stroke.startsAt) return;
					path.setAttribute("d", strokeAt(stroke, elapsed));
					if (elapsed >= stroke.endsAt) drawn[i] = true;
				});
			},
			onEntered,
		);
	}, [plan]);

	const ink = `${id}-ink`;

	return (
		<svg
			aria-hidden
			className="inline-block overflow-visible"
			viewBox={`${box.x} ${box.y} ${box.width} ${box.height}`}
			style={{
				width: `${box.width * emPerUnit}em`,
				height: `${box.height * emPerUnit}em`,
				verticalAlign: `${-(box.y + box.height) * emPerUnit}em`,
				marginInline: `${-pad * emPerUnit}em`,
			}}
		>
			<defs>
				<linearGradient
					id={ink}
					gradientUnits="userSpaceOnUse"
					x1="0"
					y1={artistsLettering.top}
					x2={artistsLettering.width}
					y2={artistsLettering.bottom}
				>
					<stop offset="0" stopColor="var(--word-sky-light)" />
					<stop offset="0.55" stopColor="var(--word-sky)" />
					<stop offset="1" stopColor="var(--word-sky)" />
				</linearGradient>
			</defs>
			<g fill={`url(#${ink})`}>
				{plan.strokes.map((stroke, i) => (
					<path
						// biome-ignore lint/suspicious/noArrayIndexKey: strokes come from fixed lettering data and never reorder
						key={i}
						ref={(element) => {
							pathRefs.current[i] = element;
						}}
						d={reduced ? finishedStroke(stroke) : ""}
					/>
				))}
			</g>
		</svg>
	);
}
