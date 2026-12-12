import { PromptChevron } from "../../../../../ui/PromptChevron";

const logo = [
	["     ", "////////", ""],
	["  ", "//////////////", ""],
	[" ", "////////////////", ""],
	["", "//////      //////", ""],
	["", "////   ", "////", "   ////"],
	["", "//   ", "////////", "   //"],
	["   ", "", "////6767////"],
	["  ", "", "/////7676/////"],
	["     ", "", "////////"],
];

const facts = [
	["OS", "Mars 1.0 x86_64"],
	["Kernel", "linux 6.18-zen"],
	["WM", "Hyprland 0.57"],
	["Shell", "zsh 5.9"],
	["Theme", "Nord · Bibata Modern"],
	["Packages", "1204 (pacman)"],
];

export function TerminalApp() {
	return (
		<div className="w-[23rem] px-4 pt-3.5 pb-4 font-mono text-[0.75rem] leading-[1.45] text-dust-2">
			<p>
				<span className="text-sky">~</span>{" "}
				<PromptChevron className="h-[0.8em] text-dust-3" />{" "}
				<span className="text-dust">fastfetch</span>
			</p>
			<div className="mt-2.5 flex gap-4">
				<pre className="leading-[1.2] font-semibold">
					{logo.map(([lead, sky, ground, tail]) => (
						<span key={[lead, sky, ground, tail].join("|")} className="block">
							{lead}
							<span className="text-sky">{sky}</span>
							<span className="text-ground">{ground}</span>
							<span className="text-sky">{tail}</span>
						</span>
					))}
				</pre>
				<dl className="min-w-0">
					<dt className="text-dust">
						<span className="text-sky">you</span>@mars
					</dt>
					<dd className="mb-0.5 text-dust-3">───────────</dd>
					{facts.map(([label, value]) => (
						<div key={label} className="flex gap-2 whitespace-nowrap">
							<dt className="text-sky">{label}</dt>
							<dd className="truncate">{value}</dd>
						</div>
					))}
				</dl>
			</div>
		</div>
	);
}
