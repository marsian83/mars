// What a workspace's mode does to one window: float it where it was tiled, float and place it when it
// arrives, tile it again when it leaves, and remember where it sat.
#pragma once
#include "common.hpp"

namespace mars_float {

    enum class eArrival : uint8_t {
        PLACED,
        IN_PLACE,
    };

    void floatInPlace(const std::vector<PHLWINDOW>& windows);
    void tileAgain(const PHLWINDOW& w);
    void placeOpened(const PHLWINDOW& w);
    void settle(const PHLWINDOW& w, eArrival how);
    void rememberPlace(const PHLWINDOW& w);
    void tileStrays();
    PHLWINDOW windowUnder(const Vector2D& pos);

}
