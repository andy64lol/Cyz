#include <cstdlib>
#include <cstring>

static const char b64[] = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

extern "C" {

char* cyz_b64_encode(const char* s) {
    size_t n = strlen(s);
    size_t outlen = 4 * ((n + 2) / 3);
    char* out = (char*)malloc(outlen + 1);
    size_t j = 0;
    for (size_t i = 0; i < n; i += 3) {
        unsigned v = (unsigned char)s[i] << 16;
        if (i + 1 < n) v |= (unsigned char)s[i+1] << 8;
        if (i + 2 < n) v |= (unsigned char)s[i+2];
        out[j++] = b64[(v >> 18) & 63];
        out[j++] = b64[(v >> 12) & 63];
        out[j++] = (i + 1 < n) ? b64[(v >> 6) & 63] : '=';
        out[j++] = (i + 2 < n) ? b64[v & 63] : '=';
    }
    out[j] = 0;
    return out;
}

}

