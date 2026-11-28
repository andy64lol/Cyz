#include <stdint.h>

int64_t cyz_bits_and(int64_t a, int64_t b) { return a & b; }
int64_t cyz_bits_or(int64_t a, int64_t b) { return a | b; }
int64_t cyz_bits_xor(int64_t a, int64_t b) { return a ^ b; }
int64_t cyz_bits_not(int64_t a) { return ~a; }
uint64_t cyz_bits_shl(uint64_t v, int32_t n) { return v << (n & 63); }
uint64_t cyz_bits_shr(uint64_t v, int32_t n) { return v >> (n & 63); }
int32_t cyz_bits_popcount(uint64_t v) {
    int32_t n = 0;
    while (v) { n += (int32_t)(v & 1); v >>= 1; }
    return n;
}
