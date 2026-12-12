import { cn } from "../../../../utils/cn";
import { AudienceCycle } from "./AudienceCycle";
import type { AudienceId } from "./audiences";

const defaultSize = "text-[clamp(3rem,min(6.2vw,10.5dvh),6.25rem)]";

export function Headline({
	className,
	size = defaultSize,
	wordSize,
	only,
}: {
	className?: string;
	size?: string;
	wordSize?: string;
	only?: AudienceId;
}) {
	const amp = <span className="text-(--word-sky)">&amp;</span>;
	return (
		<h1
			className={cn(
				size,
				"font-display leading-[0.98] font-[640] tracking-[-0.035em]",
				className,
			)}
		>
			{wordSize ? (
				<span className="block text-balance">Fun {amp} Powerful Linux for</span>
			) : (
				<>
					<span className="block">Fun {amp} Powerful</span>
					<span className="block">Linux for</span>
				</>
			)}
			<AudienceCycle
				only={only}
				className={wordSize && cn(wordSize, "mt-[0.04em] tracking-[-0.045em]")}
			/>
			<span className="sr-only">
				{" "}
				you, engineers, artists, gamers, professionals and everyone
			</span>
		</h1>
	);
}
