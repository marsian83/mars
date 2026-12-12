import { release } from "../../../lib/release";
import { Icon } from "../../../ui/Icon";
import { cn } from "../../../utils/cn";

export function ReleaseChip({
	tone = "night",
	className,
}: {
	tone?: "night" | "day";
	className?: string;
}) {
	const day = tone === "day";
	return (
		<a
			href="#download"
			className={cn(
				"squircle group inline-flex items-center gap-2.5 rounded-full py-1.5 pr-3 pl-1.5 font-mono text-[0.8125rem] ring-1 transition-colors ring-inset",
				day
					? "bg-space/10 text-space ring-space/15 hover:bg-space/15"
					: "bg-dust/[0.04] text-dust-2 ring-hairline hover:bg-dust/[0.08] hover:text-dust",
				className,
			)}
		>
			<span
				className={cn(
					"rounded-full px-2 py-0.5 text-[0.6875rem] font-semibold tracking-[0.12em] uppercase",
					day ? "bg-space text-sky" : "bg-sky text-space",
				)}
			>
				New
			</span>
			Mars {release.version} is here
			<Icon
				name="arrowRight"
				size={15}
				className="transition-transform group-hover:translate-x-0.5"
			/>
		</a>
	);
}
