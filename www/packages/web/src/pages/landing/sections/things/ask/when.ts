type Kind = "timer" | "reminder" | "alarm";
type Half = "am" | "pm" | "24";
type Clock = { hour: number; minute: number; half: Half | null };

const minuteS = 60;
const hourS = 3600;
const dayS = 86400;
const furthestS = 366 * dayS;
const early = 7;
const defaultHour = 9;
const noon = 12;

const units: Record<string, number> = {
	s: 1,
	sec: 1,
	secs: 1,
	second: 1,
	seconds: 1,
	m: minuteS,
	min: minuteS,
	mins: minuteS,
	minute: minuteS,
	minutes: minuteS,
	h: hourS,
	hr: hourS,
	hrs: hourS,
	hour: hourS,
	hours: hourS,
	d: dayS,
	day: dayS,
	days: dayS,
};
const compact = /^([0-9]+(?:\.[0-9]+)?)([a-z]+)$/;
const hoursMinutes = /^([0-9]+)h([0-9]+)m?$/;
const numberPattern = /^[0-9]+(?:\.[0-9]+)?$/;
const clockPattern = /^([0-9]{1,2})(?:[:.]([0-9]{2}))?(am|pm|a|p)?$/;
const wordNumbers: Record<string, number> = {
	a: 1,
	an: 1,
	one: 1,
	half: 0.5,
	quarter: 0.25,
};
const amountGlue = ["a", "an", "of", "quarter"];
const triggers: Record<string, Kind> = {
	timer: "timer",
	timers: "timer",
	countdown: "timer",
	remind: "reminder",
	reminder: "reminder",
	alarm: "alarm",
	wake: "alarm",
};
const afterTrigger = ["me", "up"];
const days: Record<string, number> = {
	today: 0,
	tonight: 0,
	tomorrow: 1,
	tmrw: 1,
	tmr: 1,
};
const weekdays = [
	"monday",
	"tuesday",
	"wednesday",
	"thursday",
	"friday",
	"saturday",
	"sunday",
];
const parts: Record<string, number> = {
	morning: 9,
	afternoon: 14,
	evening: 18,
	tonight: 20,
	night: 20,
};
const pmParts = ["afternoon", "evening", "tonight", "night"];
const named: Record<string, [number, number]> = {
	noon: [12, 0],
	midday: [12, 0],
	midnight: [0, 0],
};
const beforeLength = ["in", "for", "after"];
const beforeTime = ["at", "by", "on", "this", "next"];
const beforeBareHour = ["at", "by"];
const halfWords = ["am", "pm", "a.m.", "p.m."];
const glue = [
	"to",
	"about",
	"that",
	"for",
	"at",
	"in",
	"on",
	"and",
	"a",
	"an",
	"set",
	"the",
	"me",
];

function trimPunctuation(word: string) {
	return word.replace(/^[,.!?]+|[,.!?]+$/g, "");
}

function roundEven(x: number) {
	const floor = Math.floor(x);
	const diff = x - floor;
	if (diff > 0.5) return floor + 1;
	if (diff < 0.5) return floor;
	return floor % 2 === 0 ? floor : floor + 1;
}

function precededBy(words: string[], i: number, set: string[]) {
	return i > 0 && set.includes(words[i - 1] ?? "");
}

function unit(word: string | undefined) {
	return word ? units[word] : undefined;
}

function readLength(words: string[], i: number): [number, number] | null {
	const word = words[i] ?? "";
	const next = words[i + 1] ?? "";
	const hm = hoursMinutes.exec(word);
	if (hm) return [Number(hm[1]) * hourS + Number(hm[2]) * minuteS, 1];
	const short = compact.exec(word);
	const each = short ? unit(short[2]) : undefined;
	if (short && each !== undefined) return [Number(short[1]) * each, 1];
	const nextEach = unit(next);
	if (numberPattern.test(word) && nextEach !== undefined) {
		return [Number(word) * nextEach, 2];
	}
	let amount = wordNumbers[word];
	if (amount === undefined) return null;
	let k = i + 1;
	while (k < words.length && amountGlue.includes(words[k] ?? "")) {
		if (words[k] === "quarter") amount *= 0.25;
		k += 1;
	}
	const last = words[k];
	const lastEach = last && [...last].length > 1 ? unit(last) : undefined;
	if (lastEach === undefined) return null;
	return [amount * lastEach, k - i + 1];
}

