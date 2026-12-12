export type PixelWord = {
	columns: number;
	rowsBelow: number;
	cells: { x: number; y: number }[];
	path: string;
};

export const capRows = 7;
const gap = 1;

const drawings: Record<string, string> = {
	E: "###### ##.... ##.... #####. ##.... ##.... ######",
	G: ".####. ##..## ##.... ##.### ##..## ##..## .####.",
	a: ".####. ....## .##### ##..## .#####",
	e: ".####. ##..## ###### ##.... .#####",
	m: "#######. ##.##.## ##.##.## ##.##.## ##.##.##",
	n: "#####. ##..## ##..## ##..## ##..##",
	o: ".####. ##..## ##..## ##..## .####.",
	r: "##.## ####. ##... ##... ##...",
	s: ".##### ##.... .####. ....## #####.",
	v: "##..## ##..## ##..## .####. ..##..",
	y: "##..## ##..## ##..## ##..## .##### ....## .####.",
};

const descends: Record<string, number> = { y: 2 };

export function pixelWord(text: string): PixelWord {
	const cells: PixelWord["cells"] = [];
	let path = "";
	let columns = 0;
	let rowsBelow = 0;
	for (const letter of text) {
		const rows = drawings[letter]?.split(" ");
		if (!rows) continue;
		const below = descends[letter] ?? 0;
		const top = capRows + below - rows.length;
		rowsBelow = Math.max(rowsBelow, below);
		const left = columns === 0 ? 0 : columns + gap;
		rows.forEach((row, y) => {
			for (const run of row.matchAll(/#+/g)) {
				const x = left + run.index;
				path += `M${x} ${top + y}h${run[0].length}v1h-${run[0].length}z`;
				for (let i = 0; i < run[0].length; i++) {
					cells.push({ x: x + i, y: top + y });
				}
			}
		});
		columns = left + (rows[0]?.length ?? 0);
	}
	return { columns, rowsBelow, cells, path };
}
