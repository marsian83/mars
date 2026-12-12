import type { ReactNode } from "react";
import { cn } from "../../../../../utils/cn";

type Place = { left: string; top: string; width: string; height: string };

type WorkspaceData = {
	id: string;
	windows: { place: Place; content: ReactNode }[];
};

function Window({ place, children }: { place: Place; children: ReactNode }) {
	return (
		<div
			className="squircle absolute overflow-hidden rounded-window bg-glass shadow-[0_1.5cqw_4cqw_rgb(0_0_0/0.45)] ring-1 ring-dust/12 backdrop-blur-xl ring-inset"
			style={place}
		>
			{children}
		</div>
	);
}

function Terminal() {
	const lines: { prompt?: boolean; text: string; tone?: string }[] = [
		{ prompt: true, text: "pacman -Qu | wc -l" },
		{ text: "0" },
		{ prompt: true, text: "uptime -p" },
		{ text: "up 6 days, 2 hours", tone: "text-dust-3" },
		{ prompt: true, text: "" },
	];
	return (
		<div className="flex flex-col gap-[0.6cqw] p-[1.6cqw] font-mono text-[1.25cqw] leading-[1.5] text-dust-2">
			{lines.map((line, index) => (
				<p
					// biome-ignore lint/suspicious/noArrayIndexKey: fixed lines that never reorder
					key={index}
					className={cn("truncate", line.tone)}
				>
					{line.prompt ? <span className="text-sky">~ $ </span> : null}
					{line.text}
					{line.prompt && !line.text ? (
						<span className="ml-[0.2cqw] inline-block h-[1.3cqw] w-[0.7cqw] translate-y-[0.2cqw] bg-dust-2" />
					) : null}
				</p>
			))}
		</div>
	);
}

function Files() {
	const names = [
		"Documents",
		"Music",
		"Pictures",
		"Projects",
		"Videos",
		"notes.md",
	];
	return (
		<div className="flex h-full flex-col">
			<div className="flex items-center gap-[1cqw] border-b border-dust/8 px-[1.6cqw] py-[1cqw] text-[1.1cqw] text-dust-3">
				<span className="text-dust">Home</span>
				<span>›</span>
			</div>
			<div className="grid flex-1 grid-cols-3 content-start gap-[1.4cqw] p-[1.6cqw]">
				{names.map((name) => (
					<div key={name} className="flex flex-col items-center gap-[0.6cqw]">
						<span
							className={cn(
								"squircle aspect-[5/4] w-[70%] rounded-[0.8cqw]",
								name.includes(".") ? "bg-dust/15" : "bg-sky/70",
							)}
						/>
						<span className="max-w-full truncate text-[1cqw] text-dust-2">
							{name}
						</span>
					</div>
				))}
			</div>
		</div>
	);
}

function Editor() {
	const code: { indent: number; parts: [string, string][] }[] = [
		{
			indent: 0,
			parts: [
				["text-sky", "fn "],
				["text-dust", "settle"],
				["text-dust-3", "(page: f32) {"],
			],
		},
		{
			indent: 1,
			parts: [
				["text-sky", "let "],
				["text-dust", "speed"],
				["text-dust-3", " = finger.speed();"],
			],
		},
		{
			indent: 1,
			parts: [
				["text-sky", "spring"],
				["text-dust-3", ".to(page).seed(speed);"],
			],
		},
		{ indent: 0, parts: [["text-dust-3", "}"]] },
		{ indent: 0, parts: [] },
		{ indent: 0, parts: [["text-dust-3", "// near moves, far rests"]] },
		{
			indent: 0,
			parts: [
				["text-sky", "fn "],
				["text-dust", "depth"],
				["text-dust-3", "(shift: f32) -> f32 {"],
			],
		},
		{
			indent: 1,
			parts: [
				["text-dust-3", "shift * (near - "],
				["text-sky-light", "0.5"],
				["text-dust-3", ")"],
			],
		},
		{ indent: 0, parts: [["text-dust-3", "}"]] },
	];
	return (
		<div className="flex h-full">
			<div className="w-[18%] border-r border-dust/8 p-[1.4cqw] text-[1cqw] leading-[1.9] text-dust-3">
				<p className="text-dust">src</p>
				<p className="pl-[1cqw]">swipe.rs</p>
				<p className="rounded-[0.4cqw] bg-dust/8 pl-[1cqw] text-dust">
					depth.rs
				</p>
				<p className="pl-[1cqw]">bar.rs</p>
			</div>
			<div className="flex-1 p-[1.6cqw] font-mono text-[1.15cqw] leading-[1.75]">
				{code.map((line, index) => (
					<p
						// biome-ignore lint/suspicious/noArrayIndexKey: fixed lines that never reorder
						key={index}
						className="truncate"
						style={{ paddingLeft: `${line.indent * 2}cqw` }}
					>
						<span className="mr-[1.6cqw] inline-block w-[1.6cqw] text-right text-dust-3/50">
							{index + 1}
						</span>
						{line.parts.map(([tone, text]) => (
							<span key={text} className={tone}>
								{text}
							</span>
						))}
					</p>
				))}
			</div>
		</div>
	);
}

function Player() {
	return (
		<div className="flex h-full items-center gap-[1.6cqw] p-[1.6cqw]">
			<div className="squircle aspect-square h-full rounded-[1cqw] bg-[linear-gradient(150deg,var(--color-sky-light),var(--color-sky)_45%,var(--color-ground-deep))]" />
			<div className="flex min-w-0 flex-1 flex-col gap-[0.8cqw]">
				<p className="truncate text-[1.3cqw] font-medium text-dust">
					Long Way Down
				</p>
				<p className="truncate text-[1.05cqw] text-dust-3">The Tharsis Four</p>
				<div className="mt-[0.6cqw] h-[0.4cqw] rounded-full bg-dust/15">
					<div className="h-full w-[38%] rounded-full bg-sky" />
				</div>
			</div>
		</div>
	);
}

export const workspaces: WorkspaceData[] = [
	{
		id: "one",
		windows: [
			{
				place: { left: "4%", top: "6%", width: "47%", height: "50%" },
				content: <Terminal />,
			},
			{
				place: { left: "55%", top: "12%", width: "40%", height: "64%" },
				content: <Files />,
			},
		],
	},
	{
		id: "two",
		windows: [
			{
				place: { left: "8%", top: "6%", width: "84%", height: "74%" },
				content: <Editor />,
			},
		],
	},
	{
		id: "three",
		windows: [
			{
				place: { left: "54%", top: "58%", width: "40%", height: "22%" },
				content: <Player />,
			},
		],
	},
	{ id: "four", windows: [] },
];

export function Workspace({ workspace }: { workspace: WorkspaceData }) {
	return (
		<div
			className="relative h-full"
			style={{ width: `${100 / workspaces.length}%` }}
		>
			{workspace.windows.map((item) => (
				<Window key={`${workspace.id}-${item.place.left}`} place={item.place}>
					{item.content}
				</Window>
			))}
		</div>
	);
}
