//! UI strings in English and Vietnamese. One struct per language, so a missing
//! translation is a compile error rather than a blank label.

use vkey_config::UiLanguage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Vi => "vi",
        }
    }

    /// The setting, or the browser's (the OS's) preferred language for `Auto`.
    pub fn resolve(setting: UiLanguage, preferred: &str) -> Lang {
        match setting {
            UiLanguage::En => Lang::En,
            UiLanguage::Vi => Lang::Vi,
            UiLanguage::Auto if preferred.to_ascii_lowercase().starts_with("vi") => Lang::Vi,
            UiLanguage::Auto => Lang::En,
        }
    }
}

pub struct Tr {
    // Shell
    pub nav_label: &'static str,
    pub nav_typing: &'static str,
    pub nav_apps: &'static str,
    pub nav_about: &'static str,
    pub dismiss: &'static str,
    pub save_failed: &'static str,
    pub install_failed: &'static str,
    pub not_on_banner: &'static str,
    pub finish_setup: &'static str,

    // Welcome (setup)
    pub welcome_title: &'static str,
    pub welcome_lead: &'static str,
    pub unsupported: &'static str,
    pub step_install: &'static str,
    pub installing: &'static str,
    pub installed: &'static str,
    pub retry: &'static str,
    pub step_method: &'static str,
    pub step_on_done: &'static str,
    pub step_on_manual: &'static str,
    pub open_input_sources: &'static str,
    pub check_again: &'static str,
    pub step_try: &'static str,
    pub step_try_body: &'static str,
    pub start_typing: &'static str,
    pub skip: &'static str,

    // Try it
    pub try_placeholder: &'static str,
    pub try_label: &'static str,
    pub clear: &'static str,

    // Methods
    pub method_group: &'static str,
    pub telex_hint: &'static str,
    pub vni_hint: &'static str,
    pub simple_telex: &'static str,
    pub simple_telex_hint: &'static str,

    // Typing
    pub typing_title: &'static str,
    pub input_method: &'static str,
    pub try_title: &'static str,
    pub options: &'static str,
    pub tone_marks: &'static str,
    pub tone_marks_desc: &'static str,
    pub no_underline: &'static str,
    pub no_underline_desc: &'static str,
    pub english_words: &'static str,
    pub english_words_desc: &'static str,
    pub hotkey: &'static str,
    pub hotkey_desc: &'static str,

    // Apps
    pub apps_title: &'static str,
    pub apps_lead: &'static str,
    pub per_app_mode: &'static str,
    pub per_app_mode_desc: &'static str,
    pub exceptions: &'static str,
    pub exceptions_desc: &'static str,
    pub col_app: &'static str,
    pub col_no_underline: &'static str,
    pub col_classic: &'static str,
    pub remove: &'static str,
    pub add_app: &'static str,
    pub no_exceptions: &'static str,

    // App picker
    pub pick_title: &'static str,
    pub pick_search: &'static str,
    pub pick_recent: &'static str,
    pub pick_all: &'static str,
    pub pick_none: &'static str,
    pub cancel: &'static str,

    // About
    pub about_title: &'static str,
    pub about_lead: &'static str,
    pub app_version: &'static str,
    pub input_source: &'static str,
    pub checking: &'static str,
    pub not_available: &'static str,
    pub not_installed: &'static str,
    pub status: &'static str,
    pub ready: &'static str,
    pub not_ready: &'static str,
    pub language: &'static str,
    pub lang_auto: &'static str,
    pub update_source: &'static str,
    pub reinstall_source: &'static str,
    pub run_setup: &'static str,
    pub open_folder: &'static str,
    pub footer: &'static str,
}

