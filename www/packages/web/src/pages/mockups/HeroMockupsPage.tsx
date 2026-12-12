import type { ComponentType } from "react";
import {
	Navigate,
	NavLink,
	useParams,
	useSearchParams,
} from "react-router-dom";
import { cn } from "../../utils/cn";
import { Hero } from "../landing/hero/Hero";
import {
	type AudienceId,
	audienceIds,
	audiences,
	isAudienceId,
} from "../landing/hero/headline/audiences";
import { CoverHero } from "./heroes/cover/CoverHero";
import { PhotoHero } from "./heroes/photo/PhotoHero";
import { SurveyHero } from "./heroes/survey/SurveyHero";
import { WeightHero } from "./heroes/weight/WeightHero";

const directions: Record<
	string,
	{ label: string; Hero: ComponentType<{ only?: AudienceId }> }
> = {
	relief: { label: "Relief", Hero },
	photo: { label: "Photo", Hero: PhotoHero },
	survey: { label: "A · Survey", Hero: SurveyHero },
	weight: { label: "B · Weight", Hero: WeightHero },
	cover: { label: "C · Cover", Hero: CoverHero },
};

function Segment({
	children,
	active,
	to,
}: {
	children: string;
	active: boolean;
	to: string;
}) {
	return (
		<NavLink
			to={to}
			className={cn(
				"rounded-full px-3 py-1.5 font-mono text-xs whitespace-nowrap transition-colors",
				active ? "bg-dust text-space" : "text-dust-2 hover:text-dust",
			)}
		>
			{children}
		</NavLink>
	);
}

export default function HeroMockupsPage() {
	const { direction = "" } = useParams();
	const [search] = useSearchParams();
	const word = search.get("word");
	const only = isAudienceId(word) ? word : undefined;
	const chosen = directions[direction];
	if (!chosen) return <Navigate to="/mockups/relief" replace />;
	const { Hero } = chosen;
	const query = only ? `?word=${only}` : "";

	return (
		<>
			<Hero key={`${direction}-${only ?? "all"}`} only={only} />
			<nav className="fixed bottom-5 left-1/2 z-50 flex -translate-x-1/2 items-center gap-1 rounded-full bg-space/85 p-1 ring-1 ring-hairline backdrop-blur-xl">
				{Object.entries(directions).map(([key, { label }]) => (
					<Segment
						key={key}
						to={`/mockups/${key}${query}`}
						active={key === direction}
					>
						{label}
					</Segment>
				))}
				<span className="mx-1 h-4 w-px bg-hairline" />
				<Segment to={`/mockups/${direction}`} active={!only}>
					Cycle
				</Segment>
				{audienceIds.map((id) => (
					<Segment
						key={id}
						to={`/mockups/${direction}?word=${id}`}
						active={only === id}
					>
						{audiences[id].label}
					</Segment>
				))}
			</nav>
		</>
	);
}
