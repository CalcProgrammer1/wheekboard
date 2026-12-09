#include <fcntl.h>
#include <linux/input.h>
#include <linux/uinput.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>

/// Create a uinput device for mouse input (supports relative motion and button events)
int
uinput_mouse_create_device(void) {
    int fd = open("/dev/uinput", O_WRONLY | O_NONBLOCK);
    if (fd < 0) {
        return -1;
    }
    
    // Enable EV_KEY for button events and EV_REL for relative motion
    ioctl(fd, UI_SET_EVBIT, EV_KEY);
    ioctl(fd, UI_SET_EVBIT, EV_REL);
    ioctl(fd, UI_SET_EVBIT, EV_SYN);
    
    // Enable mouse button bits
    ioctl(fd, UI_SET_KEYBIT, BTN_LEFT);
    ioctl(fd, UI_SET_KEYBIT, BTN_RIGHT);
    ioctl(fd, UI_SET_KEYBIT, BTN_MIDDLE);
    if (BTN_SIDE >= BTN_LEFT) ioctl(fd, UI_SET_KEYBIT, BTN_SIDE);
    if (BTN_EXTRA >= BTN_LEFT) ioctl(fd, UI_SET_KEYBIT, BTN_EXTRA);
    if (BTN_FORWARD >= BTN_LEFT) ioctl(fd, UI_SET_KEYBIT, BTN_FORWARD);
    if (BTN_BACK >= BTN_LEFT) ioctl(fd, UI_SET_KEYBIT, BTN_BACK);
    
    // Enable relative motion axes
    ioctl(fd, UI_SET_RELBIT, REL_X);
    ioctl(fd, UI_SET_RELBIT, REL_Y);
    ioctl(fd, UI_SET_RELBIT, REL_WHEEL);
    ioctl(fd, UI_SET_RELBIT, REL_HWHEEL);
    
    struct uinput_user_dev udev;
    memset(&udev, 0, sizeof(udev));
    strcpy(udev.name, "squeekboard-mouse");
    udev.id.bustype = BUS_USB;
    udev.id.vendor = 0x1234;
    udev.id.product = 0x5679;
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

/// Send a relative motion event (for mouse movement)
void
uinput_mouse_send_rel(int fd, uint32_t code, int32_t value) {
    if (fd < 0) return;
    struct input_event ev;
    memset(&ev, 0, sizeof(ev));
    ev.type = EV_REL;
    ev.code = code;
    ev.value = value;
    write(fd, &ev, sizeof(ev));
    memset(&ev, 0, sizeof(ev));
    ev.type = EV_SYN;
    ev.code = SYN_REPORT;
    ev.value = 0;
    write(fd, &ev, sizeof(ev));
}

/// Send a mouse button event
void
uinput_mouse_send_button(int fd, uint32_t code, uint32_t state) {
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

/// Destroy mouse uinput device
void
uinput_mouse_destroy(int fd) {
    if (fd >= 0) {
        ioctl(fd, UI_DEV_DESTROY);
        close(fd);
    }
}