export type Group = { name: string; items: string[] };

export const everything: Group[] = [
	{
		name: "Desktop",
		items: [
			"Pinch with four fingers for the overview; spread to zoom into a workspace",
			"Workspaces that follow your fingers, caught mid-flight",
			"Window edges that bend the desktop behind them, like glass",
			"Wallpapers with depth, worked out on your machine",
			"Tiling, scrolling or floating, chosen per workspace",
			"A dock for floating desks; windows minimize into their icon",
			"A bar you rearrange by dragging",
			"The lock screen is the login; the clock glides into the bar",
			"If the desktop crashes, it comes back locked",
			"Shake the pointer to find it",
		],
	},
	{
		name: "Launcher",
		items: [
			"Timers, alarms and reminders in plain words",
			"It says the time back before it sets one",
			"Apps, windows, projects, settings and devices from one box",
			"Sums, colours and symbols as you type",
		],
	},
	{
		name: "Store",
		items: [
			"Arch and the AUR, with pictures",
			"A new front page every day",
			"Eight categories, sorted by what Arch people use",
			"Other versions of an app, side by side",
			"The plan before the password",
			"Update all, the one safe way on Arch",
			"AUR builds run in a throwaway sandbox",
		],
	},
	{
		name: "Files",
		items: [
			"Quick Look on Space",
			"Archives open as folders",
			"Photo details from EXIF",
			"Columns view",
			"Rename many, undone in one step",
			"Pictures and PDFs in one viewer",
		],
	},
	{
		name: "Phone",
		items: [
			"The pointer crosses onto your phone",
			"Drag a window onto a tablet",
			"The phone's camera as the laptop's webcam",
			"The phone's speaker as one more speaker",
			"Files between phone and laptop",
		],
	},
	{
		name: "Built in",
		items: [
			"Inbox: WhatsApp, Telegram, Slack and Gmail, calls included",
			"Dictation that stays on the laptop",
			"Circle to search, translate or scan",
			"Lyrics that find their own timing and light up word by word",
			"A calendar and a clipboard history",
			"An emoji picker that only offers what your font can draw",
		],
	},
	{
		name: "Calculator",
		items: [
			"Three arrangements for tall, wide and large windows",
			"Units, matrices and equations",
			"The expression drawn back as real maths while you type",
			"Variables kept across restarts",
		],
	},
	{
		name: "Look",
		items: [
			"Sixteen colour schemes, reaching every app",
			"Wallpaper collections for each scheme, others recoloured to match",
			"One text size for the whole system, in five steps",
			"Pointer themes, with your own colours",
			"About thirty key sound themes",
		],
	},
	{
		name: "Screens and sound",
		items: [
			"HDR, VRR and 10-bit, per screen",
			"Night light from your time zone",
			"An equaliser",
			"Exposure, shadows and noise reduction for the webcam",
			"Camera off means black, not frozen",
		],
	},
	{
		name: "Power",
		items: [
			"A charge limit to spare the battery",
			"Hibernate after a while asleep",
			"Lid closed with a screen attached keeps working",
			"Says what kept it from sleeping",
			"Stay Awake, as a cup of coffee",
		],
	},
	{
		name: "System",
		items: [
			"The bar shows what is using your camera, microphone or screen",
			"A firewall with plain switches",
			"Try a graphics driver, and go back if it's worse",
			"VPN with a kill switch",
			"Hotspot passes for guests",
			"Fingerprint sign-in",
			"Game mode: notifications wait, key sounds stop",
			"Every shortcut rebindable, each with a looping demo",
			"Nothing running as you becomes root without your password",
		],
	},
];
