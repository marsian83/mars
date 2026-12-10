// Follows the fingers: turns finger travel into workspace preview offsets and measures the release velocity.
#pragma once
#include "common.hpp"

namespace mars_swipe {

double releaseVelocity(uint32_t endTime);
double releasePagesPerS(const ITrackpadGesture::STrackpadGestureEnd& e);
uint32_t releaseTime(const ITrackpadGesture::STrackpadGestureEnd& e);
void record(double step, uint32_t timeUs);
void drive(double step, uint32_t timeUs);
void follow(double step, uint32_t timeUs);

}
