import { useEffect, useState } from "react";
import { cn } from "../../../../utils/cn";

type BatteryManager = { level: number };
type WithBattery = Navigator & { getBattery?: () => Promise<BatteryManager> };

export function useBatteryLevel() {
	const [level, setLevel] = useState<number | null>(null);
	useEffect(() => {
		const nav: WithBattery = navigator;
		nav
			.getBattery?.()
			.then((battery) => setLevel(battery.level))
			.catch(() => {});
	}, []);
	return level;
}

const arrowPath =
	"M5.5 3.2v15.6c0 .5.6.8 1 .4l3.6-3.4 2.3 5.2c.2.4.7.6 1.1.4l1.6-.7c.4-.2.6-.7.4-1.1l-2.3-5.1 5-.4c.5 0 .7-.6.3-1L6.4 2.8c-.4-.3-.9 0-.9.4Z";

export function PointerDrawing() {
	return (
		<div className="flex h-full items-end justify-center gap-6 pb-[14%]">
			<svg viewBox="0 0 24 24" className="w-6" aria-hidden>
				<path
					d={arrowPath}
					fill="var(--color-space)"
					stroke="var(--color-dust)"
					strokeWidth="1.4"
					strokeLinejoin="round"
				/>
			</svg>
			<svg viewBox="0 0 24 24" className="w-20" aria-hidden>
				<path
					d={arrowPath}
					fill="var(--color-space)"
					stroke="var(--color-dust)"
					strokeWidth="0.7"
					strokeLinejoin="round"
				/>
			</svg>
		</div>
	);
}

export function CupDrawing({ level }: { level: number }) {
	const top = 30;
	const bottom = 82;
	const fillTop = bottom - (bottom - top) * level;
	return (
		<div className="flex h-full items-center justify-center">
			<svg
				viewBox="0 0 120 100"
				className="w-32 overflow-visible [&_.steam]:[animation-play-state:paused] group-hover:[&_.steam]:[animation-play-state:running]"
				aria-hidden
			>
				<defs>
					<clipPath id="cup-inside">
						<path d="M30 30h52v38a14 14 0 0 1-14 14H44a14 14 0 0 1-14-14Z" />
					</clipPath>
				</defs>
				{[46, 58, 70].map((x, index) => (
					<path
						key={x}
						className="steam animate-steam"
						style={{ animationDelay: `${index * 0.4}s` }}
						d={`M${x} 22c-4-5 4-8 0-14`}
						fill="none"
						stroke="var(--color-dust-3)"
						strokeWidth="2.4"
						strokeLinecap="round"
					/>
				))}
				<rect
					x="30"
					y={fillTop}
					width="52"
					height={bottom - fillTop}
					fill="var(--color-sky)"
					clipPath="url(#cup-inside)"
				/>
				<path
					d="M30 30h52v38a14 14 0 0 1-14 14H44a14 14 0 0 1-14-14Z"
					fill="none"
					stroke="var(--color-dust)"
					strokeWidth="3"
				/>
				<path
					d="M82 40h6a9 9 0 0 1 0 18h-6"
					fill="none"
					stroke="var(--color-dust)"
					strokeWidth="3"
				/>
			</svg>
		</div>
	);
}

function Note({
	title,
	body,
	app,
	className,
}: {
	title: string;
	body: string;
	app: string;
	className?: string;
}) {
	return (
		<div
			className={cn(
				"squircle w-full max-w-[17rem] rounded-[14px] bg-glass p-3 shadow-[0_12px_30px_rgb(0_0_0/0.35)] ring-1 ring-dust/12 ring-inset",
				className,
			)}
		>
			<p className="flex items-center gap-1.5 text-[0.6875rem] text-dust-3">
				<span className="size-3 rounded-[4px] bg-sky/80" />
				{app} · now
			</p>
			<p className="mt-1.5 text-[0.875rem] font-medium text-dust">{title}</p>
			<p className="text-[0.8125rem] leading-5 text-dust-2">{body}</p>
		</div>
	);
}

export function SleepDrawing() {
	return (
		<div className="flex h-full items-center justify-center px-5">
			<Note
				app="Power"
				title="Couldn't sleep"
				body="rclone and Web Content wouldn't pause for sleep"
			/>
		</div>
	);
}

