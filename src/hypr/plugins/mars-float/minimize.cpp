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

        // A fullscreen app is not told, so that a browser goes on playing its video fullscreen.
        SFill unfill(const PHLWINDOW& w) {
            const SFill FILL = {.modes = Fullscreen::controller()->getFullscreenModes(w), .fromMaximized = w->fullscreenPolicy().restoreClientMaximized(),
                                .suppression = w->fullscreenPolicy().requestSuppression()};
            if (FILL.modes.internal == Fullscreen::FSMODE_FULLSCREEN) {
                Fullscreen::controller()->setFullscreenMode(w, Fullscreen::FSMODE_NONE, std::nullopt, std::nullopt, Fullscreen::FULLSCREEN_MUTATION_TRANSFER);
                w->fullscreenPolicy().setRestoreClientMaximized(false);
            } else if (FILL.modes.internal == Fullscreen::FSMODE_MAXIMIZED)
                setFilled(w, false);
            return FILL;
        }

        void refill(const PHLWINDOW& w, const SFill& fill) {
            if (fill.modes.internal == Fullscreen::FSMODE_MAXIMIZED) {
                setFilled(w, true);
                return;
            }
            Fullscreen::controller()->setFullscreenMode(w, fill.modes.internal, fill.modes.client, std::nullopt, Fullscreen::FULLSCREEN_MUTATION_TRANSFER);
            w->fullscreenPolicy().setRestoreClientMaximized(fill.fromMaximized);
        }

        // Some apps ask for fullscreen every frame, which would bring the window straight back.
        void holdRequests(const PHLWINDOW& w) {
            auto suppression       = w->fullscreenPolicy().requestSuppression();
            suppression.fullscreen = true;
            w->fullscreenPolicy().setRequestSuppression(suppression);
        }

        // Hyprland loses track of what it told an app when the window changes workspace or tiles, so the app is told whatever Hyprland thinks.
        void tellNotFullscreen(const PHLWINDOW& w) {
            Fullscreen::controller()->setFullscreenMode(w, std::nullopt, Fullscreen::FSMODE_NONE, std::nullopt, Fullscreen::FULLSCREEN_MUTATION_TRANSFER);
            w->backend().setFullscreen(false);
        }

        std::optional<SFill> takeRefill(const PHLWINDOW& w) {
            const auto IT = std::ranges::find_if(g_refills, [&](const SMinimized& r) { return r.window == w; });
            if (IT == g_refills.end())
                return std::nullopt;
            const auto FILL = IT->fill;
            std::erase_if(g_refills, [&](const SMinimized& r) { return r.window.expired() || r.window == w; });
            return FILL;
        }

        void settleFill(const PHLWINDOW& w, const SFill& fill) {
            if (fill.modes.internal == Fullscreen::FSMODE_NONE || !w->mapped() || isFullscreen(w))
                return;
            if (onFloatingWorkspace(w))
                refill(w, fill);
            else if (fill.modes.internal == Fullscreen::FSMODE_FULLSCREEN)
                tellNotFullscreen(w);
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
        return w->mapped() && !w->isHidden() && w->isFloating() && !isOverrideRedirect(w) && !isPinned(w) && !w->grouping().group() && !w->swallowing().swallowee() &&
            onFloatingWorkspace(w);
    }

    void minimize(const PHLWINDOW& w) {
        if (isMinimized(w) && !looksHidden(w))
            restoreMinimized(w);
        if (!canMinimize(w) || isMinimized(w))
            return;
        const auto PENDING = takeRefill(w);
        const auto FILL    = PENDING ? *PENDING : unfill(w);
        if (FILL.modes.internal == Fullscreen::FSMODE_FULLSCREEN)
            holdRequests(w);
        const bool FOCUSED = Desktop::focusState()->window() == w;
        if (w->backend().isX11())
            w->backend().setMinimized(true);
        parkOnScreen(w);
        g_minimized.push_back({.window = w, .fill = FILL});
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
        const auto FILL = RECORD->fill;
        w->fullscreenPolicy().setRequestSuppression(FILL.suppression);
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
        if (!onFloatingWorkspace(w))
            settleFill(w, FILL);
        else if (FILL.modes.internal != Fullscreen::FSMODE_NONE) {
            g_refills.push_back({.window = w, .fill = FILL});
            later(w, eLater::RESTORED_FILLED);
        }
        announce(w, false);
    }

    void restoreUnfilled(const PHLWINDOW& w) {
        restoreMinimized(w);
        const auto FILL = takeRefill(w);
        if (FILL && FILL->modes.internal == Fullscreen::FSMODE_FULLSCREEN)
            tellNotFullscreen(w);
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
        for (const auto& refill : std::exchange(g_refills, {}))
            if (const auto W = refill.window.lock(); W && refill.fill.modes.internal == Fullscreen::FSMODE_FULLSCREEN && !isFullscreen(W))
                tellNotFullscreen(W);
    }

    void forgetClosed(const PHLWINDOW& w) {
        const bool LEAVING = leaving(w);
        dropMotionOfClosed(w);
        const auto RECORD = recordOf(w);
        if (RECORD == g_minimized.end())
            return;
        if (RECORD->fill.modes.internal == Fullscreen::FSMODE_FULLSCREEN)
            tellNotFullscreen(w);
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
        if (const auto FILL = takeRefill(w))
            settleFill(w, *FILL);
    }

    void setMinimized(const PHLWINDOW& w, bool minimized) {
        if (minimized)
            minimize(w);
        else
            restoreMinimized(w, true);
    }

    // A game that minimizes itself on losing the keyboard would go whenever another window is used.
    void onAppMinimizes(const PHLWINDOW& w, bool minimized) {
        if (minimized && isFullscreen(w, Fullscreen::FSMODE_FULLSCREEN) && Desktop::focusState()->window() != w)
            return;
        setMinimized(w, minimized);
    }

    void onAppLeavesFullscreen(const PHLWINDOW& w) {
        const auto RECORD = recordOf(w);
        if (RECORD == g_minimized.end() || RECORD->fill.modes.internal != Fullscreen::FSMODE_FULLSCREEN)
            return;
        RECORD->fill.modes = {.internal = RECORD->fill.fromMaximized ? Fullscreen::FSMODE_MAXIMIZED : Fullscreen::FSMODE_NONE};
        tellNotFullscreen(w);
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
