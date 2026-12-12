import type { ReactNode } from "react";
import { Container, Heading, Kicker } from "../../../../ui/Section";
import { madeOf, needs, sendsHome, talksTo, testedOn } from "./facts";

function Column({ title, children }: { title: string; children: ReactNode }) {
	return (
		<div className="flex flex-col gap-4">
			<h3 className="border-b border-hairline pb-2 font-mono text-[0.75rem] tracking-[0.08em] text-dust uppercase">
				{title}
			</h3>
			{children}
		</div>
	);
}

function Lines({ children }: { children: ReactNode }) {
	return (
		<ul className="flex flex-col gap-2 text-[0.9375rem] leading-6 text-dust-2">
			{children}
		</ul>
	);
}

export function Facts() {
	return (
		<section
			id="facts"
			className="scroll-mt-8 border-t border-hairline py-24 sm:py-32"
		>
			<Container>
				<div className="flex flex-col gap-6 pb-14 sm:pb-20">
					<Kicker>Plain facts</Kicker>
					<Heading className="max-w-[18ch]">Before you install it.</Heading>
				</div>
				<div className="grid gap-12 lg:grid-cols-12">
					<div className="grid gap-12 sm:grid-cols-2 lg:col-span-6">
						<Column title="It needs">
							<Lines>
								{needs.map((line) => (
									<li key={line}>{line}</li>
								))}
							</Lines>
						</Column>
						<Column title="Tested on">
							<Lines>
								{testedOn.map(({ text, notYet }) => (
									<li key={text} className={notYet ? "text-dust-3" : undefined}>
										{text}
									</li>
								))}
							</Lines>
						</Column>
						<Column title="Made of">
							<Lines>
								{madeOf.map((line) => (
									<li key={line}>{line}</li>
								))}
							</Lines>
						</Column>
						<Column title="Sends home">
							<p className="text-[0.9375rem] leading-6 text-dust-2">
								{sendsHome}
							</p>
						</Column>
					</div>
					<div className="lg:col-span-6">
						<Column title="Servers it talks to, and why">
							<dl className="flex flex-col">
								{talksTo.map(([name, why]) => (
									<div
										key={name}
										className="grid grid-cols-[minmax(0,2fr)_minmax(0,3fr)] gap-4 border-b border-hairline py-2.5 text-[0.9375rem] leading-6 last:border-b-0"
									>
										<dt className="text-dust">{name}</dt>
										<dd className="text-dust-2">{why}</dd>
									</div>
								))}
							</dl>
						</Column>
					</div>
				</div>
			</Container>
		</section>
	);
}
