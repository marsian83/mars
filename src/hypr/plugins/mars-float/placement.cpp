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

        std::optional<CBox> newestOfClass(const PHLWINDOW& w) {
            const auto& CLASS   = w->metadata().appID();
            const auto  HISTORY = Desktop::History::windowTracker()->historyForWorkspace(w->m_workspace);
            for (const auto& ref : HISTORY | std::views::reverse) {
                const auto OTHER = ref.lock();
                if (OTHER && OTHER != w && OTHER->mapped() && !OTHER->isHidden() && OTHER->isFloating() && OTHER->metadata().appID() == CLASS)
                    return goalBox(OTHER);
            }
            return std::nullopt;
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

        auto box = goalBox(w);
        if (const auto PLACE = places::find(w->metadata().appID()))
            box = CBox{AREA->pos() + PLACE->offset, PLACE->size};
        else
            box = CBox{AREA->middle() - box.size() / 2.0, box.size()};

        if (const auto NEWEST = newestOfClass(w))
            box = CBox{NEWEST->pos() + Vector2D{CASCADE_STEP_PX, CASCADE_STEP_PX}, box.size()};

        g_layoutManager->setTargetGeom(clampInto(box, *AREA), TARGET);
    }

}
