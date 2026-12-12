import type { ReactNode } from "react";
import { cn } from "../utils/cn";

export function Container({
	className,
	children,
}: {
	className?: string;
	children: ReactNode;
}) {
	return (
		<div
			className={cn("mx-auto w-full max-w-[90rem] px-5 sm:px-10", className)}
		>
			{children}
		</div>
	);
}

export function Kicker({
	className,
	children,
}: {
	className?: string;
	children: ReactNode;
}) {
	return (
		<p
			className={cn(
				"font-mono text-[0.75rem] tracking-[0.08em] text-sky uppercase",
				className,
			)}
		>
			{children}
		</p>
	);
}

export function Heading({
	className,
	children,
}: {
	className?: string;
	children: ReactNode;
}) {
	return (
		<h2
			className={cn(
				"font-display text-[clamp(2.25rem,4.4vw,3.75rem)] leading-[1.02] font-[640] tracking-[-0.035em] text-balance text-dust",
				className,
			)}
		>
			{children}
		</h2>
	);
}

export function Lede({
	className,
	children,
}: {
	className?: string;
	children: ReactNode;
}) {
	return (
		<p
			className={cn(
				"max-w-[36rem] text-[1.0625rem] leading-7 text-pretty text-dust-2",
				className,
			)}
		>
			{children}
		</p>
	);
}
