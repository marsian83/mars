type Iso = { url: string; size: string };

const iso: Iso | null = null;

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
