#include "held_layer.hpp"

#include <hyprland/src/desktop/state/FocusState.hpp>
#include <hyprland/src/desktop/state/ViewState.hpp>
#include <hyprland/src/desktop/view/LayerSurface.hpp>
#include <hyprland/src/managers/SeatManager.hpp>

namespace mars_float::held_layer {

    namespace {

        WP<CWLSurfaceResource> g_held;
        uint32_t               g_button = 0;

        bool isLayer(const SP<CWLSurfaceResource>& surface) {
            return !!Desktop::viewState()->query().type(Desktop::View::VIEW_TYPE_LAYER_SURFACE).surface(surface).runLayer();
        }

        bool nothingFocused() {
            const auto FOCUSED = Desktop::focusState()->surface();
            return !FOCUSED || !FOCUSED->m_mapped;
        }

    }

    void onButton(const IPointer::SButtonEvent& e) {
        if (e.state == WL_POINTER_BUTTON_STATE_RELEASED) {
            if (e.button == g_button)
                letGo();
            return;
        }
        const auto UNDER = g_pSeatManager->m_state.pointerFocus.lock();
        if (!nothingFocused() || !UNDER || !isLayer(UNDER))
            return;
        g_held   = UNDER;
        g_button = e.button;
        Desktop::focusState()->rawSurfaceFocus(UNDER);
    }

    void onMove() {
        const auto HELD = g_held.lock();
        if (HELD && HELD->m_mapped && nothingFocused())
            Desktop::focusState()->rawSurfaceFocus(HELD);
    }

    void onLayerClosing() {
        const auto HELD = g_held.lock();
        if (HELD && Desktop::focusState()->surface() == HELD)
            Desktop::focusState()->rawSurfaceFocus(nullptr);
    }

    void letGo() {
        onLayerClosing();
        g_held.reset();
    }

}
