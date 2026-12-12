import type { ComponentType } from "react";
import { ArtistsWord } from "./words/ArtistsWord";
import { EngineersWord } from "./words/EngineersWord";
import { EveryoneWord } from "./words/EveryoneWord";
import { GamersWord } from "./words/GamersWord";
import { ProfessionalsWord } from "./words/ProfessionalsWord";
import type { WordProps } from "./words/types";
import { YouWord } from "./words/YouWord";

export const audienceIds = [
	"you",
	"engineers",
	"artists",
	"gamers",
	"professionals",
	"everyone",
] as const;

export type AudienceId = (typeof audienceIds)[number];

export const audiences: Record<
	AudienceId,
	{ label: string; Word: ComponentType<WordProps> }
> = {
	you: { label: "You", Word: YouWord },
	engineers: { label: "Engineers", Word: EngineersWord },
	artists: { label: "Artists", Word: ArtistsWord },
	gamers: { label: "Gamers", Word: GamersWord },
	professionals: { label: "Professionals", Word: ProfessionalsWord },
	everyone: { label: "Everyone", Word: EveryoneWord },
};

export function isAudienceId(value: string | null): value is AudienceId {
	return audienceIds.some((id) => id === value);
}
