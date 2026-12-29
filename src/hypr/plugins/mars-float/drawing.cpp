#include "drawing.hpp"

#include <hyprland/src/desktop/view/window/WindowPresentation.hpp>
#include <hyprland/src/render/WindowRenderPresentation.hpp>

namespace mars_float {

    Vector2D drawnOffset(const PHLWINDOW& w) {
        const auto PRESENTATION = w->presentation().renderPresentation();
        return PRESENTATION.floatingOffset + PRESENTATION.workspaceOffset;
    }

    CBox drawnBox(const PHLWINDOW& w) {
        return w->getWindowMainSurfaceBox().translate(drawnOffset(w));
    }

}
