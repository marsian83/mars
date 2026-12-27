// The workspace swipe while Reduce motion is on: both workspaces stay in place and one fades into the other under the fingers.
#pragma once
#include "common.hpp"

#include <optional>

namespace mars_swipe {

// `shown` is how much of `other` is seen over `active`: 0 is none, 1 is all of it. No `other` is a new, empty workspace.
struct SFade {
    PHLWORKSPACE active;
    PHLWORKSPACE other;
    int          side  = 0;
    double       shown = 0;
};

double fadeShown(const CUnifiedWorkspaceSwipeGesture& uni);
void fadeFollow(CUnifiedWorkspaceSwipeGesture& uni);
void fadeFrom(CUnifiedWorkspaceSwipeGesture& uni, const SFade& fade);
void fadeLand(const SFade& fade, double speed);
std::optional<SFade> fadeCatch(const PHLWORKSPACE& active);
void fadeStop();
void fadeExit();

}
