import assert from "node:assert/strict";
import { mock } from "node:test";
import { deflateRawSync } from "node:zlib";
import {
	decodeReport,
	issueUrl,
	ReportError,
	summary,
} from "../../packages/web/public/r.js";

const report = `Mars install report
version: 2026.12.17
machine: Example NB14
failed: machine_packages tool_failed
tool: /usr/bin/pacman-key --init exited 1
  ==> ERROR: <user>@<host> ünïcode
--- log
write_image done
`;
const code = (text) =>
	`1.${deflateRawSync(Buffer.from(text)).toString("base64url")}`;

assert.equal(await decodeReport(code(report)), report);
assert.equal(await decodeReport(code(report.repeat(200))), report.repeat(200));

const info = summary(report);
assert.deepEqual(info, {
	version: "2026.12.17",
	machine: "Example NB14",
	failed: "machine_packages tool_failed",
});

const url = new URL(issueUrl(report));
assert.equal(
	url.origin + url.pathname,
	"https://github.com/marsian83/mars/issues/new",
);
assert.equal(
	url.searchParams.get("title"),
	"Install failed: machine_packages tool_failed",
);
assert.ok(url.searchParams.get("body").includes("```\nMars install report"));
assert.equal(
	new URL(issueUrl("x")).searchParams.get("title"),
	"Install failed: install report",
);

const kind = async (fragment) =>
	decodeReport(fragment).then(
		() => "ok",
		(e) => (e instanceof ReportError ? e.kind : "other"),
	);
assert.equal(await kind(""), "empty");
assert.equal(await kind("2.abc"), "version");
assert.equal(await kind("1.!!!"), "damaged");
assert.equal(await kind(code(report).slice(0, 30)), "damaged");
assert.equal(await kind("1."), "damaged");

const repeated = `${report}${"error: failed retrieving file\n".repeat(400)}`;
const capped = issueUrl(repeated);
assert.ok(capped.length <= 7000, `${capped.length}`);
const cappedBody = new URL(capped).searchParams.get("body");
assert.ok(cappedBody.includes("failed: machine_packages tool_failed"));
assert.ok(cappedBody.includes("(older lines left out)"));

assert.equal(
	summary("version: 1\n--- log\nfailed: a log line").failed,
	"",
);

const engineLink =
	"https://getmars.dev/r#1.AWkAlv92ZXJzaW9uOiAyMDI2LTEyLTE4IChlbmdpbmUgMC4xLjApCmZhaWxlZDogbWFjaGluZV9wYWNrYWdlcyB0b29sX2ZhaWxlZAotLS0gbG9nCjE0OjA2OjU3IENhZsOpIOKckyA8aG9zdD4";
assert.equal(await decodeReport(engineLink.split("#")[1]),
	"version: 2026-12-18 (engine 0.1.0)\nfailed: machine_packages tool_failed\n--- log\n14:06:57 Café ✓ <host>",
);

const browserInflate = globalThis.DecompressionStream;
globalThis.DecompressionStream = class {
	constructor() {
		throw new TypeError("deflate-raw");
	}
};
assert.equal(await kind(code(report)), "unsupported");
globalThis.DecompressionStream = browserInflate;

const elements = new Map();
const element = (id) => {
	if (!elements.has(id)) {
		const row = { textContent: "", querySelector: () => ({}) };
		row.addEventListener = (_type, press) => {
			row.press = press;
		};
		elements.set(id, row);
	}
	return elements.get(id);
};
const copied = [];
let shown;
const pageShown = new Promise((resolve) => {
	shown = resolve;
});
globalThis.document = {
	getElementById: element,
	querySelectorAll: () => {
		shown();
		return [];
	},
};
globalThis.location = { hash: `#${code(report)}` };
globalThis.addEventListener = () => {};
Object.defineProperty(globalThis, "navigator", {
	value: { clipboard: { writeText: async (text) => copied.push(text) } },
});
const copyButton = element("copy");
copyButton.textContent = "Copy";
await import("../../packages/web/public/r.js?page");
await pageShown;
assert.ok(copyButton.press, "the report wasn't shown");
mock.timers.enable({ apis: ["setTimeout"] });
await copyButton.press();
mock.timers.tick(1000);
await copyButton.press();
mock.timers.tick(1500);
assert.equal(copyButton.textContent, "Copied");
mock.timers.tick(500);
assert.equal(copyButton.textContent, "Copy");
assert.deepEqual(copied, [report, report]);

console.log("install report page: ok");
