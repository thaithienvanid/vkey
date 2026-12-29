#ifndef VKEY_IMK_BRIDGE_H
#define VKEY_IMK_BRIDGE_H

#include <stddef.h>
#include <stdint.h>

typedef struct ClientSession ClientSession;

typedef enum {
    VKeyActionPassThrough = 0,
    VKeyActionSetMarkedText = 1,
    VKeyActionCommitText = 2,
    VKeyActionDirectReplace = 3,
    VKeyActionToggledMode = 4,
} VKeyActionKind;

typedef struct {
    VKeyActionKind kind;
    size_t replace_utf16_len;
    char *text;
    char *expected_old_text;
    int pass_key;
    int is_vietnamese;
} VKeyAction;

typedef enum {
    VKeyPlanReplace = 0,
    VKeyPlanGiveUp = 1,
    VKeyPlanUnsupported = 2,
} VKeyPlanKind;

typedef struct {
    VKeyPlanKind kind;
    size_t location;
    size_t length;
} VKeyPlan;

extern ClientSession *vkey_session_new(void);
extern void vkey_session_free(ClientSession *ptr);
extern void vkey_action_free(char *text);
extern int vkey_session_activate(ClientSession *ptr, const char *bundle_id);
extern void vkey_session_deactivate(ClientSession *ptr);
extern void vkey_session_fallback_hidden_preedit(ClientSession *ptr);
extern size_t vkey_session_probe_length(
    ClientSession *ptr,
    int already_probed,
    uint16_t key_code,
    const char *utf8_chars
);
extern void vkey_session_probed(
    ClientSession *ptr,
    int has_selection,
    size_t location,
    size_t selection_len,
    const char *text_before
);
extern void vkey_session_pointer_moved(ClientSession *ptr);
extern int vkey_session_needs_selection(const ClientSession *ptr, uint16_t keycode);
extern void vkey_session_set_has_selection(ClientSession *ptr, int has_selection);
extern VKeyPlan vkey_plan_replace(
    int has_selection,
    size_t location,
    size_t selection_len,
    const char *text_before,
    const char *old,
    int strict
);
extern const char *vkey_toggle_hotkey_symbols(void);
extern int vkey_session_is_vi(ClientSession *ptr);
extern int vkey_session_toggle_mode(ClientSession *ptr);
extern VKeyAction vkey_session_handle_flags(ClientSession *ptr, uint64_t modifier_flags);
extern VKeyAction vkey_session_handle_key(
    ClientSession *ptr,
    uint16_t key_code,
    uint64_t modifier_flags,
    const char *utf8_chars,
    const char *utf8_letter,
    int is_repeat
);
extern VKeyAction vkey_session_commit(ClientSession *ptr);
extern char *vkey_custom_method_name(void);
extern int vkey_is_method(const char *id);
extern int vkey_is_method_locked(void);
extern int vkey_choose_method(const char *id);
extern int vkey_should_show_badge(void);
extern int vkey_should_show_underline(void);
extern int vkey_is_ui_vietnamese(void);
extern char *vkey_build_issue_url(const char *bundle_id);
extern int vkey_should_idle_exit(uint64_t rss_bytes);

// Called from Rust.
int vkey_imk_run_main(void);
int vkey_imk_register_input_source(void);
int vkey_imk_system_language_is_vi(void);
char *vkey_read_clipboard(void);
char *vkey_load_caret_apps(void);
void vkey_save_caret_apps(const char *lines);
void vkey_free_c_string(char *ptr);

#endif
