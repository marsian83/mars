import { AnimatePresence, motion } from "motion/react";
import { type FormEvent, useId, useMemo, useState } from "react";
import { spring } from "../../../../../lib/feels";
import { Icon, type IconName } from "../../../../../ui/Icon";
import { cn } from "../../../../../utils/cn";
import { useInBrowser } from "../../../../../utils/useBrowserValue";
import { Stage } from "../Chapter";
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
			className={cn(
				"squircle flex items-center gap-3 rounded-control px-3 py-2.5",
				selected && "bg-dust/[0.08]",
			)}
		>
			<span className="squircle flex size-9 shrink-0 items-center justify-center rounded-[9px] bg-sky/15 text-sky">
				<Icon name={glyphs[row.kind]} size={19} />
			</span>
			<span className="flex min-w-0 flex-1 flex-col">
				<span className="truncate text-[0.9375rem] font-medium text-dust">
					{row.title}
				</span>
				<span className="truncate text-[0.8125rem] text-dust-3">{row.sub}</span>
			</span>
			{trailing ? (
				<span className="shrink-0 font-mono text-[0.6875rem] tracking-[0.04em] text-dust-3 uppercase">
					{trailing}
				</span>
			) : null}
		</div>
	);
}

export function LauncherAsk() {
	const inputId = useId();
	const [text, setText] = useState(examples[0] ?? "");
	const [pending, setPending] = useState<Pending[]>([]);
	const now = useMemo(() => new Date(), [text]);
	const inBrowser = useInBrowser();
	const row = inBrowser && text.trim() ? rowFor(text, now) : null;

	const submit = (event: FormEvent) => {
		event.preventDefault();
		if (!row) return;
		setPending((current) =>
			[{ ...row, key: Date.now() }, ...current].slice(0, 2),
		);
		setText("");
	};

	return (
		<Stage className="flex min-h-[26rem] flex-col items-center justify-start gap-5 max-sm:aspect-auto bg-[radial-gradient(90%_70%_at_50%_0%,var(--color-space-3),var(--color-space-2)_70%)] p-4 sm:p-8 sm:pt-[11%]">
			<form
				onSubmit={submit}
				className="squircle w-full max-w-[34rem] rounded-[18px] bg-glass p-2 shadow-[0_24px_60px_rgb(0_0_0/0.45)] ring-1 ring-dust/12 backdrop-blur-2xl ring-inset"
			>
				<label
					htmlFor={inputId}
					className="flex items-center gap-3 border-b border-dust/8 px-3 pt-2 pb-3"
				>
					<Icon name="search" size={19} className="shrink-0 text-dust-3" />
					<input
						id={inputId}
						value={text}
						onChange={(event) => setText(event.target.value)}
						spellCheck={false}
						autoComplete="off"
						placeholder="Type a time, the way you'd say it"
						className="min-w-0 flex-1 bg-transparent text-[1.0625rem] text-dust caret-sky outline-none placeholder:text-dust-3"
					/>
					<kbd className="hidden rounded-[6px] px-1.5 py-0.5 font-mono text-[0.6875rem] text-dust-3 ring-1 ring-hairline ring-inset sm:block">
						Enter
					</kbd>
				</label>
				<div className="flex flex-col gap-0.5 pt-2" aria-live="polite">
					{row ? (
						<ResultRow row={row} selected trailing={row.kindName} />
					) : (
						<div className="flex items-center gap-3 px-3 py-2.5">
							<span className="squircle flex size-9 shrink-0 items-center justify-center rounded-[9px] bg-dust/[0.06] text-dust-3">
								<Icon name="hourglass" size={19} />
							</span>
							<span className="flex min-w-0 flex-col">
								<span className="text-[0.9375rem] font-medium text-dust">
									No Timers or Reminders Set
								</span>
								<span className="text-[0.8125rem] text-dust-3">
									Type one to set it: tea 10m, timer 25, dentist tomorrow 9am
								</span>
							</span>
						</div>
					)}
					<AnimatePresence initial={false}>
						{pending.map((item) => (
							<motion.div
								key={item.key}
								initial={{ opacity: 0, y: -6 }}
								animate={{ opacity: 1, y: 0 }}
								exit={{ opacity: 0, transition: spring("LEAVE") }}
								transition={spring("ARRIVE")}
							>
								<ResultRow row={item} trailing="Set" />
							</motion.div>
						))}
					</AnimatePresence>
				</div>
			</form>
			<div className="flex max-w-[34rem] flex-wrap justify-center gap-2">
				{examples.map((example) => (
					<button
						key={example}
						type="button"
						onClick={() => setText(example)}
						className={cn(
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
		</Stage>
	);
}
