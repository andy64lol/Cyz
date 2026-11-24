#include <regex>
#include <cstring>

extern "C" {

int cyz_regex_match(const char* pattern, const char* text) {
    try {
        std::regex re(pattern);
        return std::regex_match(text, re) ? 1 : 0;
    } catch (...) {
        return 0;
    }
}

}
