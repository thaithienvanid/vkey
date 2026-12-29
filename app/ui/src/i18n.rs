use vkey_config::UiLanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

impl Lang {
    pub fn resolve(pref: UiLanguage, system_is_vi: bool) -> Self {
        match pref {
            UiLanguage::Vietnamese => Lang::Vi,
            UiLanguage::System if system_is_vi => Lang::Vi,
            UiLanguage::English | UiLanguage::System => Lang::En,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Vi => "vi",
        }
    }
}

/// Fill `{name}` placeholders in a translated template.
pub fn fill(template: &str, args: &[(&str, &str)]) -> String {
    args.iter().fold(template.to_string(), |s, (name, value)| {
        s.replace(name, value)
    })
}

/// Fill in a number. An English text for exactly one has the key `<key>_one`.
pub fn count(lang: Lang, key: &'static str, n: usize) -> String {
    let key = match (n, key) {
        (1, "macros.count") => "macros.count_one",
        (1, "apps.count") => "apps.count_one",
        (1, "toast.imported") => "toast.imported_one",
        _ => key,
    };
    fill(t(lang, key), &[("{x}", &n.to_string())])
}

/// One line per string, so a missing translation cannot compile.
macro_rules! strings {
    ($($key:literal: $en:literal, $vi:literal;)*) => {
        pub fn t(lang: Lang, key: &'static str) -> &'static str {
            match key {
                $($key => match lang { Lang::En => $en, Lang::Vi => $vi },)*
                _ => {
                    debug_assert!(false, "missing translation {key}");
                    key
                }
            }
        }
    };
}

strings! {
    // nav
    "nav.typing": "Typing", "Kiểu gõ";
    "nav.smart": "Smart", "Thông minh";
    "nav.apps": "Apps", "Ứng dụng";
    "nav.macros": "Macros", "Gõ tắt";
    "nav.tools": "Tools", "Công cụ";
    "nav.about": "About", "Thông tin";
    // typing
    "typing.method": "Input method", "Kiểu gõ";
    "typing.method_desc": "Key mapping for Vietnamese diacritics and tones.", "Quy tắc bỏ dấu và thanh điệu tiếng Việt.";
    "typing.tone": "Tone placement", "Kiểu bỏ dấu";
    "typing.tone_old": "Classic", "Truyền thống";
    "typing.tone_modern": "Modern", "Kiểu mới";
    "typing.hotkey": "Vietnamese / English toggle", "Phím chuyển Việt / Anh";
    "typing.hotkey_disabled": "Disabled", "Tắt";
    "typing.try_title": "Try it", "Gõ thử";
    "typing.try_clear": "Clear", "Xóa";
    "typing.free_tone": "Free tone placement", "Bỏ dấu tự do";
    "typing.brackets": "Bracket shortcuts ([ → ơ, ] → ư)", "Gõ tắt ngoặc vuông ([ → ơ, ] → ư)";
    "typing.brackets_desc": "Off by default, so that brackets in links and code are typed as they are.", "Mặc định tắt để ngoặc vuông trong liên kết và mã nguồn được gõ nguyên vẹn.";
    "typing.caret_badge": "Show V/E badge near cursor", "Hiện biểu tượng V/E cạnh con trỏ";
    "typing.caret_badge_desc": "Shows V or E next to the cursor for a moment when you switch.", "Hiện V hoặc E cạnh con trỏ trong giây lát khi bạn chuyển chế độ.";
    "typing.underline": "Show underline while typing", "Hiện gạch chân khi đang gõ";
    "typing.tone_desc": "Where the tone mark goes.", "Vị trí đặt dấu thanh.";
    "typing.hotkey_desc_tap": "Press and release both keys quickly. Shortcuts such as {x} + P are not affected.", "Nhấn rồi thả nhanh cả hai phím. Các phím tắt như {x} + P không bị ảnh hưởng.";
    "typing.hotkey_desc_chord": "Press {x} in any app.", "Nhấn {x} trong ứng dụng bất kỳ.";
    "typing.hotkey_desc_off": "Switch only from the VKey input menu.", "Chỉ chuyển từ menu bộ gõ VKey.";
    "typing.try_placeholder": "Type here, for example: tieengs Vieetj", "Gõ vào đây, ví dụ: tieengs Vieetj";
    "typing.try_placeholder_vni": "Type here, for example: tie6ng1 Vie65t", "Gõ vào đây, ví dụ: tie6ng1 Vie65t";
    "typing.try_hint": "Uses your settings, even before VKey is installed. Press Esc to get back the keys you typed.", "Dùng đúng cài đặt của bạn, kể cả khi chưa cài VKey. Nhấn Esc để lấy lại phím đã gõ.";
    "typing.try_system_ime": "Your system keyboard is handling this field, so its result is shown instead of the preview.", "Bộ gõ hệ thống đang xử lý ô này, nên đây là kết quả của bộ gõ đó, không phải bản xem trước.";
    "typing.try_clipboard": "[copied text]", "[nội dung đã sao chép]";
    "typing.try_keys": "Keys", "Phím";
    "typing.why_macro": "(a macro)", "(gõ tắt)";
    "typing.why_restored": "(not a Vietnamese word, so your keys were kept)", "(không phải từ tiếng Việt nên giữ nguyên phím đã gõ)";
    "typing.why_kept": "(on your list of words to keep)", "(có trong danh sách từ giữ nguyên)";
    "typing.keep": "Keep as typed", "Giữ nguyên từ này";
    "typing.keep_x": "Keep as typed: {x}", "Giữ nguyên từ này: {x}";
    "typing.cheat": "Key guide", "Bảng phím";
    "typing.cheat_marks": "Letters", "Chữ có dấu";
    "typing.cheat_tones": "Tones", "Dấu thanh";
    "typing.cheat_undo": "Repeat the key to undo it: {x}.", "Gõ lặp lại phím để bỏ dấu: {x}.";
    "typing.advanced": "More typing options", "Tùy chọn gõ khác";
    "typing.free_tone_desc": "Type the tone key anywhere in the word: tieengs and tieesng both give tiếng.", "Gõ phím dấu ở vị trí bất kỳ trong từ: tieengs và tieesng đều ra tiếng.";
    "typing.underline_desc": "Off by default: VKey types without an underline in apps that allow it. Some apps, such as terminals and some browsers, always draw their own.", "Mặc định tắt: VKey gõ không gạch chân ở các ứng dụng hỗ trợ. Một số ứng dụng, như Terminal và vài trình duyệt, luôn tự vẽ gạch chân.";
    // smart
    "smart.restore": "Restore non-Vietnamese words", "Khôi phục từ không phải tiếng Việt";
    "smart.autocap": "Auto-capitalise sentences", "Tự viết hoa đầu câu";
    "smart.autocap_desc": "Capitalise the first letter after a period, question, or exclamation.", "Tự động viết hoa chữ cái đầu sau dấu chấm câu.";
    "smart.quick_telex": "Quick Telex", "Gõ nhanh Quick Telex";
    "smart.quick_telex_desc": "Expand cc→ch, gg→gi, kk→kh, nn→ng, pp→ph, qq→qu, tt→th.", "Tự mở rộng cc→ch, gg→gi, kk→kh, nn→ng, pp→ph, qq→qu, tt→th.";
    "smart.per_app": "Remember mode per app", "Nhớ chế độ theo từng ứng dụng";
    "smart.per_app_desc": "Restore Vietnamese or English automatically when switching apps.", "Tự khôi phục chế độ Việt/Anh khi chuyển ứng dụng.";
    "smart.clear_mem": "Remembered app history", "Lịch sử chế độ đã nhớ";
    "smart.clear_mem_btn": "Clear history", "Xóa lịch sử";
    "smart.clear_mem_done": "Cleared", "Đã xóa";
    "smart.context": "English first in terminals, code editors and games", "Ưu tiên tiếng Anh trong Terminal, trình soạn mã và trò chơi";
    "smart.restore_desc": "Leave words such as windows or password exactly as typed.", "Giữ nguyên các từ như windows, password khi gõ.";
    "smart.context_desc": "Start in English in these apps. Rules on the Apps page take priority.", "Mở các ứng dụng này ở chế độ tiếng Anh. Quy tắc ở mục Ứng dụng được ưu tiên.";
    "smart.group_text": "Text", "Văn bản";
    "smart.group_switch": "Switching between Vietnamese and English", "Chuyển giữa tiếng Việt và tiếng Anh";
    "smart.clear_mem_desc": "Forget the mode remembered for each app. Your own app rules are kept.", "Quên chế độ đã nhớ của từng ứng dụng. Các quy tắc bạn đặt vẫn được giữ.";
    "smart.keep": "Words to keep as typed", "Từ giữ nguyên khi gõ";
    "smart.keep_desc": "Some English words are also Telex for Vietnamese ones: test gives tét, these gives thế. Add those you use here.", "Một số từ tiếng Anh cũng là cách gõ Telex của từ tiếng Việt: test thành tét, these thành thế. Thêm các từ bạn hay dùng vào đây.";
    "smart.keep_label": "New words", "Từ cần thêm";
    "smart.keep_ph": "test these", "test these";
    "smart.keep_add": "Add", "Thêm";
    "smart.keep_err": "Use unaccented letters and digits only. Separate words with spaces.", "Chỉ dùng chữ không dấu và chữ số. Các từ cách nhau bằng dấu cách.";
    "smart.keep_remove": "Remove {word}", "Bỏ từ {word}";
    // apps
    "apps.add": "Add", "Thêm";
    "apps.vi": "Vietnamese", "Tiếng Việt";
    "apps.en": "English", "Tiếng Anh";
    "apps.excluded": "Excluded", "Loại trừ";
    "apps.remove": "Remove", "Xóa";
    "apps.intro": "Choose how VKey behaves in specific apps. Everything else follows your general settings.", "Chọn cách VKey hoạt động trong từng ứng dụng. Các ứng dụng còn lại theo cài đặt chung.";
    "apps.pick_label": "Running app", "Ứng dụng đang chạy";
    "apps.choose": "Choose an app…", "Chọn ứng dụng…";
    "apps.none_running": "No running apps found", "Không thấy ứng dụng nào đang chạy";
    "apps.id_label": "Or enter an app ID", "Hoặc nhập mã ứng dụng";
    "apps.id_ph_macos": "com.apple.Terminal or com.jetbrains.*", "com.apple.Terminal hoặc com.jetbrains.*";
    "apps.id_ph_linux": "kitty or jetbrains-*", "kitty hoặc jetbrains-*";
    "apps.id_ph_windows": "code.exe or game*", "code.exe hoặc game*";
    "apps.id_what": "What is an app ID?", "Mã ứng dụng là gì?";
    "apps.id_what_macos": "The bundle identifier, such as com.apple.Safari. To find it, open Terminal and enter: osascript -e 'id of app \"Safari\"'", "Là bundle identifier, ví dụ com.apple.Safari. Để tìm mã, mở Terminal rồi nhập: osascript -e 'id of app \"Safari\"'";
    "apps.id_what_windows": "The file name of the program, such as notepad.exe. Task Manager shows it on the Details tab.", "Là tên tệp chương trình, ví dụ notepad.exe. Trình quản lý Tác vụ (Task Manager) hiện tên này ở thẻ Chi tiết.";
    "apps.id_what_linux": "The name of the program, such as firefox. For an app that is running, it is shown in brackets in the list above.", "Là tên chương trình, ví dụ firefox. Với ứng dụng đang chạy, tên này nằm trong ngoặc ở danh sách phía trên.";
    "apps.filter": "Filter rules…", "Lọc quy tắc…";
    "apps.filter_running": "Filter running apps…", "Lọc ứng dụng đang chạy…";
    "apps.none_found": "No running app matches", "Không có ứng dụng nào khớp";
    "apps.no_match": "No rules match", "Không có quy tắc nào khớp";
    "apps.count": "{x} rules", "{x} quy tắc";
    "apps.count_one": "{x} rule", "{x} quy tắc";
    "apps.err_wildcard": "Use * only at the start or the end, with some text beside it.", "Chỉ dùng * ở đầu hoặc cuối và phải kèm chữ.";
    "apps.empty_title": "No app rules yet", "Chưa có quy tắc nào";
    "apps.empty": "Add an app above to always start it in Vietnamese or English, or to turn VKey off in it.", "Thêm ứng dụng ở trên để luôn bắt đầu bằng tiếng Việt hoặc tiếng Anh, hoặc tắt VKey trong ứng dụng đó.";
    "apps.default": "General setting", "Theo cài đặt chung";
    "apps.strat_auto": "Automatic", "Tự động";
    "apps.strat_hidden": "Compose, then insert", "Ghép chữ rồi chèn";
    "apps.strat_direct": "Replace text in place", "Thay chữ trực tiếp";
    "apps.strat_help": "If an app doubles or loses letters, change how text is inserted there. “Replace text in place” shows no underline but needs an app that lets VKey read its text.", "Nếu một ứng dụng bị lặp hoặc mất chữ, hãy đổi cách chèn chữ của ứng dụng đó. “Thay chữ trực tiếp” không hiện gạch chân nhưng cần ứng dụng cho phép VKey đọc nội dung đang gõ.";
    "apps.remove_x": "Remove the rule for {x}", "Xóa quy tắc của {x}";
    "apps.mode_x": "Typing mode in {x}", "Chế độ gõ trong {x}";
    "apps.strat_x": "How text is inserted in {x}", "Cách chèn chữ trong {x}";
    // macros
    "macros.enable": "Enable macros", "Bật gõ tắt";
    "macros.search_ph": "Search macros…", "Tìm kiếm từ gõ tắt…";
    "macros.delete": "Delete", "Xóa";
    "macros.import": "Import", "Nhập";
    "macros.enable_desc": "Type a short word, then a space or punctuation, to insert the full text.", "Gõ từ tắt rồi nhấn dấu cách hoặc dấu câu để chèn nội dung đầy đủ.";
    "macros.trigger_label": "Short word", "Từ tắt";
    "macros.trigger_ph": "vn", "vn";
    "macros.exp_label": "Replace with", "Thay bằng";
    "macros.exp_ph": "Việt Nam", "Việt Nam";
    "macros.vars": "You can use {date:%d/%m/%Y} for today's date and {clipboard} for copied text.", "Có thể dùng {date:%d/%m/%Y} cho ngày hôm nay và {clipboard} cho nội dung đã sao chép.";
    "macros.err_space": "The short word cannot contain spaces.", "Từ tắt không được chứa dấu cách.";
    "macros.replaces": "“{x}” already exists. Saving replaces its text.", "Đã có “{x}”. Lưu sẽ thay nội dung cũ.";
    "macros.preview": "Inserts: {x}", "Sẽ chèn: {x}";
    "macros.save": "Save", "Lưu";
    "macros.edit": "Edit", "Sửa";
    "macros.edit_x": "Edit macro {x}", "Sửa gõ tắt {x}";
    "macros.delete_x": "Delete macro {x}", "Xóa gõ tắt {x}";
    "macros.toggle_x": "Use macro {x}", "Dùng gõ tắt {x}";
    "macros.empty_title": "No macros yet", "Chưa có gõ tắt nào";
    "macros.empty": "Add your first one above, or import a list from UniKey, EVKey or OpenKey.", "Thêm mục đầu tiên ở trên, hoặc nhập danh sách từ UniKey, EVKey hay OpenKey.";
    "macros.no_match": "No macros match “{x}”.", "Không có gõ tắt nào khớp “{x}”.";
    "macros.export": "Copy all", "Sao chép tất cả";
    "macros.exported": "Copied", "Đã sao chép";
    "macros.import_hint": "Paste one macro per line, as short = full text or short:full text. Files from UniKey, EVKey and OpenKey work too. Existing short words are updated.", "Dán mỗi dòng một mục, dạng tắt = nội dung hoặc tắt:nội dung. Dùng được tệp của UniKey, EVKey và OpenKey. Từ tắt đã có sẽ được cập nhật.";
    "macros.import_ph": "vn = Việt Nam", "vn = Việt Nam";
    "macros.import_file": "Choose file…", "Chọn tệp…";
    "macros.import_apply": "Import {x}", "Nhập {x} mục";
    "macros.import_apply0": "Import", "Nhập";
    "macros.import_counts": "{x} new, {y} updated", "{x} mục mới, {y} mục cập nhật";
    "macros.err_line": "Line {n}: ", "Dòng {n}: ";
    "macros.err_format": "expected short = full text", "cần có dạng tắt = nội dung";
    "macros.err_trigger": "the short word is empty", "thiếu từ tắt";
    "macros.err_trigger_space": "the short word contains a space", "từ tắt chứa dấu cách";
    "macros.err_expansion": "the full text is empty", "thiếu nội dung thay thế";
    "macros.err_file": "This file could not be read as text.", "Không đọc được tệp này dưới dạng văn bản.";
    "macros.placeholders": "Insert into the full text", "Chèn vào nội dung thay thế";
    "macros.add_date": "+ Date", "+ Ngày";
    "macros.add_iso_date": "+ ISO date", "+ Ngày ISO";
    "macros.add_time": "+ Time", "+ Giờ";
    "macros.add_clipboard": "+ Clipboard", "+ Nội dung đã sao chép";
    "macros.shadowed": "Duplicate, not used", "Trùng, không dùng";
    "macros.all_on": "Turn all on", "Bật tất cả";
    "macros.all_off": "Turn all off", "Tắt tất cả";
    "macros.count": "{x} macros", "{x} mục";
    "macros.count_one": "{x} macro", "{x} mục";
    "macros.err_toml": "this is not a valid macros.toml", "không đúng định dạng macros.toml";
    // a11y
    "a11y.settings_sections": "Settings sections", "Danh mục cài đặt";
    "a11y.lang_switcher": "Language switcher", "Chuyển ngôn ngữ giao diện";
    "a11y.running_apps": "Running applications", "Ứng dụng đang chạy";
    "a11y.source_encoding": "Source encoding", "Bảng mã nguồn";
    "a11y.swap_encodings": "Swap encodings", "Đảo chiều bảng mã";
    "a11y.target_encoding": "Target encoding", "Bảng mã đích";
    // tools
    "tools.input_ph": "Paste source text here…", "Dán văn bản nguồn vào đây…";
    "tools.output": "Converted output", "Kết quả chuyển đổi";
    "tools.copy": "Copy output", "Sao chép";
    "tools.copied": "Copied", "Đã sao chép";
    "tools.desc": "Convert old documents (TCVN3, VNI-Windows, VISCII) to Unicode and back. Text stays on your computer.", "Chuyển tài liệu cũ (TCVN3, VNI-Windows, VISCII) sang Unicode và ngược lại. Văn bản không rời khỏi máy bạn.";
    "tools.input": "Source text", "Văn bản nguồn";
    "tools.lossy": "Some characters do not exist in the target encoding and were changed.", "Một số ký tự không có trong bảng mã đích nên đã bị thay đổi.";
    "tools.same": "Source and target encodings are the same.", "Bảng mã nguồn và đích đang giống nhau.";
    // about
    "about.health": "Input source health", "Trạng thái bộ gõ";
    "about.installed": "Installed", "Đã cài";
    "about.not_installed": "Not installed", "Chưa cài";
    "about.enabled": "Enabled", "Đã bật";
    "about.disabled": "Disabled", "Chưa bật";
    "about.active": "Active", "Đang dùng";
    "about.inactive": "Inactive", "Chưa chọn";
    "about.outdated": "Update needed", "Cần cập nhật";
    "about.manage": "Manage input source", "Quản lý bộ gõ";
    "about.manage_desc": "Reinstall VKey if it stops working, or remove it from this computer.", "Cài lại nếu VKey không hoạt động, hoặc gỡ VKey khỏi máy.";
    "about.activate": "Activate", "Kích hoạt";
    "about.reinstall": "Reinstall", "Cài lại";
    "about.uninstall": "Uninstall", "Gỡ cài đặt";
    "about.sys_settings": "System settings…", "Cài đặt hệ thống…";
    "about.lang": "Interface language", "Ngôn ngữ giao diện";
    "about.lang_sys": "Follow system", "Theo hệ thống";
    "about.check_now": "Check now", "Kiểm tra ngay";
    "about.reset": "Reset settings", "Khôi phục cài đặt gốc";
    "about.reset_desc": "Restore typing and smart preferences to defaults. Macros, app rules and words to keep stay as they are.", "Đặt lại tùy chọn kiểu gõ và thông minh về mặc định. Không xóa gõ tắt, quy tắc ứng dụng và các từ bạn đã thêm.";
    "about.reset_btn": "Restore defaults", "Khôi phục mặc định";
    "about.support": "Support VKey", "Ủng hộ VKey";
    "about.support_desc": "VKey is free and open source. Star on GitHub or support development on Ko-fi.", "VKey miễn phí và mã nguồn mở. Ủng hộ tác giả trên GitHub hoặc Ko-fi.";
    "about.donate": "Donate on Ko-fi", "Ủng hộ trên Ko-fi";
    "about.subtitle": "Free, open source Vietnamese keyboard. Nothing you type leaves this computer.", "Bộ gõ tiếng Việt miễn phí, mã nguồn mở. Nội dung bạn gõ không rời khỏi máy.";
    "about.lang_desc": "Language of this window and the VKey menu.", "Ngôn ngữ của cửa sổ này và menu VKey.";
    "about.updates_opt": "Allow update checks", "Cho phép kiểm tra cập nhật";
    "about.updates_opt_desc": "VKey contacts GitHub only when you press Check now. No usage data is sent.", "VKey chỉ kết nối GitHub khi bạn bấm Kiểm tra ngay. Không gửi dữ liệu sử dụng.";
    "about.updates": "Updates", "Cập nhật";
    "about.checking": "Checking…", "Đang kiểm tra…";
    "about.download": "Download", "Tải về";
    "about.update.idle": "You have version {x}.", "Bạn đang dùng bản {x}.";
    "about.update.opt_in_off": "Turn on the option above to check.", "Bật tùy chọn ở trên để kiểm tra.";
    "about.update.managed_policy": "Update checks are turned off by your organisation.", "Tổ chức của bạn đã tắt kiểm tra cập nhật.";
    "about.update.offline": "GitHub could not be reached. Check your connection and try again.", "Không kết nối được GitHub. Hãy kiểm tra mạng rồi thử lại.";
    "about.update.refused": "GitHub did not answer the request. Try again later.", "GitHub không trả lời yêu cầu. Hãy thử lại sau.";
    "about.update.up_to_date": "You have the latest version ({x}).", "Bạn đang dùng bản mới nhất ({x}).";
    "about.update.available": "Version {y} is available. You have {x}.", "Đã có bản {y}. Bạn đang dùng {x}.";
    "about.group_app": "App", "Ứng dụng";
    "about.group_ime": "Input method", "Bộ gõ";
    "about.licence": "Licensed under MIT or Apache-2.0", "Giấy phép MIT hoặc Apache-2.0";
    "about.folder": "Settings folder", "Thư mục cài đặt";
    "about.folder_desc": "Plain text files with your settings, macros and app rules, and your own input methods in methods.", "Các tệp văn bản chứa cài đặt, gõ tắt, quy tắc ứng dụng, và kiểu gõ riêng của bạn trong thư mục methods.";
    "about.folder_btn": "Open folder", "Mở thư mục";
    "about.report": "Report a problem", "Báo lỗi";
    "about.report_desc": "Opens a GitHub form with your VKey version, system and typing method filled in. Nothing you typed is included.", "Mở biểu mẫu trên GitHub, điền sẵn phiên bản VKey, hệ điều hành và kiểu gõ. Không kèm nội dung bạn đã gõ.";
    "about.report_btn": "Report…", "Báo lỗi…";
    // common
    "common.cancel": "Cancel", "Hủy";
    "common.dismiss": "Dismiss", "Đóng";
    "common.undo": "Undo", "Hoàn tác";
    "common.retry": "Try again", "Thử lại";
    "common.confirm": "Confirm", "Xác nhận";
    "common.details": "Technical details", "Chi tiết kỹ thuật";
    "common.managed": "Managed by your organisation", "Do tổ chức của bạn quản lý";
    // status
    "status.checking": "Checking…", "Đang kiểm tra…";
    "status.active": "VKey is on", "Đang dùng VKey";
    "status.ready": "Ready", "Sẵn sàng";
    "status.setup": "Setup needed", "Chưa cài xong";
    // save
    "save.saving": "Saving…", "Đang lưu…";
    "save.saved": "Changes saved", "Đã lưu thay đổi";
    "save.failed": "Not saved", "Chưa lưu được";
    // err
    "err.load": "VKey could not read your settings", "VKey không đọc được cài đặt của bạn";
    "err.load_desc": "Nothing has been changed on disk. Editing is paused until the settings load.", "Chưa có gì bị thay đổi trên máy. Tạm khóa chỉnh sửa cho đến khi đọc được cài đặt.";
    "err.save": "Your last change was not saved", "Thay đổi vừa rồi chưa được lưu";
    "err.install": "VKey could not be installed", "Không cài được VKey";
    "err.select": "VKey could not be selected", "Không chuyển sang VKey được";
    "err.uninstall": "VKey could not be removed", "Không gỡ được VKey";
    "err.update": "Could not check for updates", "Không kiểm tra được bản cập nhật";
    "err.clear": "Could not clear the history", "Không xóa được lịch sử";
    "err.copy": "Could not access the clipboard. Select the text and copy it manually.", "Không truy cập được bộ nhớ tạm. Hãy chọn và sao chép thủ công.";
    "err.folder": "The settings folder could not be opened", "Không mở được thư mục cài đặt";
    "err.report": "The report form could not be opened", "Không mở được biểu mẫu báo lỗi";
    // issues
    "issues.title": "Some settings files could not be read", "Một số tệp cài đặt không đọc được";
    "issues.desc": "Default values are used for them. Fix the file, or change any setting here: VKey then keeps the old file as .bak and writes a new one.", "VKey đang dùng giá trị mặc định cho các tệp này. Hãy sửa tệp, hoặc đổi một cài đặt bất kỳ: VKey sẽ giữ tệp cũ dưới dạng .bak và ghi tệp mới.";
    "issues.policy_desc": "Part of the policy set by your organisation could not be read, so that part is not applied. Ask your administrator to fix it.", "Không đọc được một phần chính sách do tổ chức của bạn đặt nên phần đó chưa có hiệu lực. Hãy báo quản trị viên sửa tệp này.";
    "issues.method_desc": "An input method of your own could not be read. Fix the file; until then VKey uses the last version that worked, or Telex.", "Không đọc được một kiểu gõ của riêng bạn. Hãy sửa tệp; cho đến lúc đó VKey dùng bản gần nhất còn dùng được, hoặc Telex.";
    // toast
    "ime.logout_title": "VKey is installed", "Đã cài VKey";
    "ime.logout": "Log out and back in once so the system can load it.", "Hãy đăng xuất rồi đăng nhập lại một lần để hệ thống nạp bộ gõ.";
    "ime.engine_missing": "This copy of VKey is incomplete. Download and install VKey again.", "Bản VKey này bị thiếu tệp. Hãy tải và cài lại VKey.";
    "ime.no_admin": "Administrator rights are not available here. Install or remove the VKey package with your package manager instead.", "Không xin được quyền quản trị trên máy này. Hãy cài hoặc gỡ gói VKey bằng trình quản lý gói.";
    "ime.ibus_missing": "IBus is not installed. Install the ibus package from your distribution, then try again.", "Máy chưa cài IBus. Hãy cài gói ibus của bản phân phối rồi thử lại.";
    "ime.fcitx5": "You are using Fcitx5. Install the VKey package (.deb or .tar.gz) to add VKey to it.", "Bạn đang dùng Fcitx5. Hãy cài gói VKey (.deb hoặc .tar.gz) để thêm VKey vào Fcitx5.";
    "ime.packaged": "VKey was installed as a package. Remove it with your package manager, for example: sudo apt remove vkey", "VKey được cài từ gói. Hãy gỡ bằng trình quản lý gói, ví dụ: sudo apt remove vkey";

    "toast.canceled": "Cancelled.", "Đã hủy.";
    "toast.undone": "Change undone", "Đã hoàn tác";
    "toast.ready": "VKey is ready. Start typing Vietnamese in any app.", "VKey đã sẵn sàng. Bạn có thể gõ tiếng Việt ở mọi ứng dụng.";
    "toast.macro_deleted": "Deleted macro “{x}”", "Đã xóa gõ tắt “{x}”";
    "toast.rule_deleted": "Removed the rule for {x}", "Đã xóa quy tắc của {x}";
    "toast.rule_exists": "{x} already has a rule", "{x} đã có quy tắc";
    "toast.word_kept": "“{x}” will stay as typed", "Sẽ giữ nguyên “{x}” khi gõ";
    "toast.macros_on": "All macros turned on", "Đã bật tất cả gõ tắt";
    "toast.macros_off": "All macros turned off", "Đã tắt tất cả gõ tắt";
    "toast.reset": "Settings restored to defaults", "Đã khôi phục cài đặt mặc định";
    "toast.imported": "Imported {x} macros", "Đã nhập {x} mục gõ tắt";
    "toast.imported_one": "Imported {x} macro", "Đã nhập {x} mục gõ tắt";
    // setup
    "setup.title": "Set up VKey", "Thiết lập VKey";
    "setup.progress": "Step {x} of 3", "Bước {x}/3";
    "setup.step1": "Install", "Cài đặt";
    "setup.step2": "Enable", "Bật bộ gõ";
    "setup.step3": "Switch", "Chuyển sang VKey";
    "setup.done": "done", "xong";
    "setup.current": "current step", "bước hiện tại";
    "setup.install_macos": "macOS will ask for an administrator password once, because VKey is installed for all apps in /Library/Input Methods. No Accessibility permission is needed.", "macOS sẽ hỏi mật khẩu quản trị một lần, vì VKey được cài cho mọi ứng dụng tại /Library/Input Methods. Không cần quyền Trợ năng.";
    "setup.install_linux": "Linux will ask for the administrator password once, because IBus only loads keyboards installed for the whole system. Works on X11 and Wayland.", "Linux sẽ hỏi mật khẩu quản trị một lần, vì IBus chỉ nhận bộ gõ được cài cho cả hệ thống. Dùng được trên X11 và Wayland.";
    "setup.install_windows": "Windows will ask for administrator approval once, because VKey is registered for all apps.", "Windows sẽ hỏi quyền quản trị một lần, vì VKey được đăng ký cho mọi ứng dụng.";
    "setup.enable_macos": "In Input Sources, choose Edit… → + → Vietnamese → VKey. This page updates by itself when you are done.", "Trong Nguồn nhập, chọn Sửa… → + → Tiếng Việt → VKey. Trang này tự cập nhật khi bạn làm xong.";
    "setup.enable_linux": "In keyboard settings, open Input Sources and add Vietnamese (VKey). This page updates by itself when you are done.", "Trong cài đặt bàn phím, mở Nguồn nhập và thêm Vietnamese (VKey). Trang này tự cập nhật khi bạn làm xong.";
    "setup.enable_windows": "In Language settings, open Vietnamese → Keyboards and add VKey. This page updates by itself when you are done.", "Trong Cài đặt ngôn ngữ, mở Tiếng Việt → Bàn phím rồi thêm VKey. Trang này tự cập nhật khi bạn làm xong.";
    "setup.switch_macos": "Switch now, or any time with Control + Space or the Globe key.", "Chuyển ngay, hoặc bất cứ lúc nào bằng Control + Space hay phím Globe.";
    "setup.switch_linux": "Switch now, or any time with Super + Space.", "Chuyển ngay, hoặc bất cứ lúc nào bằng Super + Space.";
    "setup.switch_windows": "Switch now, or any time with Win + Space.", "Chuyển ngay, hoặc bất cứ lúc nào bằng Win + Space.";
    "setup.kwin_title": "KDE Plasma needs one more step", "KDE Plasma cần thêm một bước";
    "setup.kwin_desc": "In System Settings → Virtual Keyboard, choose Fcitx 5 or IBus Wayland, whichever you use.", "Trong Cài đặt hệ thống → Bàn phím ảo, chọn Fcitx 5 hoặc IBus Wayland, tùy bộ gõ bạn dùng.";
    "setup.install_btn": "Install VKey", "Cài đặt VKey";
    "setup.working": "Working…", "Đang thực hiện…";
    "setup.open_settings": "Open settings…", "Mở cài đặt…";
    "setup.retry_enable": "Enable automatically", "Bật tự động";
    "setup.switch_btn": "Switch to VKey", "Chuyển sang VKey";
    "setup.later": "Not now", "Để sau";
    "setup.update_title": "An updated typing engine is ready", "Có bản bộ gõ mới";
    "setup.update_desc": "The installed engine is older than this app. Updating may ask for an administrator password.", "Bộ gõ đang cài cũ hơn ứng dụng này. Khi cập nhật, hệ thống có thể hỏi mật khẩu quản trị.";
    "setup.update_btn": "Update engine", "Cập nhật bộ gõ";
    // conflict
    "conflict.title": "Another Vietnamese keyboard is running: {x}", "Đang chạy bộ gõ tiếng Việt khác: {x}";
    "conflict.desc": "Two keyboards at once cause doubled letters and misplaced marks.", "Hai bộ gõ cùng lúc gây lặp chữ và sai dấu.";
    "conflict.quit": "Quit {x}", "Thoát {x}";
    // tone
    "tone.acute": "sắc", "sắc";
    "tone.grave": "huyền", "huyền";
    "tone.hook": "hỏi", "hỏi";
    "tone.tilde": "ngã", "ngã";
    "tone.dot": "nặng", "nặng";
    "tone.clear": "remove tone", "xóa dấu";
}
