#pragma once

#include "eek/layersurface.h"
#include "src/layout.h"
#include "src/main.h"
#include "src/submission.h"

// Forward declaration for the fractional scale protocol
struct wp_fractional_scale_manager_v1;
struct wp_fractional_scale_v1;

// Stores the objects that the panel and its widget will refer to
struct panel_manager {
    EekboardContextService *state; // unowned
    /// Needed for instantiating the widget
    struct squeek_state_manager *state_manager; // shared reference
    struct squeek_popover *popover; // shared reference
    struct submission *submission; // unowned

    // both memoized - doesn't have to be, but bugs happen:
    // https://gitlab.gnome.org/World/Phosh/squeekboard/-/issues/343
    PhoshLayerSurface *window;
    GtkWidget *widget;

    // Those should be held in Rust
    struct wl_output *current_output;

    // Fractional scale support
    struct wp_fractional_scale_v1 *fractional_scale;
};

struct panel_manager panel_manager_new(EekboardContextService *state, struct submission *submission, struct squeek_state_manager *state_manager, struct squeek_popover *popover);

void panel_manager_set_output(struct panel_manager *self, struct wl_output *output);
GtkWidget *panel_manager_get_widget(struct panel_manager *self);
