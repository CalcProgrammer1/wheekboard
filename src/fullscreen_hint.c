#include "fullscreen_hint.h"

#include <gtk/gtk.h>
#include <gdk/gdk.h>

static GtkWidget *hint_window = NULL;

static void
apply_input_passthrough(GtkWidget *w)
{
    GdkWindow *gdkwin = gtk_widget_get_window(w);
    if (gdkwin == NULL) {
        return;
    }
    gdk_window_set_pass_through(gdkwin, TRUE);
    cairo_region_t *empty = cairo_region_create();
    gdk_window_input_shape_combine_region(gdkwin, empty, 0, 0);
    cairo_region_destroy(empty);
}

static void
on_realize(GtkWidget *w, gpointer user_data)
{
    apply_input_passthrough(w);
}

static gboolean
idle_passthrough(gpointer user_data)
{
    apply_input_passthrough(hint_window);
    return G_SOURCE_REMOVE;
}

static void
ensure_hint_window(void)
{
    if (hint_window != NULL) {
        return;
    }

    hint_window = gtk_window_new(GTK_WINDOW_TOPLEVEL);
    gtk_window_set_title(GTK_WINDOW(hint_window), "Squeekboard Fullscreen Hint");
    gtk_window_set_decorated(GTK_WINDOW(hint_window), FALSE);
    gtk_window_set_deletable(GTK_WINDOW(hint_window), FALSE);
    gtk_window_set_skip_taskbar_hint(GTK_WINDOW(hint_window), FALSE);
    gtk_window_set_skip_pager_hint(GTK_WINDOW(hint_window), TRUE);
    gtk_window_set_accept_focus(GTK_WINDOW(hint_window), FALSE);
    gtk_window_set_focus_on_map(GTK_WINDOW(hint_window), FALSE);
    gtk_window_set_keep_above(GTK_WINDOW(hint_window), TRUE);
    gtk_widget_set_app_paintable(hint_window, TRUE);
    gtk_widget_set_opacity(hint_window, 0.0);

    g_signal_connect(hint_window, "realize", G_CALLBACK(on_realize), NULL);

    gtk_window_fullscreen(GTK_WINDOW(hint_window));
}

void
fullscreen_hint_show(void)
{
    ensure_hint_window();
    gtk_widget_show_all(hint_window);
    gtk_window_fullscreen(GTK_WINDOW(hint_window));

    apply_input_passthrough(hint_window);
    g_idle_add(idle_passthrough, NULL);
}

void
fullscreen_hint_hide(void)
{
    if (hint_window != NULL) {
        gtk_widget_hide(hint_window);
    }
}
