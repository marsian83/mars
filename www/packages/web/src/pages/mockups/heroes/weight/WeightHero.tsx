import { SiteHeader } from "../../../../components/SiteHeader";
import { HeroActions } from "../../../landing/hero/HeroActions";
import type { AudienceId } from "../../../landing/hero/headline/audiences";
import { Headline } from "../../../landing/hero/headline/Headline";
import { ReleaseChip } from "../../../landing/hero/ReleaseChip";
import { MarsScreen } from "./MarsScreen";

export function WeightHero({ only }: { only?: AudienceId }) {
	return (
		<section className="tone-night relative isolate min-h-dvh overflow-hidden bg-space">
			<div
				aria-hidden
				className="grain pointer-events-none absolute inset-0 -z-10 opacity-[0.045]"
			/>
			<SiteHeader />
			<div className="mx-auto grid min-h-dvh w-full max-w-[90rem] items-center gap-12 px-5 pt-28 pb-14 sm:px-10 lg:grid-cols-[minmax(0,0.9fr)_minmax(0,1.1fr)]">
				<div className="flex flex-col items-start">
					<ReleaseChip />
					<Headline
						only={only}
						className="mt-7"
						size="text-[clamp(3rem,min(5.4vw,10dvh),5.75rem)]"
					/>
					<p className="mt-8 max-w-[32rem] text-lg leading-8 text-dust-2">
						Every window has weight. Throw one and it glides on a spring and
						settles where your hand sent it. Arch and Hyprland underneath, its
						own shell and apps on top.
					</p>
					<HeroActions className="mt-9" />
				</div>
				<MarsScreen />
			</div>
		</section>
	);
}
