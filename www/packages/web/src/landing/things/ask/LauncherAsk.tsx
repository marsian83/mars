import { clsx } from "clsx";
import type { SubmitEventHandler } from "preact";
import { useEffect, useState } from "preact/hooks";
import { Icon, type IconName } from "~/ui/Icon";
import { type Row, rowFor } from "./when";

const examples = [
	"tea 10m",
	"alarm 7",
	"dentist tomorrow 9am",
	"remind me to call mum at 6",
];

const glyphs: Record<Row["kind"], IconName> = {
	timer: "hourglass",
	alarm: "alarm",
	reminder: "bell",
};

const mostPending = 2;

type Pending = Row & { key: number };

function ResultRow({
	row,
	selected,
	trailing,
}: {
	row: Row;
	selected?: boolean;
	trailing?: string;
}) {
	return (
		<div
			class={clsx(
				"squircle flex items-center gap-3 rounded-control px-3 py-2.5",
				selected && "bg-dust/[0.08]",
			)}
		>
			<span class="squircle flex size-9 shrink-0 items-center justify-center rounded-[9px] bg-sky/15 text-sky">
				<Icon name={glyphs[row.kind]} size={19} />
			</span>
			<span class="flex min-w-0 flex-1 flex-col">
				<span class="truncate text-[0.9375rem] font-medium text-dust">
					{row.title}
				</span>
				<span class="truncate text-[0.8125rem] text-dust-3">{row.sub}</span>
			</span>
			{trailing ? (
				<span class="shrink-0 font-mono text-[0.6875rem] tracking-[0.04em] text-dust-3 uppercase">
					{trailing}
				</span>
			) : null}
		</div>
	);
}

export function LauncherAsk() {
	const [text, setText] = useState(examples[0] ?? "");
	const [pending, setPending] = useState<Pending[]>([]);
	const [awake, setAwake] = useState(false);
	const row = awake && text.trim() ? rowFor(text, new Date()) : null;

	useEffect(() => setAwake(true), []);

	const submit: SubmitEventHandler<HTMLFormElement> = (event) => {
		event.preventDefault();
		if (!row) return;
		const set = { ...row, key: Date.now() };
		setPending((current) => [set, ...current].slice(0, mostPending));
		setText("");
	};

	return (
		<>
			<form
				onSubmit={submit}
				class="squircle w-full max-w-[34rem] rounded-[18px] bg-glass p-2 shadow-[0_24px_60px_rgb(0_0_0/0.45)] ring-1 ring-dust/12 ring-inset"
			>
				<label
					for="launcher-ask"
					class="flex items-center gap-3 border-b border-dust/8 px-3 pt-2 pb-3"
				>
					<Icon name="search" size={19} class="shrink-0 text-dust-3" />
					<input
						id="launcher-ask"
						value={text}
						onInput={(event) => setText(event.currentTarget.value)}
						spellcheck={false}
						autocomplete="off"
						placeholder="Type a time, the way you'd say it"
						class="min-w-0 flex-1 bg-transparent text-[1.0625rem] text-dust caret-sky outline-none placeholder:text-dust-3"
					/>
					<kbd class="hidden rounded-[6px] px-1.5 py-0.5 font-mono text-[0.6875rem] text-dust-3 ring-1 ring-hairline ring-inset sm:block">
						Enter
					</kbd>
				</label>
				<div class="flex flex-col gap-0.5 pt-2" aria-live="polite">
					{row ? (
						<ResultRow row={row} selected trailing={row.kindName} />
					) : pending.length > 0 ? null : (
						<div class="flex items-center gap-3 px-3 py-2.5">
							<span class="squircle flex size-9 shrink-0 items-center justify-center rounded-[9px] bg-dust/[0.06] text-dust-3">
								<Icon name="hourglass" size={19} />
							</span>
							<span class="flex min-w-0 flex-col">
								<span class="text-[0.9375rem] font-medium text-dust">
									No Timers or Reminders Set
								</span>
								<span class="text-[0.8125rem] text-dust-3">
									Type one to set it: tea 10m, timer 25, dentist tomorrow 9am
								</span>
							</span>
						</div>
					)}
					{pending.map((item) => (
						<div
							key={item.key}
							class="animate-row-arrive motion-reduce:animate-none"
						>
							<ResultRow row={item} trailing="Set" />
						</div>
					))}
				</div>
			</form>
			<div class="flex max-w-[34rem] flex-wrap justify-center gap-2">
				{examples.map((example) => (
					<button
						key={example}
						type="button"
						onClick={() => setText(example)}
						class={clsx(
							"rounded-full px-3 py-1.5 font-mono text-[0.75rem] ring-1 transition-colors ring-inset",
							text === example
								? "bg-sky/15 text-sky ring-sky/30"
								: "text-dust-2 ring-hairline hover:bg-dust/[0.06] hover:text-dust",
						)}
					>
						{example}
					</button>
				))}
			</div>
		</>
	);
}
