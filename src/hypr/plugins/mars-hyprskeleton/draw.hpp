#pragma once
// Drawing of the cards: icon raster, letter tile, caption, glass and border passes.
#include "common.hpp"

#include <functional>

namespace mars_hyprskeleton {

SP<Hyprgraphics::CCairoSurface> rasterIcon(const std::string& path, double scale);
std::string firstLetter(const std::string& name);
void drawWithCards(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& ws, Render::eSceneMode mode, const std::function<void()>& drawWindows);
void drawAroundWindow(const Event::SRenderStageEvent& e);

}
