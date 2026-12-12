import { release } from "../../../lib/release";
import { actionVariants } from "../../../ui/action";
import { Icon } from "../../../ui/Icon";
import { cn } from "../../../utils/cn";

export function HeroActions({
	tone = "night",
	align = "start",
	className,
}: {
	tone?: "night" | "day";
	align?: "start" | "center";
	className?: string;
}) {
	const day = tone === "day";
	const ghost = cn(
		actionVariants({ tone: "ghost" }),
		day && "bg-space/10 text-space ring-space/20 hover:bg-space/20",
	);
	const main = actionVariants({ tone: day ? "dust" : "sky" });
	const { iso } = release;
	return (
		<div
			className={cn(
				"flex flex-col gap-4",
				align === "center" ? "items-center text-center" : "items-start",
				className,
			)}
		>
			<div
				className={cn(
					"flex flex-wrap items-center gap-3",
					align === "center" && "justify-center",
				)}
			>
				{iso ? (
					<a href={iso.url} className={main}>
						<Icon name="download" size={19} />
						Download ISO
					</a>
				) : null}
				<a href={release.tryUrl} className={iso ? ghost : main}>
					<Icon name="browser" size={18} />
					Try it in your browser
				</a>
				{iso ? null : (
					<a href={release.repoUrl} className={ghost}>
						<Icon name="github" size={18} />
						Get the source
					</a>
				)}
			</div>
			<p
				className={cn(
					"font-mono text-[0.8125rem] tracking-[-0.01em] text-balance",
					day ? "text-space/75" : "text-dust-3",
				)}
			>
				Free and open source · {release.requirements}
				{iso ? (
					<>
						{` · ${iso.size} · `}
						<a href={iso.sha256Url} className="underline underline-offset-2">
							SHA-256
						</a>
					</>
				) : null}
			</p>
		</div>
	);
}
