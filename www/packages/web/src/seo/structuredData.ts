import desktopUrl from "../assets/images/screens/desktop.webp";
import lockUrl from "../assets/images/screens/lock.webp";
import overviewUrl from "../assets/images/screens/overview.webp";
import settingsUrl from "../assets/images/screens/settings.webp";
import storeUrl from "../assets/images/screens/store.webp";
import { introText, site } from "../lib/about";
import { release } from "../lib/release";
import { everything } from "../pages/landing/sections/index/everything";

const at = (path: string) => `${site.origin}${path}`;

export function structuredData() {
	const project = { "@id": at("/#project") };
	const { iso } = release;
	return {
		"@context": "https://schema.org",
		"@graph": [
			{
				"@type": "WebSite",
				"@id": at("/#website"),
				url: at("/"),
				name: site.name,
				alternateName: site.alsoCalled,
				description: site.tagline,
				inLanguage: "en",
				publisher: project,
			},
			{
				"@type": "Organization",
				...project,
				name: site.name,
				url: at("/"),
				logo: at("/apple-touch-icon.png"),
				sameAs: [release.repoUrl],
			},
			{
				"@type": "SoftwareApplication",
				"@id": at("/#software"),
				name: site.name,
				alternateName: site.alsoCalled,
				description: introText,
				applicationCategory: "OperatingSystem",
				applicationSubCategory: site.kind,
				operatingSystem: "Linux",
				softwareVersion: release.version,
				softwareRequirements: release.requirements,
				license: `https://spdx.org/licenses/${release.licence}.html`,
				isAccessibleForFree: true,
				offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
				url: at("/"),
				...(iso ? { downloadUrl: iso.url, fileSize: iso.size } : {}),
				image: at("/og.png"),
				screenshot: [
					desktopUrl,
					overviewUrl,
					storeUrl,
					settingsUrl,
					lockUrl,
				].map(at),
				featureList: everything.flatMap((group) => group.items),
				sameAs: [release.repoUrl],
				publisher: project,
			},
		],
	};
}
