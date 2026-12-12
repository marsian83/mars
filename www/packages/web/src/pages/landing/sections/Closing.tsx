import reliefUrl from "../../../assets/images/relief.webp";
import depthUrl from "../../../assets/images/relief-depth.webp";
import { MarsMark } from "../../../brand/MarsMark";
import { rampOf, useScheme } from "../../../lib/palette";
import { release } from "../../../lib/release";
import { Container } from "../../../ui/Section";
import { DitheredImage } from "../hero/dither/DitheredImage";
import { HeroActions } from "../hero/HeroActions";

export function Closing() {
	const ramp = rampOf(useScheme());
	return (
		<section
			id="download"
			className="tone-night relative isolate flex min-h-[85svh] flex-col justify-center overflow-hidden border-t border-hairline py-28"
		>
			<DitheredImage
				src={reliefUrl}
				depthSrc={depthUrl}
				focus={[0.42, 0.44]}
				ramp={ramp}
				still
				className="absolute inset-0 -z-10 size-full"
			/>
			<Container className="flex flex-col items-center text-center">
				<MarsMark size={72} />
				<h2 className="mt-10 max-w-[14ch] font-display text-[clamp(2.75rem,7vw,6rem)] leading-[0.98] font-[640] tracking-[-0.04em] text-balance text-dust">
					Mars is open.
				</h2>
				<p className="mt-6 max-w-[32rem] text-[1.0625rem] leading-7 text-balance text-dust-2">
					This is {release.version}: the first one for everybody. If something
					breaks,{" "}
					<a
						href={release.issuesUrl}
						className="text-dust underline decoration-dust-3 underline-offset-4 hover:decoration-sky"
					>
						tell us
					</a>
					.
				</p>
				<HeroActions align="center" className="mt-10" />
			</Container>
		</section>
	);
}
