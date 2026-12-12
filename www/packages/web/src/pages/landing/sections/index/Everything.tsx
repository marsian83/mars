import { Container, Heading, Kicker, Lede } from "../../../../ui/Section";
import { everything } from "./everything";

const total = everything.reduce((sum, group) => sum + group.items.length, 0);

export function Everything() {
	return (
		<section
			id="everything"
			className="scroll-mt-8 border-t border-hairline py-24 sm:py-32"
		>
			<Container>
				<div className="grid gap-6 pb-14 sm:pb-20 lg:grid-cols-12">
					<div className="flex flex-col gap-6 lg:col-span-7">
						<Kicker>Everything else</Kicker>
						<Heading className="max-w-[16ch]">It's all written down.</Heading>
					</div>
					<Lede className="self-end lg:col-span-5">
						The rest, one line each, grouped by where you'd find it. {total} of
						them so far.
					</Lede>
				</div>
				<div className="columns-1 gap-10 sm:columns-2 lg:columns-3 xl:columns-4">
					{everything.map((group) => (
						<div key={group.name} className="mb-10 break-inside-avoid">
							<h3 className="flex items-baseline justify-between border-b border-hairline pb-2 font-mono text-[0.75rem] tracking-[0.08em] text-dust uppercase">
								{group.name}
								<span className="text-dust-3 tabular-nums">
									{group.items.length}
								</span>
							</h3>
							<ul className="mt-3 flex flex-col gap-2">
								{group.items.map((item) => (
									<li
										key={item}
										className="text-[0.9375rem] leading-6 text-pretty text-dust-2"
									>
										{item}
									</li>
								))}
							</ul>
						</div>
					))}
				</div>
			</Container>
		</section>
	);
}