pub const EN: Tr = Tr {
    nav_label: "Sections",
    nav_typing: "Typing",
    nav_apps: "Apps",
    nav_about: "About",
    dismiss: "Dismiss",
    save_failed: "Could not save settings",
    install_failed: "Could not install vkey",
    not_on_banner: "vkey is not turned on yet.",
    finish_setup: "Finish setup",

    welcome_title: "Welcome to vkey",
    welcome_lead: "Vietnamese typing for your Mac. No permissions, no network, no account.",
    unsupported: "Typing with vkey is available on macOS first. You can still try the engine below.",
    step_install: "Install and turn on",
    installing: "Installing…",
    installed: "Installed",
    retry: "Try again",
    step_method: "Choose how you type",
    step_on_done: "vkey is on. V in the menu bar means Vietnamese, E means English.",
    step_on_manual: "macOS asks twice in System Settings, “Allow “vkey” to enable “vkey – Vietnamese”?” and then the same for English: click Allow each time. This page turns green by itself. No dialog? Click Open Input Sources, then +, search “vkey”, choose “vkey – Vietnamese” and click Add.",
    open_input_sources: "Open Input Sources",
    check_again: "Check again",
    step_try: "Try it",
    step_try_body: "Type “tieengs vieetj” and a space. Tap Control and Shift together to switch between Vietnamese and English.",
    start_typing: "Start typing",
    skip: "Skip for now",

    try_placeholder: "Click here and type…",
    try_label: "Practice typing area",
    clear: "Clear",

    method_group: "Input method",
    telex_hint: "tieengs vieetj → tiếng việt",
    vni_hint: "tie6ng1 vie6t5 → tiếng việt",
    simple_telex: "Simple Telex",
    simple_telex_hint: "Telex, but w and [ ] stay as typed",

    typing_title: "Typing",
    input_method: "Input method",
    try_title: "Try it",
    options: "Options",
    tone_marks: "Tone mark position",
    tone_marks_desc: "Where the mark goes in oa, oe and uy.",
    no_underline: "Type without underline",
    no_underline_desc: "Letters go straight into the text. If an app types wrong, add it in Apps and turn on Classic mode there.",
    english_words: "Keep English words",
    english_words_desc: "Words that aren’t Vietnamese stay as typed, like “text” and “class”.",
    hotkey: "Switch with Control-Shift",
    hotkey_desc: "Tap both keys together to switch between Vietnamese and English. The menu bar always works too.",

    apps_title: "Apps",
    apps_lead: "Most apps need nothing here. Add an app only if typing in it looks wrong.",
    per_app_mode: "Remember language per app",
    per_app_mode_desc: "Switching between Vietnamese and English changes only the app you’re in. Each app comes back the way you left it.",
    exceptions: "Exceptions",
    exceptions_desc: "Apps set apart from the Typing setting. Classic mode fixes each word with Backspace, so it works where typing without underline goes wrong, such as terminals. macOS asks once to allow vkey under Accessibility.",
    col_app: "App",
    col_no_underline: "Without underline",
    col_classic: "Classic mode",
    remove: "Remove",
    add_app: "Add app…",
    no_exceptions: "No exceptions: every app follows the Typing setting.",

    pick_title: "Add an app",
    pick_search: "Search apps",
    pick_recent: "Used with vkey",
    pick_all: "All apps",
    pick_none: "No apps match.",
    cancel: "Cancel",

    about_title: "About",
    about_lead: "vkey keeps only the word you are typing, in memory. It never uses the network.",
    app_version: "Version",
    input_source: "Input source",
    checking: "Checking…",
    not_available: "Not available on this system yet",
    not_installed: "Not installed",
    status: "Status",
    ready: "Ready",
    not_ready: "Not turned on",
    language: "Language",
    lang_auto: "System",
    update_source: "Update vkey",
    reinstall_source: "Reinstall vkey",
    run_setup: "Show welcome",
    open_folder: "Open settings folder",
    footer: "Open source under MIT OR Apache-2.0 · github.com/thaithienvanid/vkey · Geist font under the SIL Open Font License",
};