function readClock(words: string[], i: number): [Clock, number] | null {
	const word = words[i] ?? "";
	const fixed = named[word];
	if (fixed) return [{ hour: fixed[0], minute: fixed[1], half: "24" }, 1];
	const match = clockPattern.exec(word);
	if (!match) return null;
	const hour = Number(match[1]);
	const minute = match[2] ? Number(match[2]) : 0;
	let halfWord = match[3] ?? null;
	let taken = 1;
	const next = words[i + 1] ?? "";
	if (!halfWord && halfWords.includes(next)) {
		halfWord = next;
		taken = 2;
	}
	if (!halfWord && !match[2] && !precededBy(words, i, beforeBareHour)) {
		return null;
	}
	if (hour > 23 || minute > 59 || (halfWord && (hour < 1 || hour > 12))) {
		return null;
	}
	let half: Half | null;
	if (halfWord) half = ["a", "a.m.", "am"].includes(halfWord) ? "am" : "pm";
	else if (hour >= 13 || match[1]?.startsWith("0")) half = "24";
	else half = null;
	return [{ hour, minute, half }, taken];
}

class Reading {
	used: boolean[];
	trigger: Kind | null = null;
	lengthS = 0;
	clock: Clock | null = null;
	day: number | null = null;
	weekday: number | null = null;
	part: string | null = null;

	constructor(words: string[]) {
		this.used = words.map(() => false);
		const anyDay = words.some(
			(w) => days[w] !== undefined || weekdays.includes(w),
		);
		let i = 0;
		while (i < words.length) i = this.readAt(words, i, anyDay) + 1;
	}

	mark(first: number, count: number) {
		for (let k = first; k < first + count; k++) this.used[k] = true;
	}

	markPreceding(words: string[], i: number, set: string[]) {
		if (precededBy(words, i, set)) this.used[i - 1] = true;
	}

	readAt(words: string[], i: number, anyDay: boolean) {
		const word = words[i] ?? "";
		const kind = triggers[word];
		if (kind && !this.trigger) {
			this.trigger = kind;
			this.used[i] = true;
			let last = i;
			while (
				last + 1 < words.length &&
				afterTrigger.includes(words[last + 1] ?? "")
			) {
				last += 1;
				this.used[last] = true;
			}
			return last;
		}
		const length = readLength(words, i);
		if (length) {
			this.lengthS += length[0];
			this.mark(i, length[1]);
			this.markPreceding(words, i, beforeLength);
			return i + length[1] - 1;
		}
		const clock = readClock(words, i);
		if (clock) {
			this.clock = clock[0];
			this.mark(i, clock[1]);
			this.markPreceding(words, i, beforeTime);
			return i + clock[1] - 1;
		}
		if (days[word] !== undefined || weekdays.includes(word)) {
			this.readDay(word);
			this.used[i] = true;
			this.markPreceding(words, i, beforeTime);
			return i;
		}
		const dated =
			this.day !== null || this.weekday !== null || this.trigger !== null;
		if (parts[word] !== undefined && (dated || anyDay)) {
			this.part = word;
			this.used[i] = true;
			this.markPreceding(words, i, ["this"]);
		}
		return i;
	}

	readDay(word: string) {
		const offset = days[word];
		if (offset !== undefined) this.day = offset;
		else this.weekday = weekdays.indexOf(word);
		if (word === "tonight") this.part = "tonight";
	}

	readBareNumber(words: string[]) {
		if (this.lengthS !== 0 || this.clock) return;
		if (this.trigger === "timer") {
			const k = words.findIndex(
				(w, index) => !this.used[index] && numberPattern.test(w),
			);
			if (k < 0) return;
			this.lengthS = Number(words[k]) * minuteS;
			this.used[k] = true;
		} else if (this.trigger === "alarm") {
			for (const [k, word] of words.entries()) {
				if (this.used[k]) continue;
				const clock = readClock(["at", word], 1);
				if (clock) {
					this.clock = clock[0];
					this.used[k] = true;
					return;
				}
			}
		}
	}

	timed() {
		return (
			this.clock !== null ||
			this.day !== null ||
			this.weekday !== null ||
			this.part !== null
		);
	}

	due(now: Date): [Date, Kind] | null {
		const timed = this.timed();
		if (this.lengthS !== 0 && timed) return null;
		if (this.lengthS !== 0) {
			const kind =
				this.trigger === "reminder" || this.trigger === "alarm"
					? this.trigger
					: "timer";
			return [new Date(now.getTime() + this.lengthS * 1000), kind];
		}
		if (timed && (this.clock || this.trigger)) {
			const kind = this.trigger === "alarm" ? "alarm" : "reminder";
			const at = this.dueAt(now);
			return at ? [at, kind] : null;
		}
		return null;
	}

	dueAt(now: Date) {
		const clock: Clock = this.clock ?? {
			hour: (this.part ? parts[this.part] : undefined) ?? defaultHour,
			minute: 0,
			half: "24",
		};
		const hours = this.candidateHours(clock).sort((a, b) => a - b);
		for (const day of this.candidateDays(now)) {
			for (const hour of hours) {
				const due = new Date(
					now.getFullYear(),
					now.getMonth(),
					now.getDate() + day,
					hour,
					clock.minute,
				);
				if (due > now) return due;
			}
		}
		return null;
	}

