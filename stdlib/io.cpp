#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <cstdarg>

extern "C" {

void cyz_io_printf(const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    std::vprintf(fmt, ap);
    va_end(ap);
}

char* cyz_io_input() {
    static char buf[4096];
    if (!std::fgets(buf, sizeof(buf), stdin)) {
        buf[0] = 0;
    }
    size_t n = std::strlen(buf);
    if (n && buf[n - 1] == '\n') buf[n - 1] = 0;
    char* out = (char*)std::malloc(n + 1);
    std::memcpy(out, buf, n + 1);
    return out;
}

}
