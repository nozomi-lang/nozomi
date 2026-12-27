#include <cmath>
#include <cstddef>
#include <cstdio>
#include <vector>

// Multiplying and adding in one step would take longer here.
#pragma STDC FP_CONTRACT OFF

using Vector = std::vector<double>;

static double cell(size_t row, size_t column) {
    return 1.0 / static_cast<double>((row + column) * (row + column + 1) / 2 + row + 1);
}

static Vector times(const Vector& v) {
    Vector out(v.size());
    for (size_t row = 0; row < v.size(); ++row) {
        double sum = 0.0;
        for (size_t column = 0; column < v.size(); ++column) sum += cell(row, column) * v[column];
        out[row] = sum;
    }
    return out;
}

// The same with rows and columns the other way round.
static Vector times_turned(const Vector& v) {
    Vector out(v.size());
    for (size_t row = 0; row < v.size(); ++row) {
        double sum = 0.0;
        for (size_t column = 0; column < v.size(); ++column) sum += cell(column, row) * v[column];
        out[row] = sum;
    }
    return out;
}

static Vector times_both(const Vector& v) {
    return times_turned(times(v));
}

int main() {
    constexpr size_t SIZE = 1000;
    Vector u(SIZE, 1.0), v;
    for (int i = 0; i < 10; ++i) {
        v = times_both(u);
        u = times_both(v);
    }

    double uv = 0.0, vv = 0.0;
    for (size_t i = 0; i < SIZE; ++i) {
        uv += u[i] * v[i];
        vv += v[i] * v[i];
    }
    std::printf("%.9f\n", std::sqrt(uv / vv));
}
