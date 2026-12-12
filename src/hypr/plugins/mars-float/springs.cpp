#include "springs.hpp"
#include "mars_hypr/spring.hpp"

#include <hyprland/src/config/shared/animation/AnimationTree.hpp>

namespace mars_float {

    namespace {

        constexpr double ALPHA_STEPS = 255;

    }

    SP<Hyprutils::Animation::SAnimationPropertyConfig> springOn(const char* node, const std::string& name, const mars_hypr::SSpring& spring) {
        const auto CONFIG = Config::animationTree()->getAnimationPropertyConfig(node);
        const auto VALUES = CONFIG ? CONFIG->pValues.lock() : nullptr;
        if (!CONFIG)
            return nullptr;
        mars_hypr::registerSpring(name, spring, ALPHA_STEPS);
        return mars_hypr::springConfig(VALUES ? VALUES : CONFIG, "spring:" + name);
    }

}
