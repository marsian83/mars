import { site } from "../lib/about";
import { release } from "../lib/release";

export function sitemap(day: string) {
	const urls = ["/", release.tryUrl]
		.map(
			(path) =>
				`<url><loc>${site.origin}${path}</loc><lastmod>${day}</lastmod></url>`,
		)
		.join("");
	return `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">${urls}</urlset>\n`;
}
