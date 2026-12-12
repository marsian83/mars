import reliefUrl from "../../../assets/images/relief.webp";
import depthUrl from "../../../assets/images/relief-depth.webp";
import { SiteHeader } from "../../../components/SiteHeader";
import { rampOf, useScheme } from "../../../lib/palette";
import { DitheredImage } from "./dither/DitheredImage";
import { HeroActions } from "./HeroActions";
import type { AudienceId } from "./headline/audiences";
import { Headline } from "./headline/Headline";
import { ReleaseChip } from "./ReleaseChip";

export function Hero({ only }: { only?: AudienceId }) {
	const ramp = rampOf(useScheme());
	return (
		<section className="tone-night relative isolate flex min-h-svh flex-col overflow-hidden bg-space">
			<DitheredImage
				src={reliefUrl}
				depthSrc={depthUrl}
				focus={[0.42, 0.44]}
				ramp={ramp}
				className="absolute inset-0 -z-10 size-full will-change-transform"
			/>
			<SiteHeader />
			<div className="mx-auto flex w-full max-w-[90rem] flex-1 flex-col items-center justify-center px-5 pt-28 pb-20 text-center sm:px-10">
				<ReleaseChip />
				<Headline
					only={only}
					size="text-[clamp(1.875rem,min(4.4vw,7dvh),4rem)]"
					wordSize="text-[clamp(3.25rem,min(12.5vw,19dvh),10.5rem)]"
					className="mt-8 w-full"
				/>
				<p className="mt-7 max-w-[34rem] text-[1.0625rem] leading-7 text-balance text-dust-2">
					<span className="block">Everything already works.</span>
					<span className="block">Everything can still be changed.</span>
				</p>
				<HeroActions align="center" className="mt-9" />
			</div>
			<p className="pointer-events-none absolute right-5 bottom-6 hidden font-mono text-[0.6875rem] tracking-[0.04em] text-dust-3/70 sm:right-10 md:block">
				Olympus Mons · 18.65° N 226.20° E
			</p>
		</section>
	);
}
