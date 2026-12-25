#include "minimize.hpp"
#include "listen.hpp"
#include "modes.hpp"
#include "motion.hpp"
#include "screens.hpp"

#include <hyprland/src/desktop/view/window/WindowSwallowController.hpp>

#include <array>
#include <format>

namespace mars_float {

    namespace {

        constexpr std::array<Desktop::eFocusReason, 9> INCIDENTAL_FOCUS = {
            Desktop::FOCUS_REASON_FFM,
            Desktop::FOCUS_REASON_WORKSPACE_CHANGE,
            Desktop::FOCUS_REASON_TOGGLE_SPECIAL_WORKSPACE,
            Desktop::FOCUS_REASON_UNMAP_WINDOW_TILING,
            Desktop::FOCUS_REASON_UNMAP_WINDOW_FLOATING,
            Desktop::FOCUS_REASON_UNMAP_GROUPED_WINDOW,
            Desktop::FOCUS_REASON_NEW_WINDOW,
            Desktop::FOCUS_REASON_GHOSTS,
            Desktop::FOCUS_REASON_DESKTOP_STATE_CHANGE,
        };

        void announce(const PHLWINDOW& w, bool minimized) {
            if (const auto& socket = IPC::Socket2::sock())
                socket->postEvent({.event = "marsfloat", .data = std::format("minimized,{:x},{}", rc<uintptr_t>(w.get()), minimized ? 1 : 0)});
        }

        bool looksHidden(const PHLWINDOW& w) {
            return w->isHidden() || leaving(w);
        }

        bool asked(const PHLWINDOW& w) {
            return std::ranges::any_of(g_activated, [&](const PHLWINDOWREF& ref) { return ref == w; });
        }

        PHLWINDOW nextFocus(const PHLWINDOW& leaving) {
            const auto HISTORY = Desktop::History::windowTracker()->historyForWorkspace(leaving->m_workspace);
            for (const auto& ref : HISTORY | std::views::reverse) {
                const auto W = ref.lock();
                if (W && W != leaving && W->mapped() && !W->isHidden() && !isMinimized(W) && !W->m_ruleApplicator->noFocus().valueOrDefault())
                    return W;
            }
            return nullptr;
        }

        void focusNext(const PHLWINDOW& leaving) {
            if (const auto NEXT = nextFocus(leaving))
                Desktop::focusState()->fullWindowFocus(NEXT, Desktop::FOCUS_REASON_DESKTOP_STATE_CHANGE);
            if (Desktop::focusState()->window() == leaving || !Desktop::focusState()->window())
                Desktop::focusState()->rawWindowFocus(nullptr, Desktop::FOCUS_REASON_DESKTOP_STATE_CHANGE);
        }

        auto recordOf(const PHLWINDOW& w) {
            return std::ranges::find_if(g_minimized, [&](const SMinimized& entry) { return entry.window == w; });
        }

        void dropRecord(const PHLWINDOW& w) {
            std::erase_if(g_minimized, [&](const SMinimized& entry) { return entry.window.expired() || entry.window == w; });
            std::erase_if(g_activated, [&](const PHLWINDOWREF& ref) { return ref.expired() || ref == w; });
        }

        void hideNow(const PHLWINDOW& w) {
            g_pHyprRenderer->damageWindow(w);
            w->setHidden(true);
        }

        template <typename Wanted>
        void restoreWhere(Wanted&& wanted) {
            const auto MINIMIZED = g_minimized;
            for (const auto& entry : MINIMIZED)
                if (const auto W = entry.window.lock(); W && wanted(W))
                    restoreMinimized(W);
        }

    }

    bool isMinimized(const PHLWINDOW& w) {
        return recordOf(w) != g_minimized.end();
    }

    bool canMinimize(const PHLWINDOW& w) {
        return w->mapped() && !w->isHidden() && w->isFloating() && !isFullscreen(w, Fullscreen::FSMODE_FULLSCREEN) && !isOverrideRedirect(w) && !isPinned(w) &&
            !w->grouping().group() && !w->swallowing().swallowee() && onFloatingWorkspace(w);
    }

