import { useEffect, useState } from "react";

export function useFontReady(font: string) {
	const [ready, setReady] = useState(() => document.fonts.check(font));

	useEffect(() => {
		if (ready) return;
		let live = true;
		document.fonts.load(font).then(() => {
			if (live) setReady(true);
		});
		return () => {
			live = false;
		};
	}, [font, ready]);

	return ready;
}
