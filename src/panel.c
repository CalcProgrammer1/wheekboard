#include "eekboard/eekboard-context-service.h"
#include "wayland.h"
#include "panel.h"

#include <gdk/gdkwayland.h>

// Called from rust
/// Hides the panel widget
void
panel_manager_hide(struct panel_manager *self)
{
    if (self->window) {
        gtk_widget_hide (GTK_WIDGET (self->window));
    }
    
    // Clear the fractional scale so we can get a fresh scale when showing again.
    // This is needed because if screens are turned off/on while the panel is hidden,
    // the compositor might send preferred_scale events for the old surface,
    // but we need to query the new scale when the panel is shown again.
    if (self->fractional_scale) {
        wp_fractional_scale_v1_destroy(self->fractional_scale);
        self->fractional_scale = NULL;
    }
}

static void
on_destroy (struct panel_manager *self, GtkWidget *widget)
{
    // Called when the window is destroyed
    // Clear the window pointer to prevent dangling pointer access
    self->window = NULL;
    // The keyboard widget is a child of this window, so GTK destroys it
    // together with the window.  Clear our pointer as well so we don't keep
    // a dangling reference to a freed widget.
    self->widget = NULL;
}


/// panel::Manager. Only needed for this callback
struct squeek_panel_manager;

/// Calls back into Rust
void squeek_panel_manager_configured(struct squeek_panel_manager *mgr, uint32_t width, uint32_t height);

static void
on_surface_configure(struct squeek_panel_manager *self, PhoshLayerSurface *surface)
{
    gint width;
    gint height;
    g_return_if_fail (PHOSH_IS_LAYER_SURFACE (surface));

    g_object_get(G_OBJECT(surface),
                 "configured-width", &width,
                 "configured-height", &height,
                 NULL);
    gtk_widget_queue_draw(GTK_WIDGET(surface));
    squeek_panel_manager_configured(self, width, height);
}

/// Called by the compositor via wp_fractional_scale_v1 when the preferred
/// scale for our surface changes.  Updates the Rust OutputState so the
/// panel height is recomputed with the correct fractional scale factor.
static void
on_preferred_scale(void *data, struct wp_fractional_scale_v1 *fs, uint32_t scale)
{
    struct panel_manager *self = data;
    if (!self->current_output) {
        return;
    }
    squeek_outputs_set_fractional_scale(
        squeek_wayland->outputs,
        self->current_output,
        scale
    );
}

static const struct wp_fractional_scale_v1_listener fractional_scale_listener = {
    .preferred_scale = on_preferred_scale,
};

/// Creates or recreates the wp_fractional_scale_v1 for the surface,
/// so we get preferred_scale events from the compositor.
static void
setup_fractional_scale(struct panel_manager *self)
{
    if (!squeek_wayland || !squeek_wayland->fractional_scale_manager) {
        return;
    }
    if (!self->window) {
        return;
    }

    struct wl_surface *surface = phosh_layer_surface_get_wl_surface(self->window);
    if (!surface) {
        return;
    }
    if (self->fractional_scale) {
        return;
    }

    self->fractional_scale = wp_fractional_scale_manager_v1_get_fractional_scale(
        squeek_wayland->fractional_scale_manager,
        surface
    );
    if (self->fractional_scale) {
        wp_fractional_scale_v1_add_listener(
            self->fractional_scale,
            &fractional_scale_listener,
            self
        );
        /* Commit the surface to request configuration from compositor */
        wl_surface_commit(surface);
        
        /* Flush to send the commit to the compositor */
        wl_display_flush(
            gdk_wayland_display_get_wl_display(gdk_display_get_default())
        );
        
        /* Roundtrip to wait for all pending events including preferred_scale.
         * This ensures the compositor has sent us the scale before we proceed.
         */
        wl_display_roundtrip(
            gdk_wayland_display_get_wl_display(gdk_display_get_default())
        );
    }
}

static void
make_widget (struct panel_manager *self)
{
    if (self->widget) {
        g_error("Widget already present");
    }
    self->widget = eek_gtk_keyboard_new (self->state, self->submission, self->state_manager, self->popover);

    gtk_widget_set_has_tooltip (self->widget, TRUE);
    gtk_container_add (GTK_CONTAINER(self->window), self->widget);
    gtk_widget_show_all(self->widget);
}


// Called also from rust
/// Updates the size
void
panel_manager_resize (struct panel_manager *self, uint32_t height)
{
    phosh_layer_surface_set_size(self->window, 0, height);
    phosh_layer_surface_set_exclusive_zone(self->window, height);
    phosh_layer_surface_wl_surface_commit(self->window);
}

