#include <fstream>
#include <cstdlib>
#include <cstring>
#include <sstream>
#include <cstdio>

extern "C" {

char* cyz_file_read(const char* path) {
    std::ifstream f(path, std::ios::binary);
    if (!f) return nullptr;
    std::ostringstream ss;
    ss << f.rdbuf();
    std::string s = ss.str();
    char* out = (char*)std::malloc(s.size() + 1);
    std::memcpy(out, s.c_str(), s.size() + 1);
    return out;
}

int cyz_file_write(const char* path, const char* data) {
    std::ofstream f(path, std::ios::binary | std::ios::trunc);
    if (!f) return 0;
    f << data;
    return f.good() ? 1 : 0;
}

int cyz_file_exists(const char* path) {
    std::ifstream f(path);
    return f.good() ? 1 : 0;
}

}
