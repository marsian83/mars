import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

function tryInBrowser(): Plugin {
	const rewrite = (url: string | undefined) =>
		url === "/try" || url?.startsWith("/try/?") || url === "/try/"
			? url.replace(/^\/try\/?/, "/try/index.html")
			: url;
	return {
		name: "try-in-browser",
		configureServer(server) {
			server.middlewares.use((req, _res, next) => {
				req.url = rewrite(req.url);
				next();
			});
		},
		configurePreviewServer(server) {
			server.middlewares.use((req, _res, next) => {
				req.url = rewrite(req.url);
				next();
			});
		},
	};
}

export default defineConfig(({ isSsrBuild }) => ({
	server: { port: 3040, host: true },
	publicDir: isSsrBuild ? false : "public",
	plugins: [tryInBrowser(), react(), tailwindcss()],
}));
