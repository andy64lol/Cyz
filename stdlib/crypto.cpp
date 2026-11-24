#include <openssl/sha.h>
#include <openssl/md5.h>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <iomanip>

extern "C" {

char* cyz_crypto_sha256(const char* data) {
    if (!data) return nullptr;
    unsigned char hash[SHA256_DIGEST_LENGTH];
    SHA256((const unsigned char*)data, strlen(data), hash);
    std::ostringstream ss;
    for (int i = 0; i < SHA256_DIGEST_LENGTH; i++) ss << std::hex << std::setw(2) << std::setfill('0') << (int)hash[i];
    std::string s = ss.str();
    char* out = (char*)std::malloc(s.size() + 1);
    std::memcpy(out, s.c_str(), s.size() + 1);
    return out;
}

char* cyz_crypto_md5(const char* data) {
    if (!data) return nullptr;
    unsigned char hash[MD5_DIGEST_LENGTH];
    MD5((const unsigned char*)data, strlen(data), hash);
    std::ostringstream ss;
    for (int i = 0; i < MD5_DIGEST_LENGTH; i++) ss << std::hex << std::setw(2) << std::setfill('0') << (int)hash[i];
    std::string s = ss.str();
    char* out = (char*)std::malloc(s.size() + 1);
    std::memcpy(out, s.c_str(), s.size() + 1);
    return out;
}

}
