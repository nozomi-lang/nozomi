// Only for the check of `race.py`: this counts how often `main.cpp` asks for memory, and says so
// at the end.

#include <cstdio>
#include <cstdlib>
#include <new>

static unsigned long asked = 0;

static struct AtTheEnd {
    ~AtTheEnd() { std::fprintf(stderr, "%lu\n", asked); }
} at_the_end;

void* operator new(std::size_t size) {
    asked++;
    if (void* block = std::malloc(size)) return block;
    throw std::bad_alloc();
}

void operator delete(void* block) noexcept { std::free(block); }
void operator delete(void* block, std::size_t) noexcept { std::free(block); }
