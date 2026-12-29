#pragma once
// Drawing of the cards: icon raster, letter tile, caption, glass and border passes.
#include "cards.hpp"

#include <functional>

namespace mars_hyprskeleton {

struct SInside {
    CBox   box;
    double alpha  = 1;
    double radius = 0;
    double power  = 2;
};

// The card within its border, as it is drawn: what its window's own surface will fill.
SInside insideOf(const SCard& c, const Time::steady_tp& now);
SP<Hyprgraphics::CCairoSurface> rasterIcon(const std::string& path, double scale);
std::string firstLetter(const std::string& name);
void drawWithCards(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& ws, Render::eSceneMode mode, const std::function<void()>& drawWindows);
void drawAroundWindow(const Event::SRenderStageEvent& e);

}
