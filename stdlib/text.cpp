#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <cstring>
#include <string>

extern "C" {

static char* cyz_dup(const std::string& s) {
    char* out = (char*)std::malloc(s.size() + 1);
    std::memcpy(out, s.c_str(), s.size() + 1);
    return out;
}

char* cyz_text_trim(const char* s) {
    std::string v(s ? s : "");
    auto not_space = [](unsigned char c) { return !std::isspace(c); };
    auto begin = std::find_if(v.begin(), v.end(), not_space);
    auto end = std::find_if(v.rbegin(), v.rend(), not_space).base();
    return cyz_dup(std::string(begin, end));
}

char* cyz_text_upper(const char* s) {
    std::string v(s ? s : "");
    std::transform(v.begin(), v.end(), v.begin(), [](unsigned char c) { return (char)std::toupper(c); });
    return cyz_dup(v);
}

char* cyz_text_lower(const char* s) {
    std::string v(s ? s : "");
    std::transform(v.begin(), v.end(), v.begin(), [](unsigned char c) { return (char)std::tolower(c); });
    return cyz_dup(v);
}

char* cyz_text_replace(const char* s, const char* from, const char* to) {
    std::string v(s ? s : "");
    std::string f(from ? from : "");
    std::string t(to ? to : "");
    if (f.empty()) return cyz_dup(v);
    size_t pos = 0;
    while ((pos = v.find(f, pos)) != std::string::npos) {
        v.replace(pos, f.size(), t);
        pos += t.size();
    }
    return cyz_dup(v);
}

int cyz_text_starts_with(const char* s, const char* prefix) {
    std::string v(s ? s : ""), p(prefix ? prefix : "");
    return v.rfind(p, 0) == 0 ? 1 : 0;
}

int cyz_text_ends_with(const char* s, const char* suffix) {
    std::string v(s ? s : ""), q(suffix ? suffix : "");
    if (q.size() > v.size()) return 0;
    return v.compare(v.size() - q.size(), q.size(), q) == 0 ? 1 : 0;
}

}
