type Iso = { url: string; size: string; sha256Url: string };

const iso: Iso | null = {
	url: "https://iso.getmars.dev/mars-2026.12.12-93bc21c973c8-x86_64.iso",
	sha256Url: "https://iso.getmars.dev/mars-2026.12.12-93bc21c973c8-x86_64.iso.sha256",
	size: "2.5 GB",
};

export const release: {
	version: string;
	requirements: string;
	licence: string;
	iso: Iso | null;
	tryUrl: string;
	repoUrl: string;
	issuesUrl: string;
} = {
	version: "1.0 Beta",
	requirements: "64-bit PC with UEFI",
	licence: "GPL-3.0",
	iso,
	tryUrl: "/try/",
	repoUrl: "https://github.com/marsian83/mars",
	issuesUrl: "https://github.com/marsian83/mars/issues",
};