// Called from rust
/// Creates a new panel widget
void
panel_manager_request_widget (struct panel_manager *self, struct wl_output *output, uint32_t height, struct squeek_panel_manager *mgr)
{
    if (!self->window) {
        self->window = g_object_new (
            PHOSH_TYPE_LAYER_SURFACE,
            "layer-shell", squeek_wayland->layer_shell,
            "wl-output", output,
            "height", height,
            "anchor", ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM
            | ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT
            | ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT,
            "layer", ZWLR_LAYER_SHELL_V1_LAYER_TOP,
            "kbd-interactivity", FALSE,
            "exclusive-zone", height,
            "namespace", "osk",
            NULL
        );
        g_object_connect (self->window,
            "swapped-signal::destroy", G_CALLBACK(on_destroy), self,
            "swapped-signal::configured", G_CALLBACK(on_surface_configure), mgr,
            NULL);
        // The properties below are just to make hacking easier.
        // The way we use layer-shell overrides some,
        // and there's no space in the protocol for others.
        // Those may still be useful in the future,
        // or for hacks with regular windows.
        gtk_widget_set_can_focus (GTK_WIDGET(self->window), FALSE);
        g_object_set (G_OBJECT(self->window), "accept_focus", FALSE, NULL);
        gtk_window_set_title (GTK_WINDOW(self->window), "Wheekboard");
        gtk_window_set_icon_name (GTK_WINDOW(self->window), "wheekboard");
        gtk_window_set_keep_above (GTK_WINDOW(self->window), TRUE);
    } else if (self->current_output != output) {
        // The output has changed - we need to recreate the window on the new output
        // NOTE: We cannot change the output of an existing layer surface in the Wayland protocol.
        // The surface is bound to its wl-output for its lifetime.
        // So we must destroy and recreate the window.

        if (self->fractional_scale) {
            wp_fractional_scale_v1_destroy(self->fractional_scale);
            self->fractional_scale = NULL;
        }
        
        // Destroy the widget first if it exists
        if (self->widget) {
            gtk_widget_destroy(GTK_WIDGET(self->widget));
            self->widget = NULL;
        }
        
        // Hide the window
        if (self->window) {
            gtk_widget_hide(GTK_WIDGET(self->window));
        }
        
        // Destroy the window - this will trigger the "destroy" signal
        // which calls on_destroy, which sets self->window = NULL
        if (self->window) {
            gtk_widget_destroy(GTK_WIDGET(self->window));
        }
        
        // At this point, on_destroy has been called and self->window should be NULL
        // Verify that the window was properly destroyed
        if (self->window) {
            // If window still exists, force clear it
            gtk_widget_destroy(GTK_WIDGET(self->window));
        }
        
        // Create new window with the correct output
        self->window = g_object_new (
            PHOSH_TYPE_LAYER_SURFACE,
            "layer-shell", squeek_wayland->layer_shell,
            "wl-output", output,
            "height", height,
            "anchor", ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM
            | ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT
            | ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT,
            "layer", ZWLR_LAYER_SHELL_V1_LAYER_TOP,
            "kbd-interactivity", FALSE,
            "exclusive-zone", height,
            "namespace", "osk",
            NULL
        );
        g_object_connect (self->window,
            "swapped-signal::destroy", G_CALLBACK(on_destroy), self,
            "swapped-signal::configured", G_CALLBACK(on_surface_configure), mgr,
            NULL);
        gtk_widget_set_can_focus (GTK_WIDGET(self->window), FALSE);
        g_object_set (G_OBJECT(self->window), "accept_focus", FALSE, NULL);
        gtk_window_set_title (GTK_WINDOW(self->window), "Wheekboard");
        gtk_window_set_icon_name (GTK_WINDOW(self->window), "wheekboard");
        gtk_window_set_keep_above (GTK_WINDOW(self->window), TRUE);
    } else {
        panel_manager_resize(self, height);
    }

    panel_manager_set_output(self, output);

    if (!self->widget) {
        make_widget(self);
    }

    gtk_widget_show (GTK_WIDGET(self->window));

    // The layer surface only exposes its wl_surface after it is realized.
    // Install fractional scaling now; its event will request the corrected size.
    setup_fractional_scale(self);
}

struct panel_manager panel_manager_new(EekboardContextService *state, struct submission *submission, struct squeek_state_manager *state_manager, struct squeek_popover *popover)
{
    struct panel_manager mgr = {
        .state = state,
        .submission = submission,
        .window = NULL,
        .widget = NULL,
        .current_output = NULL,
        .state_manager = state_manager,
        .popover = popover,
        .fractional_scale = NULL,
    };
    return mgr;
}

void
panel_manager_set_output(struct panel_manager *self, struct wl_output *output)
{
    self->current_output = output;
}

GtkWidget *
panel_manager_get_widget(struct panel_manager *self)
{
    return self->widget;
}
