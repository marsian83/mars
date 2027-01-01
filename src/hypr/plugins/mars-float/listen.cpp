#include "listen.hpp"
#include "aim.hpp"
#include "chooser.hpp"
#include "edge_drag.hpp"
#include "edge_wish.hpp"
#include "expected.hpp"
#include "filled.hpp"
#include "halves.hpp"
#include "held_layer.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "motion.hpp"
#include "outline.hpp"
#include "placement.hpp"
#include "screens.hpp"
#include "stacking.hpp"
#include "window_buttons.hpp"
#include "windows.hpp"

#include <hyprland/src/devices/Tablet.hpp>
#include <hyprland/src/managers/input/InputManager.hpp>

#include <concepts>

namespace mars_float {

    namespace {

        void doNow(const PHLWINDOW& w, eLater what) {
            switch (what) {
                case eLater::ARRIVED:
                    settle(w, eArrival::PLACED);
                    halves::giveAgain(w);
                    fitToScreen(w);
                    stackArrived(w);
                    break;
                case eLater::FULLSCREEN_CHANGED:
                    settle(w, eArrival::IN_PLACE);
                    fitToScreen(w);
                    restack(w);
                    break;
                case eLater::FLOATING_CHANGED:
                    settle(w, eArrival::IN_PLACE);
                    fitToScreen(w);
                    break;
                case eLater::PLACED_BY_HAND:
                    keepTopInReach(w);
                    placedByHand(w);
                    rememberPlace(w);
                    break;
                case eLater::SCREEN_CHANGED: fitToScreen(w); break;
                case eLater::FOCUSED_WHILE_MINIMIZED: moveFocusOffHidden(w); break;
                case eLater::LEFT: finishLeaving(w); break;
                case eLater::RESTORED_FILLED: fillAgain(w); break;
                case eLater::BROUGHT_FORWARD: bringForward(w); break;
                case eLater::RESTACK: restack(w); break;
            }
        }

        void runDue() {
            if (!g_listening)
                return;
            const auto DUE = std::move(g_listening->due);
            g_listening->due.clear();
            for (const auto& item : DUE) {
                if (g_broken || !g_listening)
                    return;
                if (const auto W = item.window.lock())
                    guarded("finishing a window change", [&] { doNow(W, item.what); });
            }
        }

        void unwatch(const PHLWINDOWREF& w) {
            std::erase_if(g_listening->watched, [&](const SWatched& entry) { return entry.window.expired() || entry.window == w; });
        }

        void onStateRequest(const PHLWINDOWREF& ref, const Desktop::View::SBackendStateRequest& request) {
            const auto W = ref.lock();
            if (W && request.fullscreen == false)
                onAppLeavesFullscreen(W);
            if (W && request.minimized)
                onAppMinimizes(W, *request.minimized);
        }

        void watch(const PHLWINDOW& w) {
            if (std::ranges::any_of(g_listening->watched, [&](const SWatched& entry) { return entry.window == w; }))
                return;
            g_listening->watched.push_back({
                .window       = w,
                .stateRequest = w->backend().m_events.stateRequest.listen([ref = PHLWINDOWREF{w}](const Desktop::View::SBackendStateRequest& request) {
                    if (!g_broken)
                        guarded("a minimize request", [&] { onStateRequest(ref, request); });
                }),
            });
        }

        void onOpened(const PHLWINDOW& w) {
            showReopened(w);
            watch(w);
            placeOpened(w);
            fitToScreen(w);
        }

        void onClosed(const PHLWINDOW& w) {
            chooser::cancelFor(w);
            edge_drag::forget(w);
            rememberPlace(w);
            halves::closed(w);
            forgetStep(w);
            forgetScreen(w);
            buttons::forget(w);
            forgetClosed(w);
            unwatch(w);
        }

