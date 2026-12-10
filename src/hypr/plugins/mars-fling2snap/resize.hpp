// mars-fling2snap: a border grab resizes the edge under the pointer, and a resize stops a floating window's edges at the screen's usable area.
#pragma once
#include "common.hpp"

namespace mars_fling2snap {

    std::optional<Layout::eRectCorner> edgeUnderPointer(const SP<Layout::ITarget>& target);
    std::optional<SRect>               boxBeforeResize(const SP<Layout::ITarget>& target);
    std::optional<CBox>                keptInside(const SP<Layout::ITarget>& target, const SRect& before);

}
