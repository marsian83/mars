import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "./assets/fonts";
import "./assets/styles/globals.css";
import Router from "./pages/router";

const firstPaintFaces = [
	'640 1em "Geist Variable"',
	'400 1em "Geist Variable"',
	'500 1em "Geist Variable"',
	'400 1em "Geist Mono Variable"',
];
const fontBudgetMs = 900;

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");
const mount = root;

Promise.race([
	Promise.all(firstPaintFaces.map((face) => document.fonts.load(face))),
	new Promise((resolve) => setTimeout(resolve, fontBudgetMs)),
])
	.catch(() => {})
	.then(() => {
		createRoot(mount).render(
			<StrictMode>
				<Router />
			</StrictMode>,
		);
	});
