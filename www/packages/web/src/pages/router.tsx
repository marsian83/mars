import { lazy, Suspense } from "react";
import { BrowserRouter, Navigate, Route, Routes } from "react-router-dom";
import { LandingPage } from "./landing/LandingPage";

const HeroMockupsPage = lazy(() => import("./mockups/HeroMockupsPage"));

export default function Router() {
	return (
		<BrowserRouter>
			<Suspense fallback={null}>
				<Routes>
					<Route path="/" element={<LandingPage />} />
					<Route path="/mockups/:direction" element={<HeroMockupsPage />} />
					<Route path="*" element={<Navigate to="/" replace />} />
				</Routes>
			</Suspense>
		</BrowserRouter>
	);
}