        void onButton(const IPointer::SButtonEvent& e) {
            aim::onButton(e);
            held_layer::onButton(e);
            if (e.state == WL_POINTER_BUTTON_STATE_RELEASED)
                return;
            chooser::cancel();
            halves::dropMoved();
            stackPressed(g_pInputManager->getMouseCoordsInternal());
        }

        void onDragged() {
            const auto& DRAG     = g_layoutManager->dragController();
            const auto  TARGET   = DRAG->target();
            const auto  W        = TARGET ? TARGET->window() : nullptr;
            g_listening->dragged = W;
            g_listening->resized = W && DRAG->mode() != MBIND_MOVE;
            if (!W)
                return;
            if (g_listening->resized)
                halves::edgePulled(W);
            else
                edge_drag::moved(W);
        }

        void onDragEnded() {
            const auto W = std::exchange(g_listening->dragged, {}).lock();
            edge_drag::letGo();
            if (g_listening->resized && W && W->layoutTarget())
                halves::edgeLetGo(W);
            later(W, eLater::PLACED_BY_HAND);
        }

        template <typename Fn>
        auto when(const char* where, Fn fn) {
            return [where, fn]<typename... Args>(Args&&... args) -> void
                requires std::invocable<const Fn&, Args&...>
            {
                if (!g_broken)
                    guarded(where, [&] { fn(args...); });
            };
        }

        void listenToEvents(std::vector<CHyprSignalListener>& events) {
            auto& bus = Event::bus()->m_events;
            events.push_back(bus.window.create.listen(when("a window being made", [](PHLWINDOW w) { expectFloating(w); })));
            events.push_back(bus.window.openEarly.listen(when("a window about to open", [](PHLWINDOW w) { confirmFloating(w); })));
            events.push_back(bus.window.open.listen(when("a window opening", [](PHLWINDOW w) {
                openingNow(w);
                onOpened(w);
            })));
            events.push_back(bus.window.openLate.listen(when("a window that opened", [](PHLWINDOW) { openingNow(nullptr); })));
            events.push_back(bus.window.close.listen(when("a window closing", [](PHLWINDOW w) { onClosed(w); })));
            events.push_back(bus.window.destroy.listen(when("a window going away", [](PHLWINDOWREF w) { unwatch(w); })));
            events.push_back(bus.window.moveToWorkspace.listen(when("a window moving", [](PHLWINDOW w, PHLWORKSPACE) {
                chooser::cancelFor(w);
                leaveScreen(w);
                later(w, eLater::ARRIVED);
            })));
            events.push_back(bus.window.fullscreen.listen(when("a fullscreen change", [](PHLWINDOW w) { later(w, eLater::FULLSCREEN_CHANGED); })));
            events.push_back(bus.window.floating.listen(when("a floating change", [](PHLWINDOW w) { later(w, eLater::FLOATING_CHANGED); })));
            events.push_back(bus.window.urgent.listen(when("an activation", [](PHLWINDOW w) { onActivated(w); })));
            events.push_back(bus.window.active.listen(when("a focus change", [](PHLWINDOW w, Desktop::eFocusReason reason) {
                chooser::cancelUnless(w);
                onFocused(w, reason);
                stackFocused(w, reason);
            })));
            events.push_back(bus.window.minimize.listen(when("a minimize request", [](PHLWINDOW w, bool minimized) {
                if (w)
                    setMinimized(w, minimized);
            })));
            events.push_back(bus.input.mouse.button.listen(when("a mouse button", [](IPointer::SButtonEvent e, Event::SCallbackInfo& info) {
                onButton(e);
                info.cancelled |= buttons::onButton(e);
            })));
            auto& drag = g_layoutManager->dragController()->m_events;
            events.push_back(drag.motion.listen(when("a drag", [] { onDragged(); })));
            events.push_back(drag.ended.listen(when("a drag ending", [] { onDragEnded(); })));
            events.push_back(bus.input.mouse.move.listen(when("pointer motion", [](Vector2D pos, Event::SCallbackInfo& info) {
                held_layer::onMove();
                aim::onMove(pos);
                info.cancelled |= buttons::onMove(pos);
            })));
            events.push_back(bus.input.touch.down.listen(when("a touch", [](ITouch::SDownEvent e, Event::SCallbackInfo&) { stackTouched(e); })));
            events.push_back(bus.input.tablet.tip.listen(when("a pen tip", [](CTablet::STipEvent e, Event::SCallbackInfo&) {
                if (e.in)
                    stackPressed(g_pInputManager->getMouseCoordsInternal());
            })));
            events.push_back(bus.input.keyboard.key.listen(when("a key", [](IKeyboard::SKeyEvent e, Event::SCallbackInfo& info) {
                buttons::onKey(e);
                edge_drag::onKey(e);
                info.cancelled |= aim::onKey(e);
                info.cancelled |= chooser::onKey(e);
            })));
            events.push_back(bus.monitor.layoutChanged.listen(when("a screen change", [] { fitEveryWindowLater(); })));
            events.push_back(bus.workspace.moveToMonitor.listen(when("a workspace changing screens", [](PHLWORKSPACE, PHLMONITOR) { fitEveryWindowLater(); })));
            events.push_back(bus.layer.opened.listen(when("a bar or the dock opening", [](PHLLS) { fitPushedLater(); })));
            events.push_back(bus.layer.closed.listen(when("a bar or the dock closing", [](PHLLS) {
                held_layer::onLayerClosing();
                halves::refitLater();
            })));
            events.push_back(bus.config.props_refreshed.listen(when("a changed setting", [](bool) { halves::refitLater(); })));
            events.push_back(bus.workspace.active.listen(when("another workspace", [](PHLWORKSPACE) { chooser::cancel(); })));
            events.push_back(bus.workspace.createdLate.listen(when("a new workspace", [](PHLWORKSPACEREF ws) { followChoice(ws.lock()); })));
            events.push_back(bus.workspace.renamed.listen(when("a renamed workspace", [](PHLWORKSPACEREF ws) { followChoice(ws.lock()); })));
            events.push_back(bus.workspace.removed.listen(when("a removed workspace", [](PHLWORKSPACEREF ws) { forgetWorkspace(ws); })));
        }

    }

