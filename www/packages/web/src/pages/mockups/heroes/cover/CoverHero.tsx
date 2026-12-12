import { markPaths } from "../../../../brand/MarsMark";
import { SiteHeader } from "../../../../components/SiteHeader";
import { HeroActions } from "../../../landing/hero/HeroActions";
import type { AudienceId } from "../../../landing/hero/headline/audiences";
import { Headline } from "../../../landing/hero/headline/Headline";
import { ReleaseChip } from "../../../landing/hero/ReleaseChip";
import { Orbits } from "./Orbits";

const facts = [
	"Arch Linux base",
	"Hyprland 0.57",
	"Rust + QML shell",
	"10 compositor plugins",
	"16 themes",
	"GPL-3.0",
];

export function CoverHero({ only }: { only?: AudienceId }) {
	return (
		<section className="relative isolate min-h-dvh overflow-hidden bg-space">
			<div
				aria-hidden
				className="absolute inset-0 -z-20 opacity-60 [background-image:radial-gradient(1px_1px_at_12%_22%,#fff8_50%,transparent),radial-gradient(1px_1px_at_82%_14%,#fff6_50%,transparent),radial-gradient(1.4px_1.4px_at_68%_78%,#fff5_50%,transparent),radial-gradient(1px_1px_at_24%_64%,#fff4_50%,transparent),radial-gradient(1px_1px_at_90%_52%,#fff6_50%,transparent),radial-gradient(1.2px_1.2px_at_6%_88%,#fff5_50%,transparent),radial-gradient(1px_1px_at_44%_8%,#fff5_50%,transparent)]"
			/>
			<div
				aria-hidden
				className="grain pointer-events-none absolute inset-0 -z-10 opacity-[0.045]"
			/>
			<SiteHeader />
			<div className="@container absolute top-[max(5.5rem,9dvh)] left-1/2 aspect-square w-[min(94dvh,96vw)] -translate-x-1/2">
				<Orbits />
				<svg
					viewBox="14 14 228 228"
					className="absolute inset-0 size-full"
					aria-hidden
				>
					<path fill="var(--color-sky)" d={markPaths.sky} />
					<path fill="var(--color-ground)" d={markPaths.ground} />
				</svg>
				<div
					aria-hidden
					className="grain absolute inset-0 rounded-full opacity-[0.09] mix-blend-overlay"
				/>
				<div className="tone-day absolute inset-x-[12%] top-[13%] flex flex-col items-center text-center text-space">
					<ReleaseChip tone="day" className="scale-90 max-sm:hidden" />
					<Headline
						only={only}
						className="mt-[3.2cqw]"
						size="text-[length:7.6cqw]"
					/>
				</div>
				<div className="absolute inset-x-[16%] top-[61%] flex flex-col items-center">
					<HeroActions
						align="center"
						tone="night"
						className="[&_p]:text-dust/80"
					/>
				</div>
				<ul className="absolute inset-x-[22%] top-[80%] flex flex-wrap justify-center gap-x-[2.2cqw] gap-y-1 font-mono text-[length:max(0.6875rem,1.35cqw)] tracking-[0.12em] text-dust/75 uppercase">
					{facts.map((fact) => (
						<li key={fact}>{fact}</li>
					))}
				</ul>
			</div>
		</section>
	);
}
