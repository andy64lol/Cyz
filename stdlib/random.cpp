#include <cstdlib>
#include <ctime>

extern "C" {

int cyz_rand() { return std::rand(); }
void cyz_srand(unsigned seed) { std::srand(seed); }
int cyz_rand_range(int lo, int hi) { return lo + (std::rand() % (hi - lo + 1)); }

}
