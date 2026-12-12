import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import { StaticRouter } from "react-router-dom";
import { Pages } from "./pages/router";

export { llmsFullText, llmsText } from "./seo/llms";
export { sitemap } from "./seo/sitemap";
export { structuredData } from "./seo/structuredData";

export function renderPage(path: string) {
	return renderToString(
		<StrictMode>
			<StaticRouter location={path}>
				<Pages />
			</StaticRouter>
		</StrictMode>,
	);
}
