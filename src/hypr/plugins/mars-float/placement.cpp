#include "placement.hpp"
#include "places.hpp"

namespace mars_float {

    namespace {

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

    bool floatsOnItsOwn(const PHLWINDOW& w) {
        return w->suggestsFloat() || w->backend().parent() || w->backend().traits().modal || hasOwnPlacementRule(w);
    }

    void placeArrival(const PHLWINDOW& w) {
        const auto AREA   = usableArea(w);
        const auto TARGET = w->layoutTarget();
        if (!AREA || !TARGET || !TARGET->space() || !TARGET->floating())
            return;

        const auto& CLASS = w->metadata().appID();
        const auto  BOX   = mars_hypr::float_place::arrivalBox(*AREA, goalBox(w).size(), places::find(CLASS),
                                                               mars_hypr::float_place::newestOfClass(CLASS, w->m_workspace, w));
        g_layoutManager->setTargetGeom(BOX, TARGET);
    }

}
