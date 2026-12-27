// What the fingers let go of on its way to its place while Reduce motion is on: a distance that shrinks to nothing, never past it and never growing first.
#pragma once
#include "common.hpp"

#include <chrono>

namespace mars_swipe {

class CLanding {
  public:
    CLanding() = default;
    CLanding(double left, double closing, double near);

    double step();

  private:
    double                                m_left    = 0;
    double                                m_closing = 0;
    double                                m_near    = 0;
    std::chrono::steady_clock::time_point m_stepped;
};

}
