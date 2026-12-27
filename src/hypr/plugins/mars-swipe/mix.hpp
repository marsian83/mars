// Draws one workspace mixed into the finished picture of another.
#pragma once
#include "common.hpp"

#include <hyprland/src/render/Framebuffer.hpp>

namespace mars_swipe {

// False on a Hyprland this wasn't checked on (the Makefile's MIX_CHECKED_ON): some of what it uses would then draw
// something wrong without any error.
bool mixes();

// `shown` is how much of `other` is seen; no `other` is a new, empty workspace. Nothing is drawn if it answers false.
bool drawMix(Render::CRenderContext& ctx, const PHLMONITOR& mon, const PHLWORKSPACE& other, double shown, SP<Render::IFramebuffer>& picture);

}
