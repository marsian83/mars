#include "stacking.hpp"
#include "controls/aim.hpp"
#include "listen.hpp"
#include "modes.hpp"

#include <hyprland/src/desktop/view/Group.hpp>
#include <hyprland/src/state/MonitorState.hpp>

#include <array>

namespace mars_float {

    namespace {

        constexpr int PARENTS_FOLLOWED = 16;

        constexpr std::array<Desktop::eFocusReason, 3> WENT_TO = {
            Desktop::FOCUS_REASON_DISPATCH_FOCUSWINDOW,
            Desktop::FOCUS_REASON_SWITCH_TO_WINDOW_SOFT,
            Desktop::FOCUS_REASON_SWITCH_TO_WINDOW_HARD,
        };

        bool belongsTo(const PHLWINDOW& w, const PHLWINDOW& owner) {
            auto parent = w->backend().parent();
            for (int i = 0; parent && i < PARENTS_FOLLOWED; ++i) {
                if (parent == owner)
                    return true;
                parent = parent->backend().parent();
            }
            return false;
        }

        bool dimsTheRest(const PHLWINDOW& w) {
            return w->m_ruleApplicator->dimAround().valueOrDefault();
        }

        bool stacks(const PHLWINDOW& w) {
            return w->isFloating() && modeOf(w->m_workspace) == eMode::FLOATING;
        }

        bool stacksWith(const PHLWINDOW& w, const PHLWINDOW& filled) {
            const auto GROUP = filled->grouping().group();
            return w->mapped() && w->m_workspace == filled->m_workspace && !isPinned(w) && !isOverrideRedirect(w) && !(GROUP && GROUP->has(w));
        }

        void putUnder(const PHLWINDOW& w) {
            w->fullscreenPolicy().setAllowedOverFullscreen(false);
            w->updateFullscreenInputState();
            *w->presentation().alpha(Desktop::View::WINDOW_ALPHA_FULLSCREEN) = w->isBlockedByFullscreen() ? 0.F : 1.F;
        }

    }

    PHLWINDOW filledOn(const PHLWORKSPACE& ws) {
        if (modeOf(ws) != eMode::FLOATING)
            return nullptr;
        const auto FILLED = Fullscreen::controller()->getFullscreenWindow(ws);
        return FILLED && FILLED->isFloating() ? FILLED : nullptr;
    }

    void restack(const PHLWINDOW& w) {
        const auto FILLED = filledOn(w->m_workspace);
        if (!FILLED)
            return;
        const auto FOCUSED = Desktop::focusState()->window();
        const auto WINDOWS = Desktop::windowState()->windows();
        bool       behind  = true;
        for (const auto& other : WINDOWS) {
            if (other == FILLED) {
                behind = false;
                continue;
            }
            if (!other || !stacksWith(other, FILLED))
                continue;
            const bool OVER = other->fullscreenPolicy().allowedOverFullscreen();
            if (OVER && !behind)
                continue;
            if (other == FOCUSED || belongsTo(other, FILLED) || dimsTheRest(other))
                Desktop::windowState()->raise(other);
            else if (OVER)
                putUnder(other);
        }
    }

    void bringForward(const PHLWINDOW& w) {
        if (Desktop::focusState()->window() == w && stacks(w))
            Desktop::windowState()->raise(w);
        restack(w);
    }

    void stackFocused(const PHLWINDOW& w, Desktop::eFocusReason reason) {
        if (!w)
            return;
        if (std::ranges::contains(WENT_TO, reason) && stacks(w))
            later(w, eLater::BROUGHT_FORWARD);
        else if (filledOn(w->m_workspace))
            later(w, eLater::RESTACK);
    }

    void stackPressed(const Vector2D& pos) {
        const auto PRESSED = controls::anyWindowUnder(pos);
        if (PRESSED && filledOn(PRESSED->m_workspace) == PRESSED)
            later(PRESSED, eLater::BROUGHT_FORWARD);
    }

    void stackTouched(const ITouch::SDownEvent& e) {
        const auto BOUND   = e.device && !e.device->m_boundOutput.empty() ? State::monitorState()->query().name(e.device->m_boundOutput).run() : nullptr;
        const auto MONITOR = BOUND ? BOUND : Desktop::focusState()->monitor();
        if (MONITOR)
            stackPressed(MONITOR->m_position + e.pos * MONITOR->m_size);
    }

    void stackArrived(const PHLWINDOW& w) {
        const auto FILLED = filledOn(w->m_workspace);
        if (!FILLED)
            return;
        if (w != FILLED && w->isFloating() && stacksWith(w, FILLED))
            Desktop::windowState()->raise(w);
        restack(w);
    }

}
