// Scrolls a scrolling-layout workspace's strip of columns under the fingers and lands it on a column when they lift.
#pragma once
#include "common.hpp"

namespace mars_swipe {

bool stripBegin(CWorkspaceSwipeGesture* self, const ITrackpadGesture::STrackpadGestureBegin& e);
void stripFollow(double step);
void stripEnd(const ITrackpadGesture::STrackpadGestureEnd& e);
void stripStop();
void stripLandingStep(const PHLMONITOR& mon);

}
