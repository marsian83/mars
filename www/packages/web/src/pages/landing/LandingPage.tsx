import { SiteFooter } from "../../components/SiteFooter";
import { Hero } from "./hero/Hero";
import { Closing } from "./sections/Closing";
import { ShakeToFind } from "./sections/details/ShakeToFind";
import { SmallThings } from "./sections/details/SmallThings";
import { FirstLook } from "./sections/FirstLook";
import { Facts } from "./sections/facts/Facts";
import { Intro } from "./sections/Intro";
import { Everything } from "./sections/index/Everything";
import { LiveMars } from "./sections/live/LiveMars";
import { Things } from "./sections/things/Things";

export function LandingPage() {
	return (
		<>
			<main>
				<Hero />
				<FirstLook />
				<Intro />
				<LiveMars />
				<Things />
				<SmallThings />
				<Everything />
				<Facts />
				<Closing />
			</main>
			<SiteFooter />
			<ShakeToFind />
		</>
	);
}
