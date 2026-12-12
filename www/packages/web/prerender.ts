import { readFile, writeFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const [, , serverEntry, dist] = process.argv;
if (!serverEntry || !dist) {
	throw new Error("usage: prerender.ts SERVER_ENTRY DIST");
}

const server = await import(pathToFileURL(serverEntry).href);

function put(html: string, marker: string, replacement: string) {
	if (!html.includes(marker)) {
		throw new Error(`index.html has no ${marker}`);
	}
	return html.replace(marker, () => replacement);
}

const data = JSON.stringify(server.structuredData()).replaceAll("<", "\\u003c");
let html = await readFile(`${dist}/index.html`, "utf8");
html = put(
	html,
	"</head>",
	`<script type="application/ld+json">${data}</script></head>`,
);
html = put(
	html,
	'<div id="root"></div>',
	`<div id="root" data-prerendered>${server.renderPage("/")}</div>`,
);

await writeFile(`${dist}/index.html`, html);
await writeFile(`${dist}/llms.txt`, server.llmsText());
await writeFile(`${dist}/llms-full.txt`, server.llmsFullText());
await writeFile(
	`${dist}/sitemap.xml`,
	server.sitemap(new Date().toISOString().slice(0, 10)),
);
