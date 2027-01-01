#include "halves.hpp"
#include "listen.hpp"
#include "minimize.hpp"
#include "modes.hpp"

#include <hyprland/src/config/ConfigValue.hpp>
#include <hyprland/src/config/shared/complex/ComplexDataTypes.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRule.hpp>
#include <hyprland/src/config/shared/workspace/WorkspaceRuleManager.hpp>
#include <hyprland/src/desktop/view/Group.hpp>

namespace mars_float::halves {

    namespace {

        constexpr double OUTER_EDGE_PX = 2.0;

        // Boxes are kept from the corner of the window's screen, so a screen that moves takes them along.
        // `carried`: Hyprland put it elsewhere (another workspace, tabs made or undone), nobody moved it.
        struct SHeld {
            WP<Layout::ITarget> target;
            PHLWINDOWREF        window;
            SPart               part;
            CBox                given;
            CBox                home;
            bool                carried = false;
        };

        struct SSplitOf {
            PHLWORKSPACEREF workspace;
            SSplit          split;
        };

        struct SGround {
            CBox   area;
            double gap = 0;
        };

        std::vector<SHeld>    g_held;
        std::vector<SSplitOf> g_splits;

        Vector2D originOf(const PHLWORKSPACE& ws) {
            const auto MONITOR = ws ? ws->m_monitor.lock() : nullptr;
            return MONITOR ? MONITOR->m_position : Vector2D{};
        }

        SGround groundOf(const PHLWORKSPACE& ws) {
            static auto PGAPSIN = CConfigValue<Config::IComplexConfigValue>("general:gaps_in");
            const auto  RULE    = Config::workspaceRuleMgr()->getWorkspaceRuleFor(ws);
            const auto  GAPS    = RULE && RULE->m_gapsIn ? *RULE->m_gapsIn : *sc<Config::CCssGapData*>(PGAPSIN.ptr());
            return {.area = ws->space() ? ws->space()->workArea(true) : CBox{}, .gap = sc<double>(GAPS.m_left + GAPS.m_right)};
        }

        PHLWINDOW windowOf(const SHeld& held) {
            const auto TARGET = held.target.lock();
            const auto W      = TARGET ? TARGET->window() : nullptr;
            return W && W->layoutTarget() == TARGET ? W : nullptr;
        }

        // Making a window tabs, or undoing them, gives it another target.
        void findAgain(SHeld& held) {
            if (const auto W = windowOf(held)) {
                held.window = W;
                return;
            }
            const auto W = held.window.lock();
            if (!W || !W->mapped() || !W->layoutTarget())
                return;
            const auto TABS = W->grouping().group();
            held.target     = W->layoutTarget();
            held.carried    = !TABS || TABS->size() == 1;
            if (held.carried)
                later(W, eLater::SCREEN_CHANGED);
        }

        bool outOfSight(const PHLWINDOW& w) {
            return isFullscreen(w) || isMinimized(w) || w->isHidden();
        }

        bool inHand(const PHLWINDOW& w) {
            return g_layoutManager->dragController()->target() == w->layoutTarget();
        }

        bool stillThere(const SHeld& held) {
            const auto W = windowOf(held);
            return W && W->mapped() && W->isFloating() && W->m_workspace && (held.carried || outOfSight(W) || inHand(W) || leftAt(goalBox(W).translate(-originOf(W->m_workspace)), held.given));
        }

        SHeld* rawHeld(const PHLWINDOW& w) {
            const auto IT = std::ranges::find_if(g_held, [&](const SHeld& h) { return h.target == w->layoutTarget(); });
            return IT == g_held.end() ? nullptr : &*IT;
        }

        void retag() {
            for (const auto& w : std::vector{Desktop::windowState()->windows()})
                if (const bool ON = w && w->mapped() && rawHeld(w); w && w->m_ruleApplicator->m_tagKeeper.isTagged(float_place::HALF_TAG, true) != ON)
                    std::ignore = Config::Actions::tag((ON ? "+" : "-") + float_place::HALF_TAG, w);
        }

        SHeld* heldBy(const PHLWINDOW& w) {
            dropMoved();
            return rawHeld(w);
        }

        std::vector<SHeld*> heldOn(const PHLWORKSPACE& ws) {
            std::vector<SHeld*> found;
            for (auto& held : g_held)
                if (const auto W = windowOf(held); W && W->m_workspace == ws)
                    found.push_back(&held);
            return found;
        }

        void setSplit(const PHLWORKSPACE& ws, const SSplit& split) {
            std::erase_if(g_splits, [&](const SSplitOf& s) { return s.workspace.expired() || s.workspace == ws; });
            g_splits.push_back({.workspace = ws, .split = split});
        }

