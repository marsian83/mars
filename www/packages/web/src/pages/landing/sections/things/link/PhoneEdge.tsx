import { type CSSProperties, type PointerEvent, useRef, useState } from "react";
import { MarsMark } from "../../../../../brand/MarsMark";
import { cn } from "../../../../../utils/cn";
import { Stage, StageHint } from "../Chapter";

const laptop = { left: 0.06, top: 0.17, width: 0.62, height: 0.6 };
const phone = { left: 0.77, top: 0.15, width: 0.17, height: 0.64 };

type Spot = { on: "laptop" | "phone"; x: number; y: number };

function Arrow({
	className,
	style,
}: {
	className?: string;
	style?: CSSProperties;
}) {
	return (
		<svg viewBox="0 0 24 24" className={className} style={style} aria-hidden>
			<path
				d="M5.5 3.2v15.6c0 .5.6.8 1 .4l3.6-3.4 2.3 5.2c.2.4.7.6 1.1.4l1.6-.7c.4-.2.6-.7.4-1.1l-2.3-5.1 5-.4c.5 0 .7-.6.3-1L6.4 2.8c-.4-.3-.9 0-.9.4Z"
				fill="var(--color-space)"
				stroke="var(--color-dust)"
				strokeWidth="1.4"
				strokeLinejoin="round"
			/>
		</svg>
	);
}

function place(box: typeof laptop) {
	return {
		left: `${box.left * 100}%`,
		top: `${box.top * 100}%`,
		width: `${box.width * 100}%`,
		height: `${box.height * 100}%`,
	};
}

export function PhoneEdge() {
	const stageRef = useRef<HTMLDivElement>(null);
	const [spot, setSpot] = useState<Spot>({ on: "laptop", x: 0.72, y: 0.55 });
	const [crossed, setCrossed] = useState(false);

	const move = (event: PointerEvent<HTMLDivElement>) => {
		const box = stageRef.current?.getBoundingClientRect();
		if (!box) return;
		const sx = (event.clientX - box.left) / box.width;
		const sy = (event.clientY - box.top) / box.height;
		const edge = laptop.left + laptop.width;
		const clamp = (v: number) => Math.min(0.985, Math.max(0, v));
		if (sx <= edge) {
			setSpot({
				on: "laptop",
				x: clamp((sx - laptop.left) / laptop.width),
				y: clamp((sy - laptop.top) / laptop.height),
			});
			return;
		}
		const beyond = (sx - edge) / (1 - edge);
		setSpot({
			on: "phone",
			x: clamp(beyond),
			y: clamp((sy - phone.top) / phone.height),
		});
		if (!crossed) setCrossed(true);
	};

	const onPhone = spot.on === "phone";

	return (
		<Stage className="@container bg-[radial-gradient(80%_70%_at_40%_30%,var(--color-space-3),var(--color-space-2)_75%)]">
			<div
				ref={stageRef}
				onPointerMove={move}
				onPointerDown={move}
				className="absolute inset-0 cursor-none touch-none"
				role="img"
				aria-label="A laptop and a phone side by side. Moving the pointer past the laptop's right edge carries it onto the phone."
			>
				<div className="absolute" style={place(laptop)}>
					<div className="squircle absolute inset-0 overflow-hidden rounded-[1.4cqw] bg-space ring-[0.6cqw] ring-[#1a1615]">
						<div className="absolute inset-0 bg-[radial-gradient(90%_80%_at_50%_100%,var(--color-ground),var(--color-ground-deep)_45%,var(--color-space)_85%)]" />
						<div className="absolute inset-x-[2%] top-[3%] flex h-[7%] items-center gap-[1cqw] rounded-[0.8cqw] bg-glass px-[1.2cqw]">
							<MarsMark size={10} className="size-[1.4cqw]" />
							<span className="ml-auto h-[0.5cqw] w-[4cqw] rounded-full bg-dust/40" />
						</div>
						<div className="squircle absolute top-[18%] left-[8%] h-[52%] w-[46%] rounded-[0.9cqw] bg-glass ring-1 ring-dust/10" />
						<div className="squircle absolute top-[30%] left-[50%] h-[44%] w-[38%] rounded-[0.9cqw] bg-glass ring-1 ring-dust/10" />
						{onPhone ? null : (
							<Arrow
								className="absolute w-[2.6cqw] -translate-x-[22%] -translate-y-[10%]"
								style={{ left: `${spot.x * 100}%`, top: `${spot.y * 100}%` }}
							/>
						)}
					</div>
					<div className="absolute top-full left-[-7%] h-[5%] w-[114%] rounded-b-[1.2cqw] bg-[linear-gradient(#2a2321,#171211)]" />
				</div>

				<div className="absolute" style={place(phone)}>
					<div
						className={cn(
							"squircle absolute inset-0 overflow-hidden rounded-[2.2cqw] bg-space ring-[0.6cqw] ring-[#1a1615] transition-shadow duration-150",
							onPhone && "shadow-[0_0_0_0.9cqw_var(--color-sky)]",
						)}
					>
						<div className="absolute inset-0 bg-[linear-gradient(165deg,var(--color-space-3),var(--color-space)_60%)]" />
						<span className="absolute top-[2.5%] left-1/2 size-[1cqw] -translate-x-1/2 rounded-full bg-[#1a1615]" />
						<p className="absolute top-[12%] w-full text-center font-display text-[3.4cqw] font-[560] tracking-[-0.03em] text-dust tabular-nums">
							09:41
						</p>
						<div className="absolute inset-x-[10%] top-[34%] grid grid-cols-3 gap-[1.6cqw]">
							{Array.from({ length: 9 }, (_, index) => (
								<span
									// biome-ignore lint/suspicious/noArrayIndexKey: fixed decorative grid
									key={index}
									className={cn(
										"squircle aspect-square rounded-[1cqw]",
										index === 4 ? "bg-sky/80" : "bg-dust/12",
									)}
								/>
							))}
						</div>
						{onPhone ? (
							<Arrow
								className="absolute w-[2.6cqw] -translate-x-[22%] -translate-y-[10%]"
								style={{ left: `${spot.x * 100}%`, top: `${spot.y * 100}%` }}
							/>
						) : null}
					</div>
				</div>

				<p className="absolute bottom-[5%] w-full text-center font-mono text-[0.75rem] text-dust-3">
					{onPhone ? "On the phone" : "On the laptop"}
				</p>
			</div>
			{crossed ? null : (
				<StageHint>Move the pointer past the laptop's right edge</StageHint>
			)}
		</Stage>
	);
}