	candidateHours(clock: Clock) {
		const { hour } = clock;
		const twelve = hour % 12;
		if (clock.half === "24") return [hour];
		if (clock.half === "am") return [twelve];
		if (clock.half === "pm") return [twelve + 12];
		if (this.part)
			return pmParts.includes(this.part) ? [twelve + 12] : [twelve];
		if (hour === noon) return [noon];
		if (this.trigger === "alarm") return [twelve];
		if (hour < early) return [twelve + 12];
		if (this.weekday !== null || (this.day !== null && this.day !== 0)) {
			return [twelve];
		}
		return [twelve, twelve + 12];
	}

	candidateDays(now: Date) {
		if (this.weekday !== null) {
			const today = (now.getDay() + 6) % 7;
			const offset = (((this.weekday - today) % 7) + 7) % 7;
			return [offset, offset + 7];
		}
		return this.day !== null ? [this.day] : [0, 1];
	}
}

function label(raw: string[], used: boolean[]) {
	const left = raw
		.filter((_, index) => !used[index])
		.map((word) => trimPunctuation(word));
	const isGlue = (word: string) => glue.includes(word.toLowerCase());
	const first = left.findIndex((word) => !isGlue(word));
	if (first < 0) return "";
	let end = left.length;
	while (end > first && isGlue(left[end - 1] ?? "")) end -= 1;
	const text = left.slice(first, end).join(" ");
	return text.charAt(0).toUpperCase() + text.slice(1);
}

function lengthText(seconds: number) {
	const secs = roundEven(seconds);
	if (secs < 60) return `${secs} s`;
	if (secs < 3600 && secs % 60 !== 0) {
		return secs < 600
			? `${Math.floor(secs / 60)} min ${secs % 60} s`
			: `${roundEven(secs / 60)} min`;
	}
	const minutes = roundEven(secs / 60);
	const d = Math.floor(minutes / 1440);
	const rest = minutes % 1440;
	const h = Math.floor(rest / 60);
	const m = rest % 60;
	const pieces: string[] = [];
	if (d) pieces.push(`${d} d`);
	if (h) pieces.push(`${h} h`);
	if (m && !d) pieces.push(`${m} min`);
	return pieces.length ? pieces.join(" ") : "0 min";
}

function dayText(then: Date, now: Date) {
	const clock = `${String(then.getHours()).padStart(2, "0")}:${String(then.getMinutes()).padStart(2, "0")}`;
	const midnight = (date: Date) =>
		new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
	const between = Math.round((midnight(then) - midnight(now)) / (dayS * 1000));
	if (between === 0) return `Today at ${clock}`;
	if (between === 1) return `Tomorrow at ${clock}`;
	if (between < 7) {
		return `${then.toLocaleDateString("en-GB", { weekday: "long" })} at ${clock}`;
	}
	const weekday = then.toLocaleDateString("en-GB", { weekday: "short" });
	const month = then.toLocaleDateString("en-GB", { month: "short" });
	return `${weekday} ${then.getDate()} ${month} at ${clock}`;
}

function ringsText(then: Date, now: Date) {
	const text = dayText(then, now);
	return (
		text.startsWith("Today ") ? text.slice("Today ".length) : text
	).replace("Tomorrow", "tomorrow");
}

const kindNames: Record<Kind, string> = {
	timer: "Timer",
	alarm: "Alarm",
	reminder: "Reminder",
};

export type Row = { kind: Kind; kindName: string; title: string; sub: string };

export function rowFor(text: string, now: Date): Row | null {
	const raw = text.split(/\s+/).filter(Boolean);
	const words = raw.map((word) => trimPunctuation(word.toLowerCase()));
	const reading = new Reading(words);
	reading.readBareNumber(words);
	const found = reading.due(now);
	if (!found) return null;
	const [due, kind] = found;
	const ahead = (due.getTime() - now.getTime()) / 1000;
	if (!(ahead > 0 && ahead <= furthestS)) return null;
	const name = label(raw, reading.used);
	if (kind === "timer") {
		const length = lengthText(reading.lengthS);
		const rings = ringsText(due, now);
		return name
			? {
					kind,
					kindName: kindNames[kind],
					title: name,
					sub: `${length} · rings ${rings}`,
				}
			: {
					kind,
					kindName: kindNames[kind],
					title: `${length} timer`,
					sub: `Rings ${rings}`,
				};
	}
	return {
		kind,
		kindName: kindNames[kind],
		title: name || kindNames[kind],
		sub: `${dayText(due, now)} · in ${lengthText(ahead)}`,
	};
}
