#include "input-method-unstable-v1-client-protocol.h"
#include "virtual-keyboard-unstable-v1-client-protocol.h"

#include <glib.h>
#include <string.h>
#include <unistd.h>
#include "submission.h"

struct imservice;

void imservice_handle_input_method_activate(void *data, struct zwp_input_method_v1 *input_method,
                                           struct zwp_input_method_context_v1 *context);
void imservice_handle_input_method_deactivate(void *data, struct zwp_input_method_v1 *input_method,
                                            struct zwp_input_method_context_v1 *context);

void imservice_handle_surrounding_text(void *data, struct zwp_input_method_context_v1 *context,
                                       const char *text, uint32_t cursor, uint32_t anchor);
void imservice_handle_content_type(void *data, struct zwp_input_method_context_v1 *context,
                                  uint32_t hint, uint32_t purpose);
void imservice_handle_commit_state(void *data, struct zwp_input_method_context_v1 *context,
                                  uint32_t serial);
void imservice_handle_reset(void *data, struct zwp_input_method_context_v1 *context);

void imservice_handle_invoke_action(void *data, struct zwp_input_method_context_v1 *context,
                                   uint32_t button, uint32_t index) {
    (void)data; (void)context; (void)button; (void)index;
}

void imservice_handle_preferred_language(void *data, struct zwp_input_method_context_v1 *context,
                                       const char *language) {
    (void)data; (void)context; (void)language;
}

static const struct zwp_input_method_v1_listener input_method_listener = {
    .activate = imservice_handle_input_method_activate,
    .deactivate = imservice_handle_input_method_deactivate,
};

static const struct zwp_input_method_context_v1_listener context_listener = {
    .surrounding_text = imservice_handle_surrounding_text,
    .reset = imservice_handle_reset,
    .content_type = imservice_handle_content_type,
    .invoke_action = imservice_handle_invoke_action,
    .commit_state = imservice_handle_commit_state,
    .preferred_language = imservice_handle_preferred_language,
};

static void
grabbed_keyboard_keymap(void *data, struct wl_keyboard *keyboard, uint32_t format,
                        int32_t fd, uint32_t size)
{
    (void)data;
    (void)keyboard;
    (void)format;
    (void)size;
    if (fd >= 0) {
        close(fd);
    }
}

static void
grabbed_keyboard_enter(void *data, struct wl_keyboard *keyboard, uint32_t serial,
                       struct wl_surface *surface, struct wl_array *keys)
{
    (void)data;
    (void)keyboard;
    (void)serial;
    (void)surface;
    (void)keys;
}

static void
grabbed_keyboard_leave(void *data, struct wl_keyboard *keyboard, uint32_t serial,
                       struct wl_surface *surface)
{
    (void)data;
    (void)keyboard;
    (void)serial;
    (void)surface;
}

static void
grabbed_keyboard_key(void *data, struct wl_keyboard *keyboard, uint32_t serial,
                     uint32_t time, uint32_t key, uint32_t state)
{
    (void)keyboard;
    zwp_input_method_context_v1_key(data, serial, time, key, state);
}

static void
grabbed_keyboard_modifiers(void *data, struct wl_keyboard *keyboard, uint32_t serial,
                           uint32_t depressed, uint32_t latched, uint32_t locked,
                           uint32_t group)
{
    (void)keyboard;
    zwp_input_method_context_v1_modifiers(data, serial, depressed, latched, locked, group);
}

static void
grabbed_keyboard_repeat_info(void *data, struct wl_keyboard *keyboard, int32_t rate,
                             int32_t delay)
{
    (void)data;
    (void)keyboard;
    (void)rate;
    (void)delay;
}

static const struct wl_keyboard_listener grabbed_keyboard_listener = {
    .keymap = grabbed_keyboard_keymap,
    .enter = grabbed_keyboard_enter,
    .leave = grabbed_keyboard_leave,
    .key = grabbed_keyboard_key,
    .modifiers = grabbed_keyboard_modifiers,
    .repeat_info = grabbed_keyboard_repeat_info,
};

/// Un-inlined
struct zwp_input_method_v1 *imservice_manager_get_input_method(struct zwp_input_method_v1 *im) {
    return im;
}

/// Un-inlined to let Rust link to it
void imservice_connect_listeners(struct zwp_input_method_v1 *im, struct imservice* imservice) {
    zwp_input_method_v1_add_listener(im, &input_method_listener, imservice);
}

void imservice_connect_context_listeners(struct zwp_input_method_context_v1 *ctx, struct imservice* imservice) {
    zwp_input_method_context_v1_add_listener(ctx, &context_listener, imservice);
}

void
eek_input_method_commit_string(struct zwp_input_method_context_v1 *ctx, uint32_t serial, const char *text)
{
    zwp_input_method_context_v1_commit_string(ctx, serial, text);
}

void
eek_input_method_delete_surrounding_text(struct zwp_input_method_context_v1 *ctx, int32_t index, uint32_t length) {
    zwp_input_method_context_v1_delete_surrounding_text(ctx, index, length);
};

void
eek_input_method_key(struct zwp_input_method_context_v1 *ctx, uint32_t serial, uint32_t time, uint32_t key, uint32_t state) {
    zwp_input_method_context_v1_key(ctx, serial, time, key, state);
}

void
eek_input_method_modifiers(struct zwp_input_method_context_v1 *ctx, uint32_t serial, uint32_t depressed, uint32_t latched, uint32_t locked, uint32_t group) {
    zwp_input_method_context_v1_modifiers(ctx, serial, depressed, latched, locked, group);
}


void
eek_input_method_keysym(struct zwp_input_method_context_v1 *ctx, uint32_t serial, uint32_t time, uint32_t sym, uint32_t state, uint32_t modifiers) {
    zwp_input_method_context_v1_keysym(ctx, serial, time, sym, state, modifiers);
}

struct wl_keyboard *
eek_input_method_grab_keyboard(struct zwp_input_method_context_v1 *ctx)
{
    struct wl_keyboard *keyboard = zwp_input_method_context_v1_grab_keyboard(ctx);
    if (!keyboard) {
        g_warning("Failed to create grabbed keyboard");
        return NULL;
    }
    if (wl_keyboard_add_listener(keyboard, &grabbed_keyboard_listener, ctx) < 0) {
        g_warning("Failed to add listener to grabbed keyboard");
        wl_keyboard_destroy(keyboard);
        return NULL;
    }
    return keyboard;
}

void
eek_input_method_destroy_keyboard(struct wl_keyboard *keyboard)
{
    if (keyboard) {
        wl_keyboard_destroy(keyboard);
    }
}

void
eek_input_method_commit(struct zwp_input_method_context_v1 *ctx, uint32_t serial)
{
    /* v1 has no separate commit; commit_string carries serial. No-op. */
    (void)ctx; (void)serial;
}

/// Declared explicitly because _destroy is inline,
/// making it unavailable in Rust
void imservice_destroy_im(struct zwp_input_method_context_v1 *ctx) {
    if (ctx) { zwp_input_method_context_v1_destroy(ctx); }
}