export function CameraDrawing() {
	return (
		<div className="grid h-full grid-cols-2 gap-2 p-5">
			<div className="squircle relative overflow-hidden rounded-[12px] bg-[linear-gradient(160deg,var(--color-space-3),var(--color-ground-deep))]">
				<div className="absolute bottom-0 left-1/2 h-[46%] w-[62%] -translate-x-1/2 rounded-t-full bg-dust/25" />
				<div className="absolute top-[24%] left-1/2 size-[30%] -translate-x-1/2 rounded-full bg-dust/30" />
				<p className="absolute bottom-1.5 left-2 text-[0.625rem] text-dust/80">
					Sam
				</p>
			</div>
			<div className="squircle relative overflow-hidden rounded-[12px] bg-black ring-1 ring-sky ring-inset">
				<p className="absolute bottom-1.5 left-2 text-[0.625rem] text-dust/80">
					You
				</p>
				<p className="absolute inset-0 flex items-center justify-center font-mono text-[0.625rem] tracking-[0.06em] text-dust-3 uppercase">
					Camera off
				</p>
			</div>
		</div>
	);
}

export function PlanDrawing() {
	const rows: [string, string][] = [
		["Packages", "3"],
		["Download", "142 MB"],
		["Space left after", "41 GB"],
		["Restart", "Not needed"],
	];
	return (
		<div className="flex h-full items-center justify-center px-5">
			<div className="squircle w-full max-w-[17rem] rounded-[14px] bg-glass p-3 ring-1 ring-dust/12 ring-inset">
				<p className="text-[0.875rem] font-medium text-dust">Install Krita</p>
				<dl className="mt-2 flex flex-col gap-1 text-[0.75rem]">
					{rows.map(([name, value]) => (
						<div key={name} className="flex justify-between gap-3">
							<dt className="text-dust-3">{name}</dt>
							<dd className="text-dust-2 tabular-nums">{value}</dd>
						</div>
					))}
				</dl>
				<span className="squircle mt-3 flex h-7 items-center justify-center rounded-[8px] bg-sky text-[0.75rem] font-medium text-space">
					Install…
				</span>
			</div>
		</div>
	);
}

export function NightDrawing({ zone }: { zone: string }) {
	return (
		<div className="relative h-full overflow-hidden">
			<div className="absolute inset-0 bg-[linear-gradient(var(--color-space-2)_10%,var(--color-ground-deep)_70%,var(--color-ground))]" />
			<div className="absolute top-[58%] left-1/2 size-16 -translate-x-1/2 rounded-full bg-sky-light/90 blur-[1px]" />
			<div className="absolute inset-x-0 top-[70%] bottom-0 bg-space-2" />
			<p className="absolute inset-x-0 bottom-[10%] text-center font-mono text-[0.75rem] text-dust-2">
				{zone}
			</p>
		</div>
	);
}

export function RenameDrawing() {
	const files: [string, string][] = [
		["IMG_2041.jpg", "Lisbon 01.jpg"],
		["IMG_2042.jpg", "Lisbon 02.jpg"],
		["IMG_2047.jpg", "Lisbon 03.jpg"],
	];
	return (
		<div className="flex h-full flex-col justify-center gap-1.5 px-5 font-mono text-[0.6875rem]">
			{files.map(([from, to]) => (
				<p key={from} className="flex items-center gap-2 truncate">
					<span className="text-dust-3 line-through decoration-dust-3/50">
						{from}
					</span>
					<span className="text-sky">→</span>
					<span className="text-dust">{to}</span>
				</p>
			))}
			<p className="mt-2 text-dust-3">…211 more · Ctrl+Z undoes all</p>
		</div>
	);
}

export function GameDrawing() {
	return (
		<div className="relative flex h-full items-center justify-center">
			<svg viewBox="0 0 64 40" className="w-24" aria-hidden>
				<path
					d="M18 6h28a14 14 0 0 1 14 14v2a12 12 0 0 1-21 8l-3-3h-8l-3 3A12 12 0 0 1 4 22v-2A14 14 0 0 1 18 6Z"
					fill="none"
					stroke="var(--color-dust)"
					strokeWidth="2.4"
				/>
				<path
					d="M17 14v10M12 19h10"
					stroke="var(--color-dust)"
					strokeWidth="2.4"
					strokeLinecap="round"
				/>
				<circle cx="45" cy="16" r="2.4" fill="var(--color-sky)" />
				<circle cx="50" cy="22" r="2.4" fill="var(--color-dust)" />
			</svg>
			<span className="absolute top-[18%] right-[18%] rounded-full bg-space-3 px-2 py-0.5 font-mono text-[0.6875rem] text-dust-2 ring-1 ring-hairline ring-inset">
				3 waiting
			</span>
		</div>
	);
}
