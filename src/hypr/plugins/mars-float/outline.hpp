// The outline of the place a window will take: it stretches out of a screen edge or the window,
// slides to another place, and can say whose place it is. Two of them, for a window and its neighbour.
#pragma once
#include "common.hpp"

namespace mars_float::outline {

    enum class eWhich : uint8_t {
        WINDOW,
        NEIGHBOUR,
    };

    struct SPlace {
        PHLMONITORREF monitor;
        CBox          box;
        float         radius = 0;
        float         power  = 2;
    };

    SPlace placeLike(const PHLWINDOW& w, const PHLMONITOR& monitor, const CBox& box);

    SPlace placeOn(const PHLMONITOR& monitor, const CBox& box);

    bool   shown(eWhich which);
    void   startFrom(eWhich which, const SPlace& place);
    void   moveTo(eWhich which, const SPlace& place);
    void   name(eWhich which, const std::string& text);
    void   hide(eWhich which);
    void   hideAll();
    void   drawUnder(const PHLWINDOW& w);
    void   stop();

}
