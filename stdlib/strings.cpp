#include <cstring>
#include <cstdlib>

extern "C" {

int cyz_str_len(const char* s) { return (int)std::strlen(s); }
int cyz_str_cmp(const char* a, const char* b) { return std::strcmp(a, b); }
char* cyz_str_concat(const char* a, const char* b) {
    size_t la = std::strlen(a), lb = std::strlen(b);
    char* out = (char*)std::malloc(la + lb + 1);
    std::memcpy(out, a, la);
    std::memcpy(out + la, b, lb + 1);
    return out;
}

}
