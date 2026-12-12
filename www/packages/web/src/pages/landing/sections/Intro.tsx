import { Container, Kicker } from "../../../ui/Section";

export function Intro() {
	return (
		<section className="border-t border-hairline py-28 sm:py-40">
			<Container>
				<Kicker>Arch and Hyprland, finished</Kicker>
				<p className="mt-8 max-w-[30ch] font-display text-[clamp(1.875rem,3.9vw,3.625rem)] leading-[1.12] font-[560] tracking-[-0.028em] text-pretty text-dust-3">
					<span className="text-dust">
						Mars is Arch Linux with the desktop already made.
					</span>{" "}
					The bar, the launcher, Settings, the Store, your messages and your
					phone were built to work as one thing, so there is nothing to set up.{" "}
					<span className="text-dust">And none of it is locked.</span>
				</p>
			</Container>
		</section>
	);
}
