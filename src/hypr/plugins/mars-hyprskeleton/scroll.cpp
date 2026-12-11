// The scrolling layout: the column a card gets, and scrolling it into view.
#include "scroll.hpp"
#include "focus.hpp"
#include "hooks.hpp"
#include "mars_hypr/reach.hpp"

#include <hyprland/src/layout/supplementary/DragController.hpp>

namespace mars_hyprskeleton {
using SScrollingDataOf = mars_hypr::SPrivate<struct ScrollingData, SP<Layout::Tiled::SScrollingData> Layout::Tiled::CScrollingAlgorithm::*>;
}

template struct mars_hypr::SReach<mars_hyprskeleton::SScrollingDataOf, &Layout::Tiled::CScrollingAlgorithm::m_scrollingData>;

namespace mars_hyprskeleton {

using Layout::Tiled::CScrollingAlgorithm;
using Layout::Tiled::SColumnData;
using Layout::Tiled::SScrollingData;
using NewTargetFn = void (*)(CScrollingAlgorithm*, SP<Layout::ITarget>);

CScrollingAlgorithm* scrollingOf(const SP<Layout::CSpace>& space) {
    const auto ALGORITHM = space ? space->algorithm() : nullptr;
    return ALGORITHM && ALGORITHM->tiledAlgo() ? dynamic_cast<CScrollingAlgorithm*>(ALGORITHM->tiledAlgo().get()) : nullptr;
}

SP<SScrollingData> stripOf(CScrollingAlgorithm* algo) {
    const auto STRIP = algo ? algo->*reach(SScrollingDataOf{}) : nullptr;
    return STRIP && STRIP->controller ? STRIP : nullptr;
}

SP<SColumnData> columnOf(CScrollingAlgorithm* algo, const SP<Layout::ITarget>& target) {
    const auto DATA = target ? algo->dataFor(target) : nullptr;
    return DATA ? DATA->column.lock() : nullptr;
}

SP<CPlaceholder> slotOf(const SP<SCard>& card) {
    for (const auto& r : g_reservations)
        if (card && r.target && r.card.lock() == card)
            return r.target;
    return nullptr;
}

SP<SColumnData> focusedColumn(CScrollingAlgorithm* algo) {
    const auto W = Desktop::focusState()->window();
    return W ? columnOf(algo, W->layoutTarget()) : nullptr;
}

void addColumn(const SP<SScrollingData>& strip, const SP<Layout::ITarget>& target, const SP<SColumnData>& after, std::optional<float> width) {
    const auto INDEX  = after ? strip->idx(after) : -1;
    const auto COLUMN = INDEX < 0 ? strip->add(width) : strip->add(sc<int>(INDEX), width);
    COLUMN->add(target);
    strip->centerOrFitCol(COLUMN);
    strip->recalculate();
}

bool isScrolling(const SP<Layout::CSpace>& space) {
    return !!scrollingOf(space);
}

void onScrollingNewTarget(CScrollingAlgorithm* self, SP<Layout::ITarget> target) {
    auto*      slot    = dynamic_cast<CPlaceholder*>(target.get());
    const auto STRIP   = stripOf(self);
    const auto WAITING = cardWithFocus();
    const auto BESIDE  = STRIP && WAITING ? columnOf(self, slotOf(WAITING)) : nullptr;
    if (slot) {
        if (STRIP)
            addColumn(STRIP, target, BESIDE ? BESIDE : focusedColumn(self), slot->columnWidth());
        return;
    }
    const auto W = target ? target->window() : nullptr;
    if (BESIDE && W && W->m_ruleApplicator && !Desktop::focusState()->window() && !g_layoutManager->dragController()->wasDraggingWindow())
        return addColumn(STRIP, target, BESIDE, W->m_ruleApplicator->static_.scrollingWidth);
    reinterpret_cast<NewTargetFn>(g_scrollingNewTargetHook->m_original)(self, std::move(target));
}

void scrollIntoView(const SP<SCard>& card) {
    const auto SLOT   = slotOf(card);
    auto*      algo   = SLOT ? scrollingOf(SLOT->space()) : nullptr;
    const auto STRIP  = stripOf(algo);
    const auto COLUMN = STRIP ? columnOf(algo, SLOT) : nullptr;
    if (!COLUMN || STRIP->visible(COLUMN, true))
        return;
    STRIP->centerOrFitCol(COLUMN);
    STRIP->recalculate();
}

void fitColumn(const SP<CPlaceholder>& slot, const PHLWINDOW& w) {
    const auto WIDTH = w->m_ruleApplicator->static_.scrollingWidth;
    if (!WIDTH || WIDTH == slot->columnWidth())
        return;
    auto* algo = scrollingOf(slot->space());
    if (const auto COLUMN = stripOf(algo) ? columnOf(algo, slot) : nullptr; COLUMN && COLUMN->targetDatas.size() == 1)
        COLUMN->setColumnWidth(*WIDTH);
}

}