    void minimize(const PHLWINDOW& w) {
        if (isMinimized(w) && !looksHidden(w))
            restoreMinimized(w);
        if (!canMinimize(w) || isMinimized(w))
            return;
        const bool FILLED = isFullscreen(w, Fullscreen::FSMODE_MAXIMIZED);
        if (FILLED)
            setFilled(w, false);
        const bool FOCUSED = Desktop::focusState()->window() == w;
        if (w->backend().isX11())
            w->backend().setMinimized(true);
        parkOnScreen(w);
        g_minimized.push_back({.window = w, .filled = FILLED});
        if (FOCUSED)
            focusNext(w);
        if (!playLeaving(w))
            hideNow(w);
        announce(w, true);
    }

    void hideMinimized(const PHLWINDOW& w) {
        if (!isMinimized(w) || w->isHidden() || !w->mapped())
            return;
        if (w->grouping().group()) {
            restoreMinimized(w);
            return;
        }
        hideNow(w);
        if (Desktop::focusState()->window() == w)
            focusNext(w);
    }

    void restoreMinimized(const PHLWINDOW& w, bool animate) {
        const auto RECORD = recordOf(w);
        if (RECORD == g_minimized.end())
            return;
        if (RECORD->filled)
            later(w, eLater::RESTORED_FILLED);
        unpark(w);
        dropRecord(w);
        if (w->grouping().group())
            stopMotion(w);
        else {
            const bool HIDDEN = w->isHidden();
            if (HIDDEN)
                w->setHidden(false);
            if (!animate || !playArriving(w, HIDDEN))
                stopMotion(w);
            g_pHyprRenderer->damageWindow(w);
        }
        if (w->backend().isX11())
            w->backend().setMinimized(false);
        announce(w, false);
    }

    void restoreMinimizedOn(const PHLWORKSPACE& ws) {
        restoreWhere([&](const PHLWINDOW& w) { return w->m_workspace == ws; });
    }

    void restoreEveryMinimized() {
        stopEveryMotion();
        restoreWhere([](const PHLWINDOW&) { return true; });
        const auto CLOSED = std::move(g_closedHidden);
        g_closedHidden.clear();
        for (const auto& ref : CLOSED)
            if (const auto W = ref.lock(); W && W->isHidden())
                W->setHidden(false);
    }

    void forgetClosed(const PHLWINDOW& w) {
        const bool LEAVING = leaving(w);
        dropMotionOfClosed(w);
        if (!isMinimized(w))
            return;
        if (LEAVING && !w->isHidden())
            w->setHidden(true);
        dropRecord(w);
        std::erase_if(g_closedHidden, [](const PHLWINDOWREF& ref) { return ref.expired(); });
        g_closedHidden.push_back(w);
        announce(w, false);
    }

    void showReopened(const PHLWINDOW& w) {
        const auto IT = std::ranges::find_if(g_closedHidden, [&](const PHLWINDOWREF& ref) { return ref == w; });
        if (IT == g_closedHidden.end())
            return;
        g_closedHidden.erase(IT);
        if (w->isHidden() && !w->grouping().group())
            w->setHidden(false);
    }

    void fillAgain(const PHLWINDOW& w) {
        if (w->mapped() && !isMinimized(w) && !isFullscreen(w) && onFloatingWorkspace(w))
            setFilled(w, true);
    }

    void setMinimized(const PHLWINDOW& w, bool minimized) {
        if (minimized)
            minimize(w);
        else
            restoreMinimized(w, true);
    }

    void onActivated(const PHLWINDOW& w) {
        if (w && isMinimized(w) && !asked(w))
            g_activated.push_back(w);
    }

    void onFocused(const PHLWINDOW& w, Desktop::eFocusReason reason) {
        const bool ASKED = w && asked(w);
        g_activated.clear();
        if (!w || !isMinimized(w))
            return;
        if (std::ranges::contains(INCIDENTAL_FOCUS, reason) && !ASKED)
            later(w, eLater::FOCUSED_WHILE_MINIMIZED);
        else
            restoreMinimized(w, true);
    }

    void moveFocusOffHidden(const PHLWINDOW& w) {
        if (!isMinimized(w))
            return;
        if (!looksHidden(w)) {
            restoreMinimized(w);
            return;
        }
        if (Desktop::focusState()->window() == w)
            focusNext(w);
    }

}