    bool listening() {
        return g_listening.has_value();
    }

    void startListening() {
        if (g_listening)
            return;
        g_listening.emplace();
        g_listening->dueTimer = makeShared<CEventLoopTimer>(std::nullopt, [](SP<CEventLoopTimer>, void*) {
            if (!g_broken)
                runDue();
        }, nullptr);
        g_pEventLoopManager->addTimer(g_listening->dueTimer);
        startLayering();
        listenToEvents(g_listening->events);
        buttons::start();
        edge_wish::start();
        chooser::start();
        for (const auto& w : Desktop::windowState()->windows())
            if (w && w->mapped())
                watch(w);
        fitEveryWindowLater();
    }

    void stopListening() {
        dropExpected();
        forgetSteps();
        forgetScreens();
        buttons::stop();
        chooser::stop();
        aim::end();
        held_layer::letGo();
        edge_drag::stop();
        edge_wish::stop();
        outline::stop();
        halves::clear();
        stopLayering();
        if (g_listening && g_listening->dueTimer)
            g_pEventLoopManager->removeTimer(g_listening->dueTimer);
        g_listening.reset();
    }

    void later(const PHLWINDOW& w, eLater what) {
        if (!g_listening || !w)
            return;
        g_listening->due.push_back({.window = w, .what = what});
        if (g_listening->dueTimer && !g_listening->dueTimer->armed())
            g_listening->dueTimer->updateTimeout(std::chrono::milliseconds(0));
    }

    void dropLater() {
        if (!g_listening)
            return;
        g_listening->due.clear();
        if (g_listening->dueTimer)
            g_listening->dueTimer->updateTimeout(std::nullopt);
    }

}
