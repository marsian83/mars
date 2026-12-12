export function StoreApp() {
	return (
		<div className="w-[19rem]">
			<div className="relative h-36 overflow-hidden bg-[#3a2a6e]">
				<div className="absolute -top-10 -right-8 size-44 rounded-full bg-[#5b46b2]/70 blur-2xl" />
				<div className="absolute -bottom-16 -left-6 size-40 rounded-full bg-[#e0559a]/40 blur-2xl" />
				<p className="relative px-4 pt-3.5 font-mono text-[0.625rem] font-semibold tracking-[0.16em] text-white/70 uppercase">
					App of the day
				</p>
				<p className="relative px-4 pt-1 font-display text-[1.375rem] leading-tight font-semibold text-white">
					Paint with the
					<br />
					whole canvas.
				</p>
			</div>
			<div className="flex items-center gap-3 p-3.5">
				<span className="squircle grid size-11 shrink-0 place-items-center rounded-[11px] bg-gradient-to-br from-[#6f5ae0] to-[#e0559a]">
					<svg viewBox="0 0 24 24" className="size-6" aria-hidden>
						<path d="M4 20c4-1 6-3 7-6l3 3c-3 1-5 3-10 3Z" fill="white" />
						<path d="m12.5 13.5 7-9 1 1-7 9.5Z" fill="white" opacity=".8" />
					</svg>
				</span>
				<div className="min-w-0 flex-1">
					<p className="text-[0.875rem] font-medium text-dust">Krita</p>
					<p className="truncate text-[0.75rem] text-dust-3">
						Digital painting, free and open
					</p>
				</div>
				<span className="rounded-full bg-dust/[0.1] px-3.5 py-1.5 text-[0.75rem] font-medium text-sky-light">
					Get
				</span>
			</div>
		</div>
	);
}
