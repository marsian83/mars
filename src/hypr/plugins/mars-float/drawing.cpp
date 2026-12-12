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

    void dropQueuedElements(std::initializer_list<const char*> names) {
        if (!g_pHyprRenderer || g_elementsDrawing > 0)
            return;
        auto& ctx = g_pHyprRenderer->context();
        for (const char* name : names) {
            ctx.m_pass.removeAllOfType(name);
            if (ctx.m_currentPass)
                ctx.m_currentPass->removeAllOfType(name);
        }
    }

}
