import { intro } from "../../../lib/about";
import { Container, Kicker } from "../../../ui/Section";

export function Intro() {
	return (
		<section className="border-t border-hairline py-28 sm:py-40">
			<Container>
				<Kicker>Arch and Hyprland, finished</Kicker>
				<p className="mt-8 max-w-[30ch] font-display text-[clamp(1.875rem,3.9vw,3.625rem)] leading-[1.12] font-[560] tracking-[-0.028em] text-pretty text-dust-3">
					<span className="text-dust">{intro.what}</span> {intro.how}{" "}
					<span className="text-dust">{intro.open}</span>
				</p>
			</Container>
		</section>
	);
}
