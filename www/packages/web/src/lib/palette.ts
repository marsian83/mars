import { useSyncExternalStore } from "react";
import { hexToRgb } from "../utils/cssColor";
import { marsScheme, type Scheme } from "./schemes";

const marsRamp = ["#0b0909", "#24100c", "#4e170d", "#8a2b16", "#d65f39"];
const rampStops = [0, 0.07, 0.16, 0.32, 0.62];

function toHex([r, g, b]: [number, number, number]) {
	return `#${[r, g, b]
		.map((channel) =>
			Math.round(Math.min(1, Math.max(0, channel)) * 255)
				.toString(16)
				.padStart(2, "0"),
		)
		.join("")}`;
}

function mix(from: string, to: string, amount: number) {
	const a = hexToRgb(from);
	const b = hexToRgb(to);
	return toHex([
		a[0] + (b[0] - a[0]) * amount,
		a[1] + (b[1] - a[1]) * amount,
		a[2] + (b[2] - a[2]) * amount,
	]);
}

function withAlpha(hex: string, alpha: number) {
	const [r, g, b] = hexToRgb(hex).map((channel) => Math.round(channel * 255));
	return `rgb(${r} ${g} ${b} / ${alpha})`;
}

function tokensOf(scheme: Scheme): Record<string, string> {
	return {
		"--color-space": scheme.bg,
		"--color-space-2": scheme.bgAlt,
		"--color-space-3": scheme.surface,
		"--color-dust": scheme.fg,
		"--color-dust-2": mix(scheme.fg, scheme.bg, 0.18),
		"--color-dust-3": mix(scheme.fg, scheme.bg, 0.42),
		"--color-hairline": withAlpha(scheme.fg, 0.12),
		"--color-sky": scheme.accent,
		"--color-sky-light": mix(scheme.accent, scheme.fg, 0.4),
		"--color-ground": mix(scheme.accent, scheme.bg, 0.4),
		"--color-ground-deep": mix(scheme.accent, scheme.bg, 0.7),
		"--color-glass": withAlpha(scheme.bgAlt, 0.85),
	};
}

export function rampOf(scheme: Scheme) {
	if (scheme.id === marsScheme.id) return marsRamp;
	return rampStops.map((stop) => mix(scheme.bg, scheme.accent, stop));
}

let current: Scheme = marsScheme;
const listeners = new Set<() => void>();

export function applyScheme(scheme: Scheme) {
	if (scheme.id === current.id) return;
	current = scheme;
	const root = document.documentElement;
	const tokens = tokensOf(marsScheme);
	for (const name of Object.keys(tokens)) root.style.removeProperty(name);
	if (scheme.id !== marsScheme.id) {
		for (const [name, value] of Object.entries(tokensOf(scheme))) {
			root.style.setProperty(name, value);
		}
	}
	root
		.querySelector('meta[name="theme-color"]')
		?.setAttribute("content", scheme.bg);
	for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
	listeners.add(listener);
	return () => listeners.delete(listener);
}

export function useScheme() {
	return useSyncExternalStore(
		subscribe,
		() => current,
		() => marsScheme,
	);
}
