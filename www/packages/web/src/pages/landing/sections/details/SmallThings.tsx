import type { ReactNode } from "react";
import { Container, Heading, Kicker, Lede } from "../../../../ui/Section";
import { useBrowserValue } from "../../../../utils/useBrowserValue";
import {
	CameraDrawing,
	CupDrawing,
	GameDrawing,
	NightDrawing,
	PlanDrawing,
	PointerDrawing,
	RenameDrawing,
	SleepDrawing,
	useBatteryLevel,
} from "./drawings";

function Detail({
	label,
	text,
	aside,
	drawing,
}: {
	label: string;
	text: string;
	aside?: string;
	drawing: ReactNode;
}) {
	return (
		<li className="group flex flex-col gap-4">
			<div className="squircle aspect-[4/3] overflow-hidden rounded-card bg-space-2 ring-1 ring-hairline ring-inset">
				{drawing}
			</div>
			<p className="px-1 text-[0.9375rem] leading-6 text-pretty text-dust-2">
				<span className="font-medium text-dust">{label}</span> {text}
				{aside ? (
					<span className="mt-1.5 block font-mono text-[0.75rem] text-sky">
						{aside}
					</span>
				) : null}
			</p>
		</li>
	);
}

function timeZone() {
	return Intl.DateTimeFormat().resolvedOptions().timeZone || "Your time zone";
}

export function SmallThings() {
	const battery = useBatteryLevel();
	const zone = useBrowserValue(timeZone, "Your time zone");
	const percent = battery === null ? null : Math.round(battery * 100);

	return (
		<section
			id="details"
			className="scroll-mt-8 border-t border-hairline py-24 sm:py-32"
		>
			<Container>
				<div className="flex flex-col gap-6 pb-14 sm:pb-20">
					<Kicker>Small things</Kicker>
					<Heading className="max-w-[18ch]">
						Nobody would ask for these.
					</Heading>
					<Lede>They're done anyway. A few of many.</Lede>
				</div>
				<ul className="grid gap-x-6 gap-y-12 sm:grid-cols-2 lg:grid-cols-4">
					<Detail
						label="Lost pointer."
						text="Shake it and it grows until you find it, drawn sharp at every size."
						aside="Shake your mouse. This page does it too."
						drawing={<PointerDrawing />}
					/>
					<Detail
						label="Stay Awake."
						text="Keep the laptop from sleeping and the battery icon turns into a cup, filled to your charge, with steam."
						aside={
							percent === null
								? undefined
								: `This one is filled to yours: ${percent}%.`
						}
						drawing={<CupDrawing level={battery ?? 0.7} />}
					/>
					<Detail
						label="Couldn't sleep."
						text="When the laptop won't sleep, a notice names whatever kept it awake. It never guesses."
						drawing={<SleepDrawing />}
					/>
					<Detail
						label="Camera key."
						text="Switch the camera off mid-call and the other side sees black, not your frozen face. The call carries on."
						drawing={<CameraDrawing />}
					/>
					<Detail
						label="The plan."
						text="Before the Store asks for your password, it shows the packages, the download, the space left and whether you'll need a restart."
						drawing={<PlanDrawing />}
					/>
					<Detail
						label="Night light."
						text="Sunset comes from your time zone, so it never asks where you are. It knows about polar nights."
						drawing={<NightDrawing zone={zone} />}
					/>
					<Detail
						label="Rename many."
						text="The preview is exactly what will run, and one Ctrl+Z undoes the whole batch."
						drawing={<RenameDrawing />}
					/>
					<Detail
						label="Games."
						text="While you play, notifications wait and key sounds stop. They're all there when you're done."
						drawing={<GameDrawing />}
					/>
				</ul>
			</Container>
		</section>
	);
}
