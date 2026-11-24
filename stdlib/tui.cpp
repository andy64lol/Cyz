#include <ncurses.h>
#include <cstdlib>
#include <cstring>

extern "C" {

void cyz_tui_init() { initscr(); cbreak(); noecho(); }
void cyz_tui_end() { endwin(); }
void cyz_tui_clear() { clear(); }
void cyz_tui_refresh() { refresh(); }
void cyz_tui_print(int y, int x, const char* s) { mvprintw(y, x, "%s", s ? s : ""); }
int cyz_tui_getch() { return getch(); }

}
