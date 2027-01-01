#include "placement.hpp"
#include "places.hpp"

namespace mars_float {

    namespace {

        struct SStepped {
            PHLWINDOWREF window;
            CBox         box;
        };

        std::vector<SStepped> g_stepped;

        bool placesWindow(const SP<Desktop::Rule::CWindowRule>& rule) {
            using namespace Desktop::Rule;
            const auto& EFFECTS = rule->effectsSet();
            return EFFECTS.contains(WINDOW_RULE_EFFECT_FLOAT) || EFFECTS.contains(WINDOW_RULE_EFFECT_MOVE) || EFFECTS.contains(WINDOW_RULE_EFFECT_SIZE) ||
                EFFECTS.contains(WINDOW_RULE_EFFECT_CENTER);
        }

        bool hasOwnPlacementRule(const PHLWINDOW& w) {
            using namespace Desktop::Rule;
            for (const auto& rule : ruleEngine()->rules()) {
                if (!rule || rule->type() != RULE_TYPE_WINDOW || !rule->isEnabled() || rule->isExecRule() || rule->name() == LAYOUT_RULE)
                    continue;
                const auto WINDOW_RULE = reinterpretPointerCast<CWindowRule>(rule);
                if (placesWindow(WINDOW_RULE) && WINDOW_RULE->matches(w, false))
                    return true;
            }
            return false;
        }

    }

    bool isDialog(const PHLWINDOW& w) {
        return w->suggestsFloat() || w->backend().parent() || w->backend().traits().modal;
    }

    bool floatsOnItsOwn(const PHLWINDOW& w) {
        return isDialog(w) || hasOwnPlacementRule(w);
    }

    void placeArrival(const PHLWINDOW& w) {
        const auto AREA   = usableArea(w);
        const auto TARGET = w->layoutTarget();
        if (!AREA || !TARGET || !TARGET->space() || !TARGET->floating())
            return;

        const auto& CLASS = w->metadata().appID();
        const auto  SPOT  = float_place::preferredBox(*AREA, goalBox(w).size(), places::find(CLASS));
        const auto  BOX   = float_place::arrivalBox(*AREA, SPOT, float_place::newestOfClass(CLASS, w->m_workspace, w, SPOT),
                                                    float_place::showingParts(*AREA, w->m_workspace, w, {}));
        g_layoutManager->setTargetGeom(BOX, TARGET);
        forgetStep(w);
        if (BOX.pos() != SPOT.pos())
            g_stepped.push_back({.window = w, .box = goalBox(w)});
    }

    bool whereItStepped(const PHLWINDOW& w, const CBox& box) {
        return std::ranges::any_of(g_stepped, [&](const SStepped& s) { return s.window == w && s.box == box; });
    }

    void carryStep(const PHLWINDOW& w, const CBox& from, const CBox& to) {
        for (auto& s : g_stepped)
            if (s.window == w && s.box == from)
                s.box = to;
    }

    void forgetStep(const PHLWINDOW& w) {
        std::erase_if(g_stepped, [&](const SStepped& s) { return s.window.expired() || s.window == w; });
    }

    void forgetSteps() {
        g_stepped.clear();
        g_stepped.shrink_to_fit();
    }

}
