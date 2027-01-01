#pragma once
// A card held by the person's own window move or resize bind, and the window that opens under that hand.
#include "cards.hpp"
#include "mars_hypr/float_place.hpp"
#include "mars_hypr/open_place.hpp"

#include <hyprland/src/layout/supplementary/DragController.hpp>

namespace mars_hyprskeleton {

using mars_hypr::float_place::PLACED_BY_HAND_TAG;

struct SGrip {
    WP<SCard>           card;
    eMouseBindMode      mode   = MBIND_INVALID;
    Layout::eRectCorner corner = Layout::CORNER_NONE;
    Vector2D            grabbedAt;
    CBox                grabbed;
    Vector2D            steppedAt;
    Time::steady_tp     stepped;
    PHLWORKSPACEREF     refusedBy = {};
};

inline std::optional<SGrip>             g_grip;
inline CHyprSignalListener              g_gripMotion;
inline UP<SEventLoopDoLaterLock>        g_gripTidy;

Config::Actions::ActionResult onMouseAction(const std::string& action);
bool inHand(const SP<SCard>& card);
void letCardGo();
void forgetGrip();
std::string opensInTag(const SCard& c);
Vector2D windowSizeFrom(const SCard& card, Desktop::View::CWindow& w);
void openAsLeft(const PHLWINDOW& w);
void followHandedOver();

}
