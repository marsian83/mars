import { MarsMark } from "../brand/MarsMark";
import { release } from "../lib/release";
import { actionVariants } from "../ui/action";
import { Icon } from "../ui/Icon";
import { cn } from "../utils/cn";

const links = [
	{ label: "Features", href: "#features" },
	{ label: "Details", href: "#details" },
	{ label: "Schemes", href: "#schemes" },
	{ label: "Everything", href: "#everything" },
	{ label: "Facts", href: "#facts" },
];

export function SiteHeader({
	tone = "night",
	className,
}: {
	tone?: "night" | "day";
	className?: string;
}) {
	const day = tone === "day";
	return (
		<header className={cn("absolute inset-x-0 top-0 z-30", className)}>
			<div className="mx-auto flex h-18 w-full max-w-[90rem] items-center gap-8 px-5 sm:px-10">
				<a href="/" className="flex items-center gap-2.5">
					<MarsMark size={28} />
					<span
						className={cn(
							"font-display text-[1.375rem] font-semibold tracking-[-0.03em]",
							day ? "text-space" : "text-dust",
						)}
					>
						Mars
					</span>
				</a>
				<nav className="hidden flex-1 items-center gap-7 md:flex">
					{links.map((link) => (
						<a
							key={link.label}
							href={link.href}
							className={cn(
								"text-[0.9375rem] transition-colors",
								day
									? "text-space/70 hover:text-space"
									: "text-dust-2 hover:text-dust",
							)}
						>
							{link.label}
						</a>
					))}
				</nav>
				<div className="ml-auto flex items-center gap-3">
					<a
						href={release.repoUrl}
						className={cn(
							"hidden items-center gap-1.5 text-[0.9375rem] sm:flex",
							day
								? "text-space/70 hover:text-space"
								: "text-dust-2 hover:text-dust",
						)}
					>
						<Icon name="github" size={18} />
						GitHub
					</a>
					<a
						href={release.iso?.url ?? release.tryUrl}
						className={actionVariants({
							tone: day ? "dust" : "sky",
							size: "sm",
						})}
					>
						{release.iso ? "Download" : "Try it"}
					</a>
				</div>
			</div>
		</header>
	);
}
