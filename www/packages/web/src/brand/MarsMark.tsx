export const markPaths = {
	sky: "M19.81 163.92L84.02 127.06Q99.88 118 116 118H140Q156.12 118 171.98 127.06L236.19 163.92A114 114 0 1 0 19.81 163.92Z",
	ground:
		"M25.96 178.84L91.98 140.94Q104.12 134 116 134H140Q151.88 134 164.02 140.94L230.04 178.84A114 114 0 0 1 25.96 178.84Z",
};

export const smallMarkPaths = {
	sky: "M14.37 177.63L96 96H160L241.63 177.63A124 124 0 1 0 14.37 177.63Z",
	ground: "M25.79 198.21L96 128H160L230.21 198.21A124 124 0 0 1 25.79 198.21Z",
};

export function MarsMark({
	size = 28,
	small = size <= 32,
	className,
}: {
	size?: number;
	small?: boolean;
	className?: string;
}) {
	const paths = small ? smallMarkPaths : markPaths;
	return (
		<svg
			viewBox="0 0 256 256"
			width={size}
			height={size}
			className={className}
			aria-hidden
		>
			<path fill="var(--color-sky)" d={paths.sky} />
			<path fill="var(--color-ground)" d={paths.ground} />
		</svg>
	);
}
