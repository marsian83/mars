import { useReducedMotion } from "motion/react";

const moons = [
	{
		name: "Phobos",
		rx: 128,
		ry: 34,
		tilt: -14,
		radius: 1.6,
		seconds: 70,
		start: 0.18,
	},
	{
		name: "Deimos",
		rx: 162,
		ry: 50,
		tilt: -14,
		radius: 1.1,
		seconds: 190,
		start: 0.62,
	},
];

function ellipsePath(rx: number, ry: number) {
	return `M ${-rx} 0 A ${rx} ${ry} 0 1 0 ${rx} 0 A ${rx} ${ry} 0 1 0 ${-rx} 0`;
}

export function Orbits() {
	const reduced = useReducedMotion();
	return (
		<svg
			viewBox="-180 -180 360 360"
			className="pointer-events-none absolute inset-[-28%] size-[156%] overflow-visible"
			aria-hidden
		>
			{moons.map((moon) => (
				<g key={moon.name} transform={`rotate(${moon.tilt})`}>
					<path
						d={ellipsePath(moon.rx, moon.ry)}
						fill="none"
						stroke="var(--color-hairline)"
						strokeWidth="0.35"
					/>
					<g>
						<circle r={moon.radius} fill="var(--color-dust-2)" />
						<text
							x={moon.radius + 2.5}
							y="1"
							className="fill-dust-3 font-mono"
							fontSize="3.2"
							letterSpacing="0.4"
						>
							{moon.name.toUpperCase()}
						</text>
						{reduced ? null : (
							<animateMotion
								dur={`${moon.seconds}s`}
								repeatCount="indefinite"
								path={ellipsePath(moon.rx, moon.ry)}
								begin={`-${moon.seconds * moon.start}s`}
							/>
						)}
					</g>
				</g>
			))}
		</svg>
	);
}
