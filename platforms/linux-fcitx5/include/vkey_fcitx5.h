#ifndef VKEY_FCITX5_H
#define VKEY_FCITX5_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct FcitxSession FcitxSession;

typedef enum VKeyFcitxActionKind {
    VKEY_FCITX_PASS_THROUGH = 0,
    VKEY_FCITX_UPDATE_PREEDIT = 1,
    VKEY_FCITX_COMMIT_TEXT = 2,
    VKEY_FCITX_DIRECT_REPLACE = 3,
    VKEY_FCITX_TOGGLED_MODE = 4,
} VKeyFcitxActionKind;

typedef struct VKeyFcitxAction {
    VKeyFcitxActionKind kind;
    char *text;
    uint32_t delete_surrounding_chars;
    int pass_key;
    int show_underline;
    int is_vietnamese;
} VKeyFcitxAction;

FcitxSession *vkey_fcitx_session_new(void);
void vkey_fcitx_session_free(FcitxSession *session);

/* Returns non-zero if the session starts in Vietnamese mode. */
int vkey_fcitx_activate(FcitxSession *session, const char *app_id);

/* In-place replacement needs the text around the caret before every key, and before
 * vkey_fcitx_finish and vkey_fcitx_toggle_mode. */
int vkey_fcitx_wants_surrounding(const FcitxSession *session);
void vkey_fcitx_set_surrounding(FcitxSession *session,
                                const char *text, /* NULL if unknown */
                                uint32_t caret,
                                uint32_t anchor);

/* Finish the current word because the user switches input method. */
VKeyFcitxAction vkey_fcitx_finish(FcitxSession *session);
void vkey_fcitx_reset(FcitxSession *session);

/* Returns the clipboard as UTF-8, or NULL if it cannot be read. The text must stay valid until
 * vkey_fcitx_process_key returns. Must not throw. */
typedef const char *(*VKeyReadClipboard)(void *context);

/* read_clipboard may be NULL. It is called only if a macro needs the clipboard. */
VKeyFcitxAction vkey_fcitx_process_key(FcitxSession *session,
                                       uint32_t keysym,
                                       uint32_t state,
                                       int is_release,
                                       VKeyReadClipboard read_clipboard,
                                       void *context);

VKeyFcitxAction vkey_fcitx_toggle_mode(FcitxSession *session);
int vkey_fcitx_is_vi(const FcitxSession *session);
void vkey_fcitx_free_str(char *str);

#ifdef __cplusplus
}
#endif

#endif /* VKEY_FCITX5_H */
