import { SiteHeader } from "../../../../components/SiteHeader";
import { HeroActions } from "../../../landing/hero/HeroActions";
import type { AudienceId } from "../../../landing/hero/headline/audiences";
import { Headline } from "../../../landing/hero/headline/Headline";
import { ReleaseChip } from "../../../landing/hero/ReleaseChip";
import { SurveyPlate } from "./SurveyPlate";

export function SurveyHero({ only }: { only?: AudienceId }) {
	return (
		<section className="tone-night relative isolate min-h-dvh overflow-hidden bg-space">
			<div
				aria-hidden
				className="grain pointer-events-none absolute inset-0 -z-10 opacity-[0.045]"
			/>
			<div
				aria-hidden
				className="pointer-events-none absolute -right-[20%] -bottom-[40%] -z-10 size-[70rem] rounded-full bg-[radial-gradient(closest-side,rgb(244_122_77/0.12),transparent)]"
			/>
			<SiteHeader />
			<div className="mx-auto grid min-h-dvh w-full max-w-[90rem] items-center gap-12 px-5 pt-28 pb-14 sm:px-10 lg:grid-cols-[minmax(0,1.08fr)_minmax(0,1fr)]">
				<div className="flex flex-col items-start">
					<ReleaseChip />
					<Headline only={only} className="mt-7" />
					<p className="mt-8 max-w-[34rem] text-lg leading-8 text-dust-2">
						Mars is Arch and Hyprland, finished: its own shell, Store and apps,
						windows you can throw, and dictation that never leaves your machine.
					</p>
					<HeroActions className="mt-9" />
				</div>
				<SurveyPlate />
			</div>
		</section>
	);
}
