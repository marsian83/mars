import { cn } from "../utils/cn";

export function PromptChevron({ className }: { className?: string }) {
	return (
		<svg
			viewBox="0 0 10 16"
			className={cn("inline-block h-[0.62em] w-auto", className)}
			aria-hidden
		>
			<path
				d="M2 2l6 6-6 6"
				fill="none"
				stroke="currentColor"
				strokeWidth="2.4"
				strokeLinecap="round"
				strokeLinejoin="round"
			/>
		</svg>
	);
}
