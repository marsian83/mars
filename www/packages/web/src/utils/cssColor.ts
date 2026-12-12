export function cssVar(element: Element, name: string) {
	return getComputedStyle(element).getPropertyValue(name).trim();
}

export function hexToRgb(hex: string): [number, number, number] {
	const value = hex.replace("#", "");
	const full =
		value.length === 3
			? value
					.split("")
					.map((digit) => digit + digit)
					.join("")
			: value;
	const number = Number.parseInt(full.slice(0, 6), 16);
	return [
		(number >> 16) / 255,
		((number >> 8) & 255) / 255,
		(number & 255) / 255,
	];
}
