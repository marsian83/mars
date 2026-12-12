import { cn } from "../../../../../utils/cn";

const keys = [
	["C", "( )", "%", "÷"],
	["7", "8", "9", "×"],
	["4", "5", "6", "−"],
	["1", "2", "3", "+"],
	["±", "0", ".", "="],
];

const operators = new Set(["÷", "×", "−", "+"]);

export function CalculatorApp() {
	return (
		<div className="w-[15.5rem] p-2.5">
			<div className="px-2 pt-2 pb-3 text-right">
				<p className="font-mono text-[0.6875rem] text-dust-3">√144 + 2³ × π</p>
				<p className="mt-1 font-text text-[0.8125rem] text-dust-2">
					sqrt(144) + 2^3 × pi
				</p>
				<p className="mt-0.5 font-text text-[2.5rem] leading-none font-light tracking-[-0.03em] text-dust tabular-nums">
					37.1327
				</p>
			</div>
			<div className="grid grid-cols-4 gap-1.5">
				{keys.flat().map((key) => (
					<span
						key={key}
						className={cn(
							"squircle flex h-9 items-center justify-center rounded-control text-[0.9375rem]",
							key === "="
								? "bg-sky font-medium text-space"
								: operators.has(key)
									? "bg-dust/[0.1] text-sky-light"
									: "bg-dust/[0.05] text-dust",
						)}
					>
						{key}
					</span>
				))}
			</div>
		</div>
	);
}