        double leastWidth(const PHLWINDOW& w) {
            const auto EXTENTS = w->getFullWindowReservedArea();
            return w->layoutTarget()->minSize().value_or(Vector2D{}).x + EXTENTS.topLeft.x + EXTENTS.bottomRight.x;
        }

        // A window that can't be as narrow as its share takes the rest from the other side, as long as
        // the other side can spare it.
        SSplit withRoom(const PHLWORKSPACE& ws, SSplit split, const SGround& ground) {
            std::array<double, 2> least = {0, 0};
            for (const auto* held : heldOn(ws))
                least[sc<size_t>(held->part.side)] = std::max(least[sc<size_t>(held->part.side)], leastWidth(windowOf(*held)));
            const double WIDTH = std::max(ground.area.w - ground.gap, 1.0);
            const double LOW   = std::ceil(least[0]) / WIDTH;
            const double HIGH  = 1 - std::ceil(least[1]) / WIDTH;
            if (LOW <= HIGH)
                split.across = std::clamp(split.across, LOW, HIGH);
            return split;
        }

        CBox boxOn(const PHLWINDOW& w, const SGround& ground, const SPart& part, const SSplit& split) {
            const auto OUTER    = boxOf(part, split, ground.area, ground.gap);
            const auto EXTENTS  = w->getFullWindowReservedArea();
            const CBox INNER    = {OUTER.pos() + EXTENTS.topLeft, OUTER.size() - EXTENTS.topLeft - EXTENTS.bottomRight};
            const auto SMALLEST = w->layoutTarget()->minSize().value_or(Vector2D{1, 1});
            const auto LARGEST  = w->layoutTarget()->maxSize().value_or(Math::VECTOR2D_MAX);
            const auto FIT      = [](double wanted, double least, double most) { return std::max(std::min(wanted, most), least); };
            CBox       box      = {INNER.pos(), {FIT(INNER.w, SMALLEST.x, LARGEST.x), FIT(INNER.h, SMALLEST.y, LARGEST.y)}};
            if (part.side == eSide::RIGHT)
                box.x = INNER.x + INNER.w - box.w;
            if (part.rows == eRows::BOTTOM)
                box.y = INNER.y + INNER.h - box.h;
            return box.round();
        }

        void give(SHeld& held, const PHLWINDOW& w, const CBox& box) {
            held.given   = box.copy().translate(-originOf(w->m_workspace));
            held.carried = false;
            if (goalBox(w) != box)
                g_layoutManager->setTargetGeom(box, w->layoutTarget());
        }

        void layOut(const PHLWORKSPACE& ws) {
            const auto GROUND = groundOf(ws);
            const auto SPLIT  = withRoom(ws, splitOn(ws), GROUND);
            for (auto* held : heldOn(ws)) {
                const auto W   = windowOf(*held);
                const CBox BOX = boxOn(W, GROUND, held->part, SPLIT);
                if (!outOfSight(W) && !inHand(W) && (held->carried || BOX.copy().translate(-originOf(ws)) != held->given))
                    give(*held, W, BOX);
            }
        }

    }

    CBox outerOf(const PHLWINDOW& w, const CBox& box) {
        return box.copy().addExtents(w->getFullWindowReservedArea());
    }

    void dropMoved() {
        std::ranges::for_each(g_held, findAgain);
        if (std::erase_if(g_held, [](const SHeld& held) { return !stillThere(held); }) > 0)
            retag();
    }

    void carried(const PHLWINDOW& w) {
        if (auto* held = rawHeld(w))
            held->carried = true;
    }

    std::optional<SPart> partOf(const PHLWINDOW& w) {
        const auto* HELD = heldBy(w);
        return HELD ? std::optional{HELD->part} : std::nullopt;
    }

    std::optional<CBox> homeOf(const PHLWINDOW& w) {
        const auto* HELD = heldBy(w);
        return HELD ? std::optional{HELD->home.copy().translate(originOf(w->m_workspace))} : std::nullopt;
    }

    void setHome(const PHLWINDOW& w, const CBox& home) {
        if (auto* held = heldBy(w))
            held->home = home.copy().translate(-originOf(w->m_workspace));
    }

    PHLWINDOW windowIn(const PHLWORKSPACE& ws, const SPart& part, const PHLWINDOW& except) {
        dropMoved();
        PHLWINDOW top;
        for (const auto& w : windowsOn(ws))
            if (const auto* HELD = w == except || outOfSight(w) ? nullptr : rawHeld(w); HELD && HELD->part == part)
                top = w;
        return top;
    }

