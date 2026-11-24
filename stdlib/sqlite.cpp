#include <sqlite3.h>
#include <vector>
#include <string>
#include <cstdlib>
#include <cstring>

static std::vector<sqlite3*> handles;

extern "C" {

long long cyz_sqlite_open(const char* path) {
    sqlite3* db = nullptr;
    if (sqlite3_open(path, &db) != SQLITE_OK) {
        if (db) sqlite3_close(db);
        return -1;
    }
    handles.push_back(db);
    return (long long)(handles.size() - 1);
}

int cyz_sqlite_exec(long long h, const char* sql) {
    if (h < 0 || (size_t)h >= handles.size()) return 0;
    char* err = nullptr;
    int rc = sqlite3_exec(handles[h], sql, nullptr, nullptr, &err);
    if (err) sqlite3_free(err);
    return rc == SQLITE_OK ? 1 : 0;
}

char* cyz_sqlite_query(long long h, const char* sql) {
    if (h < 0 || (size_t)h >= handles.size()) return nullptr;
    sqlite3_stmt* stmt = nullptr;
    if (sqlite3_prepare_v2(handles[h], sql, -1, &stmt, nullptr) != SQLITE_OK) return nullptr;
    std::string out;
    while (sqlite3_step(stmt) == SQLITE_ROW) {
        int cols = sqlite3_column_count(stmt);
        for (int i = 0; i < cols; i++) {
            const unsigned char* t = sqlite3_column_text(stmt, i);
            if (t) out += (const char*)t;
            if (i + 1 < cols) out += "|";
        }
        out += "\n";
    }
    sqlite3_finalize(stmt);
    char* r = (char*)std::malloc(out.size() + 1);
    std::memcpy(r, out.c_str(), out.size() + 1);
    return r;
}

void cyz_sqlite_close(long long h) {
    if (h < 0 || (size_t)h >= handles.size()) return;
    if (handles[h]) sqlite3_close(handles[h]);
    handles[h] = nullptr;
}

}
