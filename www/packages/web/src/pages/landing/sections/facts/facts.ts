import { release } from "../../../../lib/release";

export const needs = [
	`A ${release.requirements}`,
	"For dictation, a graphics chip and 8 GB of memory",
	"For the phone, an Android phone",
];

export const testedOn: { text: string; notYet?: boolean }[] = [
	{ text: "A Samsung Galaxy Book5 Pro, every day" },
	{ text: "An older Intel laptop" },
	{ text: "A QEMU virtual machine" },
	{ text: "VirtualBox: doesn't work yet", notYet: true },
	{
		text: "AMD and NVIDIA graphics: written for, not yet proven on real hardware",
		notYet: true,
	},
];

export const madeOf = [
	"Arch Linux and Hyprland",
	"A core in Rust, the interface in Qt Quick",
	`${release.licence}, all of it`,
];

export const sendsHome = "Nothing. There is no telemetry and no account.";

export const talksTo: [string, string][] = [
	["Arch Linux mirrors and the AUR", "Packages and updates"],
	["GitHub", "Wallpaper collections and sound themes"],
	["Hugging Face", "The depth model for wallpapers, downloaded once"],
	["Google Translate", "Only when you ask for a translation"],
	["dictionaryapi.dev", "Only when you ask the launcher to define a word"],
	["OpenStreetMap", "Places shared in your messages"],
	["Cloudflare", "Only if you turn on WARP"],
];
