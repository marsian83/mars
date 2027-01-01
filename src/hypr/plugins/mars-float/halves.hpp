// Windows that fill a half or a quarter of a floating workspace. They share its area: pulling the gap
// between them resizes both sides, and they follow the area when the bar, the dock or the screen changes.
#pragma once
#include "common.hpp"
#include "part.hpp"

namespace mars_float::halves {

    std::optional<SPart> partOf(const PHLWINDOW& w);
    std::optional<CBox>  homeOf(const PHLWINDOW& w);
    void                 setHome(const PHLWINDOW& w, const CBox& home);
    PHLWINDOW            windowIn(const PHLWORKSPACE& ws, const SPart& part, const PHLWINDOW& except);
    SSplit               splitOn(const PHLWORKSPACE& ws);
    CBox                 outerOf(const PHLWINDOW& w, const CBox& box);
    // no window: one not open yet, whose own limits nobody knows
    CBox                 boxFor(const PHLWINDOW& w, const PHLWORKSPACE& ws, const SPart& part, const SSplit& split);

    void                 put(const PHLWINDOW& w, const SPart& part, const SSplit& split, const std::optional<CBox>& home = std::nullopt);
    void                 putBack(const PHLWINDOW& w);
    void                 forget(const PHLWINDOW& w);
    void                 closed(const PHLWINDOW& w);
    void                 clear();

    bool                 refit(const PHLWINDOW& w);
    void                 refitLater();
    void                 giveAgain(const PHLWINDOW& w);
    void                 dropMoved();
    void                 carried(const PHLWINDOW& w);

    void                 edgePulled(const PHLWINDOW& w);
    void                 edgeLetGo(const PHLWINDOW& w);

}