pub const VI: Tr = Tr {
    nav_label: "Các mục",
    nav_typing: "Gõ chữ",
    nav_apps: "Ứng dụng",
    nav_about: "Giới thiệu",
    dismiss: "Đóng",
    save_failed: "Không lưu được cài đặt",
    install_failed: "Không cài được vkey",
    not_on_banner: "vkey chưa được bật.",
    finish_setup: "Hoàn tất cài đặt",

    welcome_title: "Chào mừng đến với vkey",
    welcome_lead: "Gõ tiếng Việt trên máy Mac. Không cần quyền, không dùng mạng, không cần tài khoản.",
    unsupported: "Hiện vkey mới gõ được trên macOS. Bạn vẫn có thể gõ thử bên dưới.",
    step_install: "Cài đặt và bật",
    installing: "Đang cài…",
    installed: "Đã cài",
    retry: "Thử lại",
    step_method: "Chọn kiểu gõ",
    step_on_done: "vkey đã bật. V trên thanh menu là tiếng Việt, E là tiếng Anh.",
    step_on_manual: "macOS sẽ hỏi hai lần trong Cài đặt hệ thống, cho “vkey – Tiếng Việt” rồi cho “vkey – English”: bấm Cho phép cả hai lần. Trang này sẽ tự chuyển sang xanh. Không thấy hộp thoại? Bấm Mở Nguồn đầu vào, rồi +, tìm “vkey”, chọn “vkey – Tiếng Việt” và bấm Thêm.",
    open_input_sources: "Mở Nguồn đầu vào",
    check_again: "Kiểm tra lại",
    step_try: "Gõ thử",
    step_try_body: "Gõ “tieengs vieetj” rồi dấu cách. Nhấn nhanh Control và Shift cùng lúc để chuyển giữa tiếng Việt và tiếng Anh.",
    start_typing: "Bắt đầu gõ",
    skip: "Để sau",

    try_placeholder: "Bấm vào đây và gõ…",
    try_label: "Ô gõ thử",
    clear: "Xoá",

    method_group: "Kiểu gõ",
    telex_hint: "tieengs vieetj → tiếng việt",
    vni_hint: "tie6ng1 vie6t5 → tiếng việt",
    simple_telex: "Telex đơn giản",
    simple_telex_hint: "Telex, nhưng giữ nguyên w và [ ]",

    typing_title: "Gõ chữ",
    input_method: "Kiểu gõ",
    try_title: "Gõ thử",
    options: "Tuỳ chọn",
    tone_marks: "Vị trí dấu",
    tone_marks_desc: "Cách đặt dấu trong oa, oe và uy.",
    no_underline: "Gõ không gạch chân",
    no_underline_desc: "Chữ hiện thẳng vào văn bản. Nếu ứng dụng nào gõ sai, hãy thêm nó ở mục Ứng dụng và bật Kiểu cổ điển.",
    english_words: "Giữ từ tiếng Anh",
    english_words_desc: "Từ không phải tiếng Việt được giữ nguyên, như “text” và “class”.",
    hotkey: "Chuyển bằng Control-Shift",
    hotkey_desc: "Nhấn nhanh hai phím cùng lúc để chuyển giữa tiếng Việt và tiếng Anh. Luôn có thể chuyển bằng thanh menu.",

    apps_title: "Ứng dụng",
    apps_lead: "Hầu hết ứng dụng không cần chỉnh gì ở đây. Chỉ thêm ứng dụng nếu gõ trong đó bị sai.",
    per_app_mode: "Nhớ ngôn ngữ theo ứng dụng",
    per_app_mode_desc: "Chuyển Việt/Anh chỉ áp dụng cho ứng dụng đang dùng. Mỗi ứng dụng giữ ngôn ngữ như lần cuối bạn để.",
    exceptions: "Ngoại lệ",
    exceptions_desc: "Ứng dụng đặt riêng, khác với cài đặt ở mục Gõ chữ. Kiểu cổ điển sửa từng từ bằng phím xoá, nên dùng được ở nơi gõ không gạch chân bị sai, như cửa sổ dòng lệnh. macOS sẽ hỏi một lần để cho phép vkey trong mục Trợ năng.",
    col_app: "Ứng dụng",
    col_no_underline: "Không gạch chân",
    col_classic: "Kiểu cổ điển",
    remove: "Xoá",
    add_app: "Thêm ứng dụng…",
    no_exceptions: "Chưa có ngoại lệ. Mọi ứng dụng theo cài đặt ở mục Gõ chữ.",

    pick_title: "Thêm ứng dụng",
    pick_search: "Tìm ứng dụng",
    pick_recent: "Đã gõ bằng vkey",
    pick_all: "Tất cả ứng dụng",
    pick_none: "Không có ứng dụng phù hợp.",
    cancel: "Huỷ",

    about_title: "Giới thiệu",
    about_lead: "vkey chỉ giữ từ bạn đang gõ, trong bộ nhớ. Không bao giờ dùng mạng.",
    app_version: "Phiên bản",
    input_source: "Bộ gõ",
    checking: "Đang kiểm tra…",
    not_available: "Chưa hỗ trợ trên hệ điều hành này",
    not_installed: "Chưa cài",
    status: "Trạng thái",
    ready: "Sẵn sàng",
    not_ready: "Chưa bật",
    language: "Ngôn ngữ",
    lang_auto: "Theo hệ thống",
    update_source: "Cập nhật vkey",
    reinstall_source: "Cài lại vkey",
    run_setup: "Xem lại hướng dẫn",
    open_folder: "Mở thư mục cài đặt",
    footer: "Mã nguồn mở theo giấy phép MIT hoặc Apache-2.0 · github.com/thaithienvanid/vkey · Phông Geist theo giấy phép SIL Open Font License",
};

pub fn tr(lang: Lang) -> &'static Tr {
    match lang {
        Lang::En => &EN,
        Lang::Vi => &VI,
    }
}
