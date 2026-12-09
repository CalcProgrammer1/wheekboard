#include "input-method-unstable-v1-client-protocol.h"
#include "virtual-keyboard-unstable-v1-client-protocol.h"

#include <fcntl.h>
#include <linux/input.h>
#include <linux/uinput.h>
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

void
eek_input_method_grab_keyboard(struct zwp_input_method_context_v1 *ctx)
{
    zwp_input_method_context_v1_grab_keyboard(ctx);
}

void
eek_input_method_commit(struct zwp_input_method_context_v1 *ctx, uint32_t serial)
{
    /* v1 has no separate commit; commit_string carries serial. No-op. */
    (void)ctx; (void)serial;
}


int
uinput_create_device(void) {
    int fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
    if (fd < 0) {
        return -1;
    }
    ioctl(fd, UI_SET_EVBIT, EV_KEY);
    ioctl(fd, UI_SET_EVBIT, EV_SYN);
    for (int i = 0; i < KEY_MAX; i++) {
        ioctl(fd, UI_SET_KEYBIT, i);
    }
    struct uinput_user_dev udev;
    memset(&udev, 0, sizeof(udev));
    strcpy(udev.name, "squeekboard-uinput");
    udev.id.bustype = BUS_USB;
    udev.id.vendor = 0x1234;
    udev.id.product = 0x5678;
    udev.id.version = 1;
    if (write(fd, &udev, sizeof(udev)) < 0) {
        close(fd);
        return -1;
    }
    if (ioctl(fd, UI_DEV_CREATE) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

void
uinput_send_key(int fd, uint32_t code, uint32_t state) {
    if (fd < 0) return;
    struct input_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.type = EV_KEY;
    ev.code = code;
    ev.value = state;
    write(fd, &ev, sizeof(ev));
    memset(&ev, 0, sizeof(ev));
    ev.type = EV_SYN;
    ev.code = SYN_REPORT;
    ev.value = 0;
    write(fd, &ev, sizeof(ev));
}

/// Destroy keyboard uinput device
void
uinput_destroy(int fd) {
    if (fd >= 0) {
        ioctl(fd, UI_DEV_DESTROY);
        close(fd);
    }
}

/// Declared explicitly because _destroy is inline,
/// making it unavailable in Rust
void imservice_destroy_im(struct zwp_input_method_context_v1 *ctx) {
    if (ctx) zwp_input_method_context_v1_destroy(ctx);
}
