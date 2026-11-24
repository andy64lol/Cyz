#include <zlib.h>
#include <cstdlib>
#include <cstring>

extern "C" {

char* cyz_compress(const char* data) {
    if (!data) return nullptr;
    uLong srcLen = (uLong)strlen(data);
    uLong destLen = compressBound(srcLen);
    unsigned char* dest = (unsigned char*)std::malloc(destLen);
    if (compress(dest, &destLen, (const unsigned char*)data, srcLen) != Z_OK) {
        std::free(dest);
        return nullptr;
    }
    char* out = (char*)std::malloc(destLen + 1);
    std::memcpy(out, dest, destLen);
    out[destLen] = 0;
    std::free(dest);
    return out;
}

char* cyz_decompress(const char* data) {
    if (!data) return nullptr;
    uLong srcLen = (uLong)strlen(data);
    uLong cap = srcLen * 4 + 64;
    unsigned char* dest = (unsigned char*)std::malloc(cap);
    int ret;
    do {
        uLong destLen = cap;
        ret = uncompress(dest, &destLen, (const unsigned char*)data, srcLen);
        if (ret == Z_BUF_ERROR) {
            cap *= 2;
            dest = (unsigned char*)std::realloc(dest, cap);
        } else if (ret == Z_OK) {
            char* out = (char*)std::malloc(destLen + 1);
            std::memcpy(out, dest, destLen);
            out[destLen] = 0;
            std::free(dest);
            return out;
        } else {
            std::free(dest);
            return nullptr;
        }
    } while (ret == Z_BUF_ERROR);
    std::free(dest);
    return nullptr;
}

}
