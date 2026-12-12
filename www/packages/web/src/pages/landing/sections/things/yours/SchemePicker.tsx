import { applyScheme, useScheme } from "../../../../../lib/palette";
import { type Scheme, schemes } from "../../../../../lib/schemes";
import { cn } from "../../../../../utils/cn";
import { Stage } from "../Chapter";

function Preview({ scheme }: { scheme: Scheme }) {
	return (
		<span
			aria-hidden
			className="squircle relative block aspect-[16/10] w-full overflow-hidden rounded-[10px]"
			style={{ background: scheme.bg }}
		>
			<span
				className="absolute inset-x-[6%] top-[8%] h-[12%] rounded-[4px]"
				style={{ background: scheme.bgAlt }}
			/>
			<span
				className="squircle absolute top-[30%] left-[10%] h-[58%] w-[62%] rounded-[6px]"
				style={{ background: scheme.surface }}
			>
				<span
					className="absolute top-[18%] left-[12%] h-[12%] w-[46%] rounded-full"
					style={{ background: scheme.accent }}
				/>
				<span
					className="absolute top-[44%] left-[12%] h-[10%] w-[70%] rounded-full opacity-60"
					style={{ background: scheme.fg }}
				/>
				<span
					className="absolute top-[66%] left-[12%] h-[10%] w-[52%] rounded-full opacity-35"
					style={{ background: scheme.fg }}
				/>
			</span>
			<span
				className="absolute right-[8%] bottom-[12%] size-[18%] rounded-full"
				style={{ background: scheme.accent }}
			/>
		</span>
	);
}

export function SchemePicker() {
	const current = useScheme();
	return (
		<Stage className="aspect-auto p-3 sm:p-5">
			<fieldset className="grid grid-cols-2 gap-2 sm:grid-cols-4 sm:gap-3">
				<legend className="sr-only">Colour scheme for this page</legend>
				{schemes.map((scheme) => {
					const chosen = scheme.id === current.id;
					return (
						<button
							key={scheme.id}
							type="button"
							aria-pressed={chosen}
							onClick={() => applyScheme(scheme)}
							className={cn(
								"squircle flex flex-col gap-2 rounded-[14px] p-1.5 pb-2 text-left ring-1 transition-[background-color,box-shadow] duration-150 ring-inset",
								chosen
									? "bg-dust/[0.06] ring-2 ring-sky"
									: "ring-transparent hover:bg-dust/[0.05]",
							)}
						>
							<Preview scheme={scheme} />
							<span
								className={cn(
									"truncate px-1 text-[0.8125rem]",
									chosen ? "text-dust" : "text-dust-2",
								)}
							>
								{scheme.name}
							</span>
						</button>
					);
				})}
			</fieldset>
		</Stage>
	);
}
