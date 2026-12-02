#ifndef __STYLE_H
#define __STYLE_H
#include "gtk/gtk.h"
#include "eek-renderer.h"

GtkCssProvider *squeek_load_style(void);
void squeek_reload_theme_style(EekRenderer *self);

#endif
