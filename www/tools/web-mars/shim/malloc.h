#pragma once

#include_next <malloc.h>

inline int malloc_trim(size_t)
{
    return 0;
}
