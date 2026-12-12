import { cva, type VariantProps } from "class-variance-authority";

export const actionVariants = cva(
	"squircle inline-flex cursor-pointer items-center justify-center gap-2 rounded-control font-text font-medium whitespace-nowrap outline-none transition-[background-color,color,transform] duration-150 active:scale-[0.97] focus-visible:ring-2 focus-visible:ring-dust focus-visible:ring-offset-2 focus-visible:ring-offset-space",
	{
		variants: {
			tone: {
				sky: "bg-sky text-space hover:bg-sky-light",
				ghost:
					"bg-dust/[0.06] text-dust ring-1 ring-hairline ring-inset hover:bg-dust/[0.12]",
				dust: "bg-dust text-space hover:bg-sky",
			},
			size: {
				lg: "h-13 px-6 text-base",
				md: "h-11 px-5 text-[0.9375rem]",
				sm: "h-9 px-4 text-sm",
			},
		},
		defaultVariants: { tone: "sky", size: "lg" },
	},
);

export type ActionVariants = VariantProps<typeof actionVariants>;
