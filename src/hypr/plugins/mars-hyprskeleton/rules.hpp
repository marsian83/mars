#pragma once
// Window rules read ahead: whether a launch can be placed, and where a floating window will land.
#include "common.hpp"

namespace mars_hyprskeleton {

struct SPlacement {
    bool                                 floating = false;
    std::optional<float>                 columnWidth = {};
    std::optional<Math::SExpressionVec2> size = {};
    std::optional<Math::SExpressionVec2> position = {};
    bool                                 byMarsFloat = false;
    std::string                          appClass = {};
};

std::expected<SPlacement, std::string> placementFor(const std::string& appClass, const PHLWORKSPACE& ws, bool focused);
std::expected<CBox, std::string> floatingBox(const SPlacement& plan, const PHLWORKSPACE& ws, const std::vector<CBox>& otherCards);
bool floatsWindows(const PHLWORKSPACE& ws);
void rememberSize(const std::string& appClass, const Vector2D& size);
void forgetSizes();

}