    SSplit splitOn(const PHLWORKSPACE& ws) {
        const auto IT = std::ranges::find_if(g_splits, [&](const SSplitOf& s) { return s.workspace == ws; });
        return IT == g_splits.end() || heldOn(ws).empty() ? SSplit{} : IT->split;
    }

    CBox boxFor(const PHLWINDOW& w, const PHLWORKSPACE& ws, const SPart& part, const SSplit& split) {
        const auto GROUND = groundOf(ws);
        const auto SPLIT  = withRoom(ws, split, GROUND);
        return w ? outerOf(w, boxOn(w, GROUND, part, SPLIT)) : boxOf(part, SPLIT, GROUND.area, GROUND.gap).round();
    }

    void put(const PHLWINDOW& w, const SPart& part, const SSplit& split, const std::optional<CBox>& home) {
        const auto WS = w->m_workspace;
        if (!WS || !WS->space() || !w->layoutTarget() || !w->isFloating() || isFullscreen(w))
            return;
        const CBox HOME = home ? *home : homeOf(w).value_or(goalBox(w));
        std::erase_if(g_held, [&](const SHeld& h) { return h.target.expired() || h.target == w->layoutTarget(); });
        g_held.push_back({.target = w->layoutTarget(), .window = w, .part = part, .given = {}, .home = HOME.copy().translate(-originOf(WS))});
        setSplit(WS, split);
        retag();
        layOut(WS);
    }

    void putBack(const PHLWINDOW& w) {
        const auto HOME = homeOf(w);
        const auto AREA = usableArea(w);
        if (!HOME || !AREA)
            return;
        forget(w);
        g_layoutManager->setTargetGeom(clampInto(*HOME, *AREA), w->layoutTarget());
    }

    void forget(const PHLWINDOW& w) {
        if (std::erase_if(g_held, [&](const SHeld& h) { return h.target.expired() || h.target == w->layoutTarget(); }) > 0)
            retag();
    }

    void closed(const PHLWINDOW& w) {
        const auto TABS = w->grouping().group();
        if (!TABS || TABS->size() <= 1)
            forget(w);
    }

    void clear() {
        g_held.clear();
        g_splits.clear();
        retag();
    }

    bool refit(const PHLWINDOW& w) {
        if (!heldBy(w))
            return false;
        retag();
        layOut(w->m_workspace);
        return true;
    }

    void refitLater() {
        for (const auto& held : g_held)
            later(windowOf(held), eLater::SCREEN_CHANGED);
    }

    void giveAgain(const PHLWINDOW& w) {
        auto* held = rawHeld(w);
        if (!held || isFullscreen(w) || !onFloatingWorkspace(w))
            return;
        const auto GROUND = groundOf(w->m_workspace);
        give(*held, w, boxOn(w, GROUND, held->part, withRoom(w->m_workspace, splitOn(w->m_workspace), GROUND)));
    }

    void edgePulled(const PHLWINDOW& w) {
        const auto* PULLED = rawHeld(w);
        if (!PULLED || !w->m_workspace)
            return;
        const auto WS     = w->m_workspace;
        const auto GROUND = groundOf(WS);
        setSplit(WS, pulledTo(PULLED->part, splitOn(WS), outerOf(w, goalBox(w)), GROUND.area, GROUND.gap));
        for (auto* held : heldOn(WS)) {
            const auto OTHER = windowOf(*held);
            if (OTHER == w || outOfSight(OTHER))
                continue;
            const CBox BOX = boxOn(OTHER, GROUND, held->part, splitOn(WS));
            if (BOX == goalBox(OTHER))
                continue;
            held->given = BOX.copy().translate(-originOf(WS));
            g_layoutManager->setTargetGeom(BOX, OTHER->layoutTarget());
            OTHER->layoutTarget()->warpPositionSize();
        }
    }

    void edgeLetGo(const PHLWINDOW& w) {
        const auto* HELD = rawHeld(w);
        if (!HELD || !w->m_workspace)
            return;
        // Super and the right button pull a corner: the inner edge says it is still a half.
        const CBox NOW = goalBox(w).translate(-originOf(w->m_workspace));
        if (edgeMoved(HELD->part, eEdges::OUTER, HELD->given, NOW, OUTER_EDGE_PX) && !edgeMoved(HELD->part, eEdges::INNER, HELD->given, NOW, OUTER_EDGE_PX)) {
            forget(w);
            return;
        }
        giveAgain(w);
        layOut(w->m_workspace);
    }

}
