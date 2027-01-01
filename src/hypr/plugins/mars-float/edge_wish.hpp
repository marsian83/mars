// What the pointer asks for while something is dragged, a window or an app out of the dock: a corner a
// quarter, the rest of a side a half, the bar the whole screen. The outline shows it before it is let go.
#pragma once
#include "common.hpp"
#include "part.hpp"

namespace mars_float::edge_wish {

    struct SGround {
        PHLMONITOR   monitor;
        PHLWORKSPACE workspace;
    };

    struct SAnswer {
        SGround ground;
        Wish    wish;
    };

    void                   start();
    void                   stop();
    void                   begin(const PHLWINDOW& w);
    void                   follow(const Vector2D& pointer);
    void                   nothing();
    void                   dismiss();
    std::optional<SAnswer> answer();
    void                   end();
    CBox                   boxOf(const SGround& ground, const Wish& wish, const PHLWINDOW& w);

}
