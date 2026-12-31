#include "edge_drag.hpp"
#include "halves.hpp"
#include "keys.hpp"
#include "modes.hpp"
#include "outline.hpp"
#include "mars_hypr/reach.hpp"
#include "mars_hypr/release_speed.hpp"

#include <hyprland/src/managers/input/InputManager.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#include <chrono>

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

        using Clock = std::chrono::steady_clock;
        using outline::eWhich;

        constexpr double SIDE_REACH_PX  = 24;
        constexpr double HINT_REACH_PX  = 90;
        constexpr double HINT_TOP_PX    = 48;
        constexpr double HINT_DEPTH_PX  = 40;
        constexpr double SLIVER_LONG_PX = 360;
        constexpr double SLIVER_WIDE_PX = 600;
        constexpr double SLIVER_OFF_PX  = 24;
        constexpr double PASSING_SPEED  = 900;
        constexpr double TAKEN_OUT_PX   = 8;
        constexpr double TOP_KEPT_PX    = 20;
        constexpr auto   ASKED_FOR      = std::chrono::milliseconds(120);
        constexpr auto   LOOK_AGAIN     = std::chrono::milliseconds(40);

        struct SGround {
            PHLMONITOR   monitor;
            PHLWORKSPACE workspace;
        };

        struct SDrag {
            PHLWINDOWREF             window;
            CBox                     home;
            Vector2D                 homeOrigin;
            Vector2D                 pointer;
            PHLMONITORREF            monitor;
            std::optional<Wish>      wish;
            bool                     showing    = false;
            bool                     dismissed  = false;
            bool                     inHalf     = false;
            mars_hypr::CReleaseSpeed speed;
        };

        std::optional<SDrag> g_drag;
        SP<CEventLoopTimer>  g_asked;

        double seconds() {
            return std::chrono::duration<double>(Clock::now().time_since_epoch()).count();
        }

        std::optional<SGround> groundUnder(const Vector2D& pointer) {
            const auto MONITOR = State::monitorState()->query().vec(pointer).run();
            const auto WS      = MONITOR && !MONITOR->m_activeSpecialWorkspace ? MONITOR->m_activeWorkspace : nullptr;
            if (!WS || !WS->space() || modeOf(WS) != eMode::FLOATING)
                return std::nullopt;
            return SGround{.monitor = MONITOR, .workspace = WS};
        }

        std::optional<Wish> wishNear(const SGround& ground, const Vector2D& pointer, double reach, double topReach) {
            return wishAt(pointer, ground.monitor->logicalBox(), ground.monitor->logicalBoxMinusReserved(), reach, topReach);
        }

        CBox boxOfWish(const PHLWINDOW& w, const SGround& ground, const Wish& wish) {
            if (const auto* PART = std::get_if<SPart>(&wish))
                return halves::boxFor(w, ground.workspace, *PART, halves::splitOn(ground.workspace));
            return ground.workspace->space()->workArea(true);
        }

        // The strip of the edge under the pointer, `depth` into the screen: where the outline grows from.
        CBox sliverOf(const SGround& ground, const Wish& wish, const Vector2D& pointer, double depth) {
            const CBox SCREEN = ground.monitor->logicalBox();
            const CBox AREA   = ground.workspace->space()->workArea(true);
            const auto ALONG  = [](double at, double length, double from, double room) { return std::clamp(at - length / 2, from, std::max(from, from + room - length)); };
            const auto* PART  = std::get_if<SPart>(&wish);
            if (!PART)
                return {ALONG(pointer.x, SLIVER_WIDE_PX, AREA.x, AREA.w), AREA.y - SLIVER_OFF_PX, SLIVER_WIDE_PX, SLIVER_OFF_PX + depth};
            const double LENGTH = PART->rows == eRows::BOTH ? SLIVER_LONG_PX : AREA.h / 4;
            const double TOP    = PART->rows == eRows::TOP ? AREA.y : PART->rows == eRows::BOTTOM ? AREA.y + AREA.h - LENGTH : ALONG(pointer.y, LENGTH, AREA.y, AREA.h);
            const double LEFT   = PART->side == eSide::LEFT ? SCREEN.x - SLIVER_OFF_PX : SCREEN.x + SCREEN.w - depth;
            return {LEFT, TOP, SLIVER_OFF_PX + depth, LENGTH};
        }

        void showAt(const PHLWINDOW& w, const SGround& ground, const CBox& box, const std::optional<CBox>& from) {
            const auto PLACE = outline::placeLike(w, ground.monitor, box);
            if (from && !outline::shown(eWhich::WINDOW)) {
                auto start = PLACE;
                start.box  = *from;
                outline::startFrom(eWhich::WINDOW, start);
            }
            outline::moveTo(eWhich::WINDOW, PLACE);
        }

        void showWish(const PHLWINDOW& w, const SGround& ground) {
            showAt(w, ground, boxOfWish(w, ground, *g_drag->wish), sliverOf(ground, *g_drag->wish, g_drag->pointer, 0));
            g_drag->showing = true;
        }

        double nearness(const SGround& ground, const Wish& wish, const Vector2D& pointer) {
            const CBox   SCREEN = ground.monitor->logicalBox();
            const auto*  PART   = std::get_if<SPart>(&wish);
            const double AWAY   = !PART ? (pointer.y - ground.monitor->logicalBoxMinusReserved().y) / HINT_TOP_PX :
                PART->side == eSide::LEFT ? (pointer.x - SCREEN.x) / HINT_REACH_PX :
                                            (SCREEN.x + SCREEN.w - pointer.x) / HINT_REACH_PX;
            return 1 - std::clamp(AWAY, 0.0, 1.0);
        }

        // Near an edge the outline peeps out of it, further the nearer the pointer is.
        void hint(const PHLWINDOW& w, const SGround& ground) {
            const auto NEAR = wishNear(ground, g_drag->pointer, HINT_REACH_PX, HINT_TOP_PX);
            if (!NEAR) {
                outline::hide(eWhich::WINDOW);
                return;
            }
            const double CLOSE = nearness(ground, *NEAR, g_drag->pointer);
            showAt(w, ground, sliverOf(ground, *NEAR, g_drag->pointer, CLOSE * CLOSE * HINT_DEPTH_PX), sliverOf(ground, *NEAR, g_drag->pointer, 0));
        }

        void askNothing() {
            g_drag->wish.reset();
            g_drag->showing = false;
            outline::hide(eWhich::WINDOW);
        }

        void follow(const PHLWINDOW& w) {
            const auto GROUND = cfg.edges->value() && !g_drag->dismissed && !isPinned(w) ? groundUnder(g_drag->pointer) : std::nullopt;
            if (!GROUND) {
                askNothing();
                return;
            }
            const auto WISH        = wishNear(*GROUND, g_drag->pointer, SIDE_REACH_PX, 0);
            const bool SAME_SCREEN = std::exchange(g_drag->monitor, GROUND->monitor) == GROUND->monitor;
            if (!SAME_SCREEN)
                outline::hide(eWhich::WINDOW);
            if (!WISH) {
                g_drag->wish.reset();
                g_drag->showing = false;
                hint(w, *GROUND);
                return;
            }
            if (g_drag->wish == WISH && SAME_SCREEN)
                return;
            g_drag->wish = WISH;
            if (g_drag->showing && SAME_SCREEN)
                showWish(w, *GROUND);
            else {
                g_drag->showing = false;
                g_asked->updateTimeout(ASKED_FOR);
            }
        }

        // Someone on the way past an edge, to another screen perhaps, is not asking for it.
        void onAsked() {
            const auto W = g_drag ? g_drag->window.lock() : nullptr;
            if (!W || !g_drag->wish || g_drag->showing)
                return;
            if (g_drag->speed.at(seconds()).length() > PASSING_SPEED) {
                g_asked->updateTimeout(LOOK_AGAIN);
                return;
            }
            if (const auto GROUND = groundUnder(g_drag->pointer))
                showWish(W, *GROUND);
        }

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
            outline::drawUnder(w);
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

    void start() {
        if (g_asked)
            return;
        g_asked = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
            if (!g_broken)
                guarded("waiting at a screen edge", [] { onAsked(); });
        }, nullptr);
        g_pEventLoopManager->addTimer(g_asked);
    }

    void stop() {
        g_drag.reset();
        if (g_asked)
            g_pEventLoopManager->removeTimer(g_asked);
        g_asked.reset();
    }

    void moved(const PHLWINDOW& w) {
        if (!onFloatingWorkspace(w) || g_layoutManager->dragController()->draggingTiled()) {
            if (g_drag)
                askNothing();
            return;
        }
        const auto POINTER = g_pInputManager->getMouseCoordsInternal();
        if (!g_drag || g_drag->window != w)
            begin(w, POINTER);
        g_drag->pointer = POINTER;
        g_drag->speed.add({POINTER.x, POINTER.y}, seconds());
        if (g_drag->inHalf) {
            if (!movedOut(w))
                return;
            takeOut(w);
        }
        follow(w);
    }

    void letGo() {
        if (!g_drag)
            return;
        const auto DRAG = *std::exchange(g_drag, std::nullopt);
        outline::hide(eWhich::WINDOW);
        const auto W = DRAG.window.lock();
        if (!W || !W->mapped() || !W->layoutTarget())
            return;
        if (DRAG.inHalf) {
            halves::giveAgain(W);
            return;
        }
        const auto GROUND = DRAG.showing && DRAG.wish ? groundUnder(DRAG.pointer) : std::nullopt;
        if (GROUND)
            give(W, *DRAG.wish, DRAG.home.copy().translate(GROUND->monitor->m_position - DRAG.homeOrigin), GROUND->workspace);
    }

    void forget(const PHLWINDOW& w) {
        if (!g_drag || g_drag->window != w)
            return;
        g_drag.reset();
        outline::hide(eWhich::WINDOW);
    }

    // Any key ends a drag, and Hyprland hears it after this.
    void onKey(const IKeyboard::SKeyEvent& e) {
        if (!g_drag || e.state != WL_KEYBOARD_KEY_STATE_PRESSED || keys::symbolOf(e.keycode) != XKB_KEY_Escape)
            return;
        g_drag->dismissed = true;
        askNothing();
    }

}
