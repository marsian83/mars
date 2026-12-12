import { Suspense } from "react";
import { BrowserRouter, Navigate, Route, Routes } from "react-router-dom";
import { LandingPage } from "./landing/LandingPage";

export function Pages() {
	return (
		<Suspense fallback={null}>
			<Routes>
				<Route path="/" element={<LandingPage />} />
				<Route path="*" element={<Navigate to="/" replace />} />
			</Routes>
		</Suspense>
	);
}

export default function Router() {
	return (
		<BrowserRouter>
			<Pages />
		</BrowserRouter>
	);
}
