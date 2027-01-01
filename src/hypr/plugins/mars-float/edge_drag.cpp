#include "edge_drag.hpp"
#include "edge_wish.hpp"
#include "halves.hpp"
#include "keys.hpp"
#include "modes.hpp"
#include "mars_hypr/reach.hpp"

#include <hyprland/src/managers/input/InputManager.hpp>

namespace mars_float {
    using DragController = Layout::Supplementary::CDragStateController;
    using SDragHotspot   = mars_hypr::SPrivate<struct DragHotspot, Vector2D DragController::*>;
    using SDragFrom      = mars_hypr::SPrivate<struct DragFrom, Vector2D DragController::*>;
    using SDragSize      = mars_hypr::SPrivate<struct DragSize, Vector2D DragController::*>;
}

template struct mars_hypr::SReach<mars_float::SDragHotspot, &mars_float::DragController::m_dragHotspot>;
template struct mars_hypr::SReach<mars_float::SDragFrom, &mars_float::DragController::m_beginDragPositionXY>;
template struct mars_hypr::SReach<mars_float::SDragSize, &mars_float::DragController::m_beginDragSizeXY>;

namespace mars_float::edge_drag {

    namespace {

        constexpr double TAKEN_OUT_PX = 8;
        constexpr double TOP_KEPT_PX  = 20;

        struct SDrag {
            PHLWINDOWREF window;
            CBox         home;
            Vector2D     homeOrigin;
            Vector2D     pointer;
            bool         inHalf = false;
        };

        std::optional<SDrag> g_drag;

        void takeOut(const PHLWINDOW& w) {
            const auto&    DRAG = g_layoutManager->dragController();
            const CBox     BOX  = goalBox(w);
            const Vector2D SIZE = g_drag->home.size();
            const Vector2D GRAB = g_drag->pointer - BOX.pos();
            const Vector2D HELD = {std::clamp(GRAB.x / std::max(BOX.w, 1.0), 0.0, 1.0) * SIZE.x, std::clamp(GRAB.y, 0.0, std::max(SIZE.y - TOP_KEPT_PX, 0.0))};

            (*DRAG).*reach(SDragHotspot{}) = HELD;
            (*DRAG).*reach(SDragSize{})    = SIZE;
            halves::forget(w);
            w->layoutTarget()->setPositionGlobal(CBox{(g_drag->pointer - HELD).round(), SIZE});
            w->layoutTarget()->warpPositionSize();
            g_drag->inHalf = false;
        }

        void begin(const PHLWINDOW& w, const Vector2D& pointer) {
            const auto& DRAG = g_layoutManager->dragController();
            const auto  HOME = halves::homeOf(w);
            g_drag.emplace();
            g_drag->window  = w;
            g_drag->pointer = pointer;
            g_drag->inHalf  = HOME.has_value();
            g_drag->home    = HOME.value_or(CBox{(*DRAG).*reach(SDragFrom{}), (*DRAG).*reach(SDragSize{})});
            if (const auto MONITOR = w->m_workspace->m_monitor.lock())
                g_drag->homeOrigin = MONITOR->m_position;
            edge_wish::begin(w);
        }

        bool movedOut(const PHLWINDOW& w) {
            const auto& DRAG = g_layoutManager->dragController();
            return goalBox(w).pos().distance((*DRAG).*reach(SDragFrom{})) >= TAKEN_OUT_PX;
        }

        void give(const PHLWINDOW& w, const Wish& wish, const CBox& home, const PHLWORKSPACE& ws) {
            if (w->m_workspace != ws)
                w->layoutTarget()->assignToSpace(ws->space());
            if (const auto* PART = std::get_if<SPart>(&wish)) {
                halves::put(w, *PART, halves::splitOn(ws), home);
                return;
            }
            g_layoutManager->setTargetGeom(home, w->layoutTarget());
            setFilled(w, true);
        }

    }

    void stop() {
        g_drag.reset();
    }

    void moved(const PHLWINDOW& w) {
        if (!onFloatingWorkspace(w) || g_layoutManager->dragController()->draggingTiled()) {
            if (g_drag)
                edge_wish::nothing();
            return;
        }
        const auto POINTER = g_pInputManager->getMouseCoordsInternal();
        if (!g_drag || g_drag->window != w)
            begin(w, POINTER);
        g_drag->pointer = POINTER;
        if (g_drag->inHalf) {
            if (!movedOut(w))
                return;
            takeOut(w);
        }
        if (isPinned(w))
            edge_wish::nothing();
        else
            edge_wish::follow(POINTER);
    }

    void letGo() {
        if (!g_drag)
            return;
        const auto DRAG   = *std::exchange(g_drag, std::nullopt);
        const auto ANSWER = edge_wish::answer();
        edge_wish::end();
        const auto W = DRAG.window.lock();
        if (!W || !W->mapped() || !W->layoutTarget())
            return;
        if (DRAG.inHalf) {
            halves::giveAgain(W);
            return;
        }
        if (ANSWER)
            give(W, ANSWER->wish, DRAG.home.copy().translate(ANSWER->ground.monitor->m_position - DRAG.homeOrigin), ANSWER->ground.workspace);
    }

    void forget(const PHLWINDOW& w) {
        if (!g_drag || g_drag->window != w)
            return;
        g_drag.reset();
        edge_wish::end();
    }

    // Any key ends a drag, and Hyprland hears it after this.
    void onKey(const IKeyboard::SKeyEvent& e) {
        if (g_drag && e.state == WL_KEYBOARD_KEY_STATE_PRESSED && keys::symbolOf(e.keycode) == XKB_KEY_Escape)
            edge_wish::dismiss();
    }

}
