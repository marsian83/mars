import overviewUrl from "../../../assets/images/screens/overview.webp";
import storeUrl from "../../../assets/images/screens/store.webp";
import { Container, Heading, Kicker } from "../../../ui/Section";

export function FirstLook() {
	return (
		<section className="relative overflow-hidden pt-20 pb-10 sm:pt-28 sm:pb-16">
			<div
				aria-hidden
				className="pointer-events-none absolute inset-x-0 -top-32 -z-10 mx-auto h-[34rem] w-full max-w-[64rem] rounded-[50%] bg-sky/12 blur-[130px]"
			/>
			<Container>
				<div className="flex max-w-[48rem] flex-col gap-6 pb-10 sm:pb-14">
					<Kicker>The real screen</Kicker>
					<Heading className="max-w-[18ch]">
						This is what it looks like.
					</Heading>
				</div>

				<figure className="relative">
					<div className="relative mx-auto max-w-[80rem]">
						<img
							src={overviewUrl}
							alt=""
							aria-hidden
							width={1280}
							height={800}
							loading="lazy"
							decoding="async"
							className="squircle absolute -top-6 right-2 -z-10 hidden w-[58%] rotate-[1.4deg] rounded-card opacity-80 ring-1 shadow-[0_40px_120px_-40px_rgb(0_0_0/0.9)] ring-hairline lg:block"
						/>
						<img
							src={storeUrl}
							alt="The Mars Store's Today page: KeePassXC as app of the day, GParted and Obsidian as apps of the week, and lists of apps for editing photos and video down the side"
							width={1280}
							height={800}
							loading="lazy"
							decoding="async"
							className="squircle relative aspect-[16/10] w-full rounded-card object-cover object-left-top shadow-[0_60px_160px_-50px_rgb(0_0_0/0.95)] ring-1 ring-hairline ring-inset"
						/>
					</div>
					<figcaption className="mt-5 px-1 font-mono text-[0.75rem] tracking-[0.04em] text-dust-3">
						The Store · an ordinary Wednesday · nothing installed to make it
						look this way
					</figcaption>
				</figure>
			</Container>
		</section>
	);
}
