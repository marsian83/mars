import type { ReactNode } from "react";
import { release } from "../../../../lib/release";
import { Container, Heading, Kicker } from "../../../../ui/Section";

const talksTo: [string, string][] = [
	["Arch Linux mirrors and the AUR", "Packages and updates"],
	["GitHub", "Wallpaper collections and sound themes"],
	["Hugging Face", "The depth model for wallpapers, downloaded once"],
	["Google Translate", "Only when you ask for a translation"],
	["dictionaryapi.dev", "Only when you ask the launcher to define a word"],
	["OpenStreetMap", "Places shared in your messages"],
	["Cloudflare", "Only if you turn on WARP"],
];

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
							<ul className="flex flex-col gap-2 text-[0.9375rem] leading-6 text-dust-2">
								<li>A {release.requirements}</li>
								<li>For dictation, a graphics chip and 8 GB of memory</li>
								<li>For the phone, an Android phone</li>
							</ul>
						</Column>
						<Column title="Tested on">
							<ul className="flex flex-col gap-2 text-[0.9375rem] leading-6 text-dust-2">
								<li>A Samsung Galaxy Book5 Pro, every day</li>
								<li>An older Intel laptop</li>
								<li>A QEMU virtual machine</li>
								<li className="text-dust-3">VirtualBox: doesn't work yet</li>
								<li className="text-dust-3">
									AMD and NVIDIA graphics: written for, not yet proven on real
									hardware
								</li>
							</ul>
						</Column>
						<Column title="Made of">
							<ul className="flex flex-col gap-2 text-[0.9375rem] leading-6 text-dust-2">
								<li>Arch Linux and Hyprland</li>
								<li>A core in Rust, the interface in Qt Quick</li>
								<li>{release.licence}, all of it</li>
							</ul>
						</Column>
						<Column title="Sends home">
							<p className="text-[0.9375rem] leading-6 text-dust-2">
								Nothing. There is no telemetry and no account.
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
