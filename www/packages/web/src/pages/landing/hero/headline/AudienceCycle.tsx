import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { useEffect, useState } from "react";
import { spring } from "../../../../lib/feels";
import { cn } from "../../../../utils/cn";
import { useInBrowser } from "../../../../utils/useBrowserValue";
import { type AudienceId, audienceIds, audiences } from "./audiences";

const holdSeconds = 2.4;

export function AudienceCycle({
	only,
	className,
}: {
	only?: AudienceId;
	className?: string | false;
}) {
	const reduced = Boolean(useReducedMotion());
	const inBrowser = useInBrowser();
	const [round, setRound] = useState(0);
	const [entered, setEntered] = useState(false);
	const order = only ? [only] : audienceIds;
	const id = order[round % order.length] ?? "you";
	const { label, Word } = audiences[id];

	useEffect(() => {
		if (!entered) return;
		const timer = setTimeout(() => {
			setEntered(false);
			setRound((current) => current + 1);
		}, holdSeconds * 1000);
		return () => clearTimeout(timer);
	}, [entered]);

	return (
		<span
			aria-hidden
			className={cn("block h-[1lh] whitespace-nowrap", className)}
		>
			{inBrowser ? (
				<AnimatePresence mode="wait" initial>
					<motion.span
						key={`${id}-${round}`}
						className="inline-block"
						exit={{
							opacity: 0,
							y: "-0.14em",
							filter: "blur(0.06em)",
							transition: { default: spring("LEAVE"), opacity: spring("FADE") },
						}}
					>
						<Word
							text={label}
							reduced={reduced}
							onEntered={() => setEntered(true)}
						/>
					</motion.span>
				</AnimatePresence>
			) : null}
		</span>
	);
}
