#pragma once
#include "common.hpp"
#include "mars_hypr/spring_curve.hpp"

#include <hyprutils/animation/AnimationConfig.hpp>

namespace mars_float {

    SP<Hyprutils::Animation::SAnimationPropertyConfig> springOn(const char* node, const std::string& name, const mars_hypr::SSpring& spring);

}
