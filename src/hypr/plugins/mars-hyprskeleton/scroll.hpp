#pragma once
// The scrolling layout: the column a card gets, and scrolling it into view.
#include "common.hpp"
#include "reserve.hpp"

namespace mars_hyprskeleton {

bool isScrolling(const SP<Layout::CSpace>& space);
void onScrollingNewTarget(Layout::Tiled::CScrollingAlgorithm* self, SP<Layout::ITarget> target);
void scrollIntoView(const SP<SCard>& card);
void fitColumn(const SP<CPlaceholder>& slot, const PHLWINDOW& w);

}
