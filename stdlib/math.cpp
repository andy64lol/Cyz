#include <cmath>

extern "C" {

double cyz_math_sqrt(double x) { return std::sqrt(x); }
double cyz_math_pow(double a, double b) { return std::pow(a, b); }
double cyz_math_sin(double x) { return std::sin(x); }
double cyz_math_cos(double x) { return std::cos(x); }
double cyz_math_tan(double x) { return std::tan(x); }
int cyz_math_abs(int x) { return x < 0 ? -x : x; }
double cyz_math_floor(double x) { return std::floor(x); }
double cyz_math_ceil(double x) { return std::ceil(x); }

}