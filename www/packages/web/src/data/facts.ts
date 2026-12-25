import { release } from "./release";

export const needs = [
	`A ${release.requirements}`,
	"For dictation, any graphics chip (built-in ones work fine) and at least 8 GB of memory",
	"For the phone, the mars-link app, which the laptop gives your phone. Android only, for now",
];

export const testedOn: { text: string; notYet?: boolean }[] = [
	{ text: "Intel graphics" },
	{ text: "AMD graphics" },
	{ text: "NVIDIA graphics" },
	{ text: "QEMU virtual machines" },
	{ text: "VirtualBox: doesn't work yet", notYet: true },
];

export const madeOf = [
	"Arch Linux and Hyprland",
	"A core in Rust, the interface in Qt Quick",
	`${release.licence}, all of it`,
];

export const sendsHome = "Nothing. Mars has no telemetry and no accounts.";

export const talksTo: [string, string][] = [
	[
		"Arch Linux",
		"Packages and updates, the Arch news shown before an update, and AUR packages you look for",
	],
	["Mars's package server", "Mars's own packages and their updates"],
	[
		"GitHub",
		"The Store's list of apps, icon updates once a week, and extras you choose to download",
	],
	[
		"Hugging Face",
		"AI models, like the wallpaper depth model (99 MB), downloaded once",
	],
	["PyPI", "The Python packages dictation runs on, installed once"],
	[
		"nmcheck.gnome.org",
		"When you join a network, to see if it has a sign-in page",
	],
	[
		"LRCLIB and NetEase Cloud Music",
		"Lyrics for what's playing: they get the song's title and artist",
	],
	["SponsorBlock", "Skips the non-music parts of YouTube music videos"],
	["YouTube and Spotify image servers", "Cover art for what's playing"],
	["Flathub", "Only IF you browse the Store: app pictures"],
	["Google Translate", "Only IF you ask for a translation"],
	["dictionaryapi.dev", "Only IF you ask the launcher to define a word"],
	[
		"FloatRates, currency-api, jsDelivr and MyCurrency",
		"Only IF you convert currency in the calculator",
	],
	["Google's emoji server", "Only IF you mix two emoji into a sticker"],
	["OpenStreetMap", "Places shared in your messages (IF you use the inbox)"],
	["Calendars you add", "Only IF you subscribe to one"],
	["Mozilla Add-ons", "Two browser extensions, when the browser is set up"],
	["Cloudflare", "Only IF you turn on WARP"],
];
