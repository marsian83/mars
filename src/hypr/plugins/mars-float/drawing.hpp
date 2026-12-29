#pragma once
#include "common.hpp"
#include "mars_hypr/pass_elements.hpp"

namespace mars_float {

    template <typename Fn>
    void drawGuarded(const char* where, Fn&& fn) {
        mars_hypr::whileDrawing([&] { guarded(where, std::forward<Fn>(fn)); });
    }

    Vector2D drawnOffset(const PHLWINDOW& w);
    CBox     drawnBox(const PHLWINDOW& w);

}
