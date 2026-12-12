import type { ReactNode, Ref } from "react";

export function BaselineAnchor({
	children,
	ref,
}: {
	children?: ReactNode;
	ref?: Ref<HTMLSpanElement>;
}) {
	return (
		<span
			ref={ref}
			aria-hidden
			className="relative inline-block size-0 align-baseline"
		>
			{children}
		</span>
	);
}
