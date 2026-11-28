#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <string>

extern "C" {

static char* cyz_dup(const std::string& s) {
    char* out = (char*)std::malloc(s.size() + 1);
    std::memcpy(out, s.c_str(), s.size() + 1);
    return out;
}

int cyz_fs_mkdir(const char* path) {
    if (!path || !*path) return 0;
    std::error_code ec;
    return std::filesystem::create_directories(path, ec) || (!ec && std::filesystem::exists(path, ec)) ? 1 : 0;
}

int cyz_fs_remove(const char* path) {
    if (!path || !*path) return 0;
    std::error_code ec;
    return std::filesystem::remove(path, ec) && !ec ? 1 : 0;
}

int cyz_fs_exists(const char* path) {
    if (!path || !*path) return 0;
    std::error_code ec;
    return std::filesystem::exists(path, ec) && !ec ? 1 : 0;
}

char* cyz_fs_list(const char* path) {
    std::string out;
    std::error_code ec;
    std::filesystem::directory_iterator it(path ? path : ".", ec);
    if (ec) return cyz_dup(out);
    for (const auto& entry : it) {
        out += entry.path().filename().string();
        out += '\n';
    }
    return cyz_dup(out);
}

}
