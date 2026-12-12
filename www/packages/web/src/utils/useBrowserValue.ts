import { useSyncExternalStore } from "react";

const never = () => () => {};

export function useBrowserValue<T extends string | number | boolean | null>(
	read: () => T,
	prerendered: T,
): T {
	return useSyncExternalStore(never, read, () => prerendered);
}

const yes = () => true;

export function useInBrowser() {
	return useBrowserValue(yes, false);
}
