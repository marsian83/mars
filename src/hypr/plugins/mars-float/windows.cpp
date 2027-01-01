#include "windows.hpp"
#include "halves.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "modes.hpp"
#include "placement.hpp"
#include "places.hpp"
#include "screens.hpp"
#include "mars_hypr/above_windows.hpp"
#include "mars_hypr/open_place.hpp"

namespace mars_float {

    namespace {

        using Config::Actions::TOGGLE_ACTION_DISABLE;
        using Config::Actions::TOGGLE_ACTION_ENABLE;

        struct SClaim {
            SP<Layout::ITarget> target;
            PHLWINDOW           window;
            CBox                box;
        };

        struct SRestored {
            PHLWINDOW                   window;
            Fullscreen::eFullscreenMode fill;
        };

        // The app was dragged out of the dock to there. Its splash or a dialog keeps its own size.
        void openInPart(const PHLWINDOW& w) {
            const auto OPENS = mars_hypr::partOpenedIn(w);
            const auto PART  = OPENS ? partNamed(OPENS->name) : std::nullopt;
            const auto AREA  = PART && !isDialog(w) ? usableArea(w) : std::nullopt;
            if (!AREA)
                return;
            const CBox USUAL{goalBox(w).middle() - OPENS->usual / 2, OPENS->usual};
            halves::put(w, *PART, halves::splitOn(w->m_workspace), clampInto(USUAL.copy().round(), *AREA));
        }

        bool tiledHere(const PHLWINDOW& w) {
            return !w->isFloating() && (!w->isHidden() || w->grouping().group());
        }

        std::vector<SRestored> restoreFilled(const std::vector<PHLWINDOW>& windows) {
            std::vector<SRestored> restored;
            for (const auto& w : windows) {
                const auto TARGET = tiledHere(w) ? w->layoutTarget() : nullptr;
                const auto SHOWN  = TARGET && TARGET->space() ? TARGET->window() : nullptr;
                if (!SHOWN || !isFullscreen(SHOWN))
                    continue;
                restored.push_back({.window = SHOWN, .fill = fillOf(SHOWN)});
                setFilled(SHOWN, false);
            }
            return restored;
        }

        void fillInFront(const std::vector<SRestored>& restored) {
            for (const auto& r : restored) {
                r.window->fullscreenPolicy().clearExpectedMaximizeEcho();
                if (!r.window->isFloating())
                    continue;
                Desktop::windowState()->raise(r.window);
                Fullscreen::controller()->setFullscreenMode(r.window, r.fill);
            }
        }

        void floatAndPlace(const PHLWINDOW& w) {
            markFloatedByMode(w, true);
            std::ignore = Config::Actions::floatWindow(TOGGLE_ACTION_ENABLE, w);
            placeArrival(w);
        }

    }

    void floatInPlace(const std::vector<PHLWINDOW>& windows) {
        const auto          RESTORED = restoreFilled(windows);
        std::vector<SClaim> claims;
        for (const auto& w : windows) {
            if (!tiledHere(w))
                continue;
            markFloatedByMode(w, true);
            const auto TARGET = w->layoutTarget();
            if (!TARGET || !TARGET->space() || std::ranges::any_of(claims, [&](const SClaim& c) { return c.target == TARGET; }))
                continue;
            const auto SHOWN = TARGET->window();
            claims.push_back({.target = TARGET, .window = w, .box = goalBox(SHOWN ? SHOWN : w)});
        }

        double offScreenStep = 0;
        for (const auto& claim : claims) {
            std::ignore = Config::Actions::floatWindow(TOGGLE_ACTION_ENABLE, claim.window);
            const auto AREA = usableArea(claim.window);
            if (!AREA || !claim.target->floating())
                continue;
            auto box = claim.box;
            if (!whollyIn(box, *AREA)) {
                box = CBox{AREA->middle() - box.size() / 2.0 + Vector2D{offScreenStep, offScreenStep}, box.size()};
                offScreenStep += CASCADE_STEP_PX;
            }
            g_layoutManager->setTargetGeom(clampInto(box, *AREA), claim.target);
            leftAsTiled(claim.target->window());
        }
        fillInFront(RESTORED);
    }

    void tileAgain(const PHLWINDOW& w) {
        if (!floatedByMode(w) || isPinned(w))
            return;
        markFloatedByMode(w, false);
        if (w->isFloating())
            std::ignore = Config::Actions::floatWindow(TOGGLE_ACTION_DISABLE, w);
    }

    void placeOpened(const PHLWINDOW& w) {
        if (isOverrideRedirect(w) || !onFloatingWorkspace(w))
            return;
        if (!w->isFloating()) {
            later(w, eLater::ARRIVED);
            return;
        }
        if (isPinned(w))
            return;
        if (floatsOnItsOwn(w)) {
            openInPart(w);
            return;
        }
        markFloatedByMode(w, true);
        if (w->grouping().group())
            return;
        if (w->m_ruleApplicator->m_tagKeeper.isTagged(float_place::PLACED_BY_HAND_TAG, true))
            later(w, eLater::PLACED_BY_HAND);
        else {
            placeArrival(w);
            openInPart(w);
        }
    }

    void settle(const PHLWINDOW& w, eArrival how) {
        if (!w->mapped() || isOverrideRedirect(w) || !w->m_workspace)
            return;
        if (!onFloatingWorkspace(w) || isFullscreen(w))
            restoreMinimized(w);
        if (w->m_workspace->type() == Workspace::eWorkspaceType::SPECIAL)
            return;
        if (!onFloatingWorkspace(w)) {
            tileAgain(w);
            return;
        }
        if (!tiledHere(w))
            return;
        if (how == eArrival::IN_PLACE) {
            floatInPlace({w});
            return;
        }
        const auto RESTORED = restoreFilled({w});
        floatAndPlace(w);
        fillInFront(RESTORED);
    }

    void tileStrays() {
        const auto WINDOWS = Desktop::windowState()->windows();
        for (const auto& w : WINDOWS)
            if (w && w->mapped() && floatedByMode(w) && !onFloatingWorkspace(w))
                tileAgain(w);
    }

    PHLWINDOW windowUnder(const Vector2D& pos) {
        using namespace Desktop::View;
        if (mars_hypr::aboveWindowsAt(pos))
            return nullptr;
        return Desktop::viewState()->hitTest().windowAt(pos, RESERVED_EXTENTS | INPUT_EXTENTS | ALLOW_FLOATING);
    }

    void rememberPlace(const PHLWINDOW& w) {
        if (!w->mapped() || !floatedByMode(w) || !w->isFloating() || isFullscreen(w) || !onFloatingWorkspace(w))
            return;
        const auto HOME = halves::homeOf(w);
        const auto BOX  = HOME.value_or(goalBox(w));
        const auto AREA = usableArea(w);
        if (!AREA || whereItStepped(w, BOX) || (!HOME && pushedAside(w)))
            return;
        places::remember(w->metadata().appID(), {.offset = BOX.pos() - AREA->pos(), .size = BOX.size()});
    }

}
