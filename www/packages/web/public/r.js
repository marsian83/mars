const prefix = "1.";
const logMark = "\n--- log";
const issueUrlMost = 7000;
const issuesNew = "https://github.com/marsian83/mars/issues/new";

export class ReportError extends Error {
	constructor(kind) {
		super(kind);
		this.kind = kind;
	}
}

export function fragmentOf(hash) {
	return hash.replace(/^#/, "");
}

export async function decodeReport(fragment) {
	if (!fragment) throw new ReportError("empty");
	if (!fragment.startsWith(prefix)) throw new ReportError("version");
	const inflate = inflater();
	try {
		const b64 = fragment
			.slice(prefix.length)
			.replaceAll("-", "+")
			.replaceAll("_", "/");
		const raw = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
		const stream = new Blob([raw]).stream().pipeThrough(inflate);
		const text = await new Response(stream).text();
		if (!text.trim()) throw new Error("empty report");
		return text;
	} catch {
		throw new ReportError("damaged");
	}
}

function inflater() {
	try {
		return new DecompressionStream("deflate-raw");
	} catch {
		throw new ReportError("unsupported");
	}
}

export function summary(text) {
	const header = text.split(logMark)[0];
	const field = (name) => {
		const hit = header.match(new RegExp(`^${name}:[ \\t]*(.+)$`, "m"));
		return hit ? hit[1].trim() : "";
	};
	return {
		version: field("version"),
		machine: field("machine"),
		failed: field("failed"),
	};
}

export function issueUrl(text) {
	const failed = summary(text).failed || "install report";
	const start = `${issuesNew}?title=${encodeURIComponent(`Install failed: ${failed}`)}&body=`;
	const url = start + encodeURIComponent(issueBody(text));
	if (url.length <= issueUrlMost) return url;
	const [header, ...rest] = text.split(logMark);
	const logLines = rest.join(logMark).split("\n").slice(1);
	const shortened = `${header}${logMark}\n(older lines left out)`;
	let room = issueUrlMost - (start + encodeURIComponent(issueBody(shortened))).length;
	let first = logLines.length;
	while (first > 0) {
		const cost = encodeURIComponent(`\n${logLines[first - 1]}`).length;
		if (cost > room) break;
		room -= cost;
		first--;
	}
	const kept = [shortened, ...logLines.slice(first)].join("\n");
	return start + encodeURIComponent(issueBody(kept));
}

function issueBody(report) {
	return `What were you doing when the install failed?\n\n\`\`\`\n${report}\n\`\`\`\n`;
}

const rawReasons = {
	version:
		"This report is from a newer installer than this page understands. You can still copy the code below and send it as it is.",
	unsupported:
		"This browser can't open the report. Copy the code below and send it as it is, or open this page in a newer browser.",
	damaged:
		"This code didn't come through whole. Scan it again. If it keeps failing, copy what it says below.",
};

function show(id) {
	for (const el of document.querySelectorAll("[data-view]")) {
		el.hidden = el.dataset.view !== id;
	}
}

function copyOnClick(button, text, shown) {
	const label = button.textContent;
	let back;
	button.addEventListener("click", async () => {
		try {
			await navigator.clipboard.writeText(text);
			button.textContent = "Copied";
		} catch {
			const range = document.createRange();
			range.selectNodeContents(shown);
			getSelection().removeAllRanges();
			getSelection().addRange(range);
			button.textContent = "Selected, now copy";
		}
		clearTimeout(back);
		back = setTimeout(() => {
			button.textContent = label;
		}, 2000);
	});
}

function showRaw(fragment, kind) {
	const raw = document.getElementById("raw");
	raw.textContent = fragment;
	document.getElementById("raw-why").textContent = rawReasons[kind];
	copyOnClick(document.getElementById("copy-raw"), fragment, raw);
	show("raw-view");
}

async function main() {
	const fragment = fragmentOf(location.hash);
	let text;
	try {
		text = await decodeReport(fragment);
	} catch (error) {
		const kind = error instanceof ReportError ? error.kind : "damaged";
		if (kind === "empty") return show("empty");
		return showRaw(fragment, kind);
	}
	const info = summary(text);
	for (const name of ["version", "machine", "failed"]) {
		const row = document.getElementById(`row-${name}`);
		row.hidden = !info[name];
		row.querySelector("dd").textContent = info[name];
	}
	const report = document.getElementById("report");
	report.textContent = text;
	copyOnClick(document.getElementById("copy"), text, report);
	const shareButton = document.getElementById("share");
	if (navigator.share) {
		shareButton.hidden = false;
		shareButton.addEventListener("click", () => {
			navigator.share({ title: "Mars install report", text }).catch(() => {});
		});
	}
	document.getElementById("issue").href = issueUrl(text);
	show("report-view");
}

if (typeof document !== "undefined") {
	main();
	addEventListener("hashchange", () => location.reload());
}
