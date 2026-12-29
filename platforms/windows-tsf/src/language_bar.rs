//! The V/E indicator that Windows shows next to the clock.
//!
//! Since Windows 8 the taskbar shows one language bar item per text service: the one registered
//! as `GUID_LBI_INPUTMODE`.

use crate::guids::CLSID_VKEY_TEXT_SERVICE;
use crate::settings_app;
use crate::tsf::guard;
use std::cell::{Cell, RefCell};
use vkey_adapter::global;
use vkey_config::{InputMode, UiLanguage};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_NOTIMPL, POINT, RECT, TRUE};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::{CreateBitmap, HBITMAP};
use windows::Win32::System::Ole::{
    CONNECT_E_ADVISELIMIT, CONNECT_E_CANNOTCONNECT, CONNECT_E_NOCONNECTION,
};
use windows::Win32::System::SystemServices::LANG_VIETNAMESE;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus};
use windows::Win32::UI::TextServices::{
    GUID_LBI_INPUTMODE, ITfLangBarItem, ITfLangBarItem_Impl, ITfLangBarItemButton,
    ITfLangBarItemButton_Impl, ITfLangBarItemMgr, ITfLangBarItemSink, ITfMenu, ITfSource,
    ITfSource_Impl, ITfThreadMgr, TF_LANGBARITEMINFO, TF_LBI_CLK_LEFT, TF_LBI_CLK_RIGHT,
    TF_LBI_ICON, TF_LBI_STYLE_BTN_BUTTON, TF_LBI_STYLE_SHOWNINTRAY, TF_LBI_STYLE_TEXTCOLORICON,
    TF_LBI_TEXT, TF_LBI_TOOLTIP, TfLBIClick,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuRadioItem, CreateIconIndirect, CreatePopupMenu, GetSystemMetrics, HICON,
    HMENU, ICONINFO, MF_BYCOMMAND, MF_SEPARATOR, MF_STRING, SM_CXSMICON, SM_CYSMICON, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_VERTICAL, TPMPARAMS, TrackPopupMenuEx,
};
use windows_core::{
    BOOL, BSTR, ComObject, Error, GUID, HSTRING, IUnknown, IUnknownImpl, Interface, Owned, Ref,
    Result as WinResult, implement,
};

/// The button accepts a single sink, so one cookie is enough.
const SINK_COOKIE: u32 = 1;

/// Commands of the right-click menu. `TrackPopupMenuEx` returns 0 if the user picks nothing.
const COMMAND_VIETNAMESE: u32 = 1;
const COMMAND_ENGLISH: u32 = 2;
const COMMAND_SETTINGS: u32 = 3;

#[implement(ITfLangBarItemButton, ITfLangBarItem, ITfSource, Agile = false)]
pub struct LanguageBarButton {
    mode: Cell<InputMode>,
    /// Never borrowed across a COM call.
    sink: RefCell<Option<ITfLangBarItemSink>>,
    on_toggle: Box<dyn Fn()>,
}

// SAFETY: TSF text services live in a single-threaded apartment (`ThreadingModel` in `dll.rs`), and
// `Agile = false` keeps COM from handing the object to another one. Only that thread uses it.
unsafe impl Send for LanguageBarButton {}
// SAFETY: as above.
unsafe impl Sync for LanguageBarButton {}

impl LanguageBarButton {
    fn new(mode: InputMode, on_toggle: impl Fn() + 'static) -> ComObject<Self> {
        crate::dll::inc_dll_objects();
        ComObject::new(Self {
            mode: Cell::new(mode),
            sink: RefCell::new(None),
            on_toggle: Box::new(on_toggle),
        })
    }

    /// Create the button and add it to the language bar of this thread.
    pub fn add(
        thread_mgr: &ITfThreadMgr,
        mode: InputMode,
        on_toggle: impl Fn() + 'static,
    ) -> WinResult<ComObject<Self>> {
        let button = Self::new(mode, on_toggle);
        let item: ITfLangBarItem = button.to_interface();
        unsafe { thread_mgr.cast::<ITfLangBarItemMgr>()?.AddItem(&item)? };
        Ok(button)
    }
}

impl Drop for LanguageBarButton {
    fn drop(&mut self) {
        crate::dll::dec_dll_objects();
    }
}

impl LanguageBarButton_Impl {
    pub fn remove(&self, thread_mgr: &ITfThreadMgr) {
        let item: ITfLangBarItem = self.to_interface();
        if let Ok(item_mgr) = thread_mgr.cast::<ITfLangBarItemMgr>() {
            unsafe {
                let _ = item_mgr.RemoveItem(&item);
            }
        }
    }

    pub fn set_mode(&self, mode: InputMode) {
        if self.mode.replace(mode) == mode {
            return;
        }
        let sink = self.sink.borrow().clone();
        if let Some(sink) = sink {
            unsafe {
                let _ = sink.OnUpdate(TF_LBI_ICON | TF_LBI_TEXT | TF_LBI_TOOLTIP);
            }
        }
    }

    fn label(&self) -> BSTR {
        BSTR::from(mode_label(self.mode.get(), is_ui_vietnamese()))
    }

    /// Show the menu next to the button and carry out the choice. Messages are dispatched while
    /// the menu is open, so the mode can change meanwhile.
    fn show_menu(&self, click: &POINT, button: Option<&RECT>) -> WinResult<()> {
        let menu = build_menu(
            self.mode.get(),
            is_ui_vietnamese(),
            settings_app::is_installed(),
        )?;
        let exclude = button.map(|button| TPMPARAMS {
            cbSize: size_of::<TPMPARAMS>() as u32,
            rcExclude: *button,
        });
        // The text service runs on the thread that has the keyboard focus. The menu needs a window of
        // this thread; after a click in the taskbar, only the active one may be left.
        let owner = unsafe {
            let focused = GetFocus();
            if focused.is_invalid() {
                GetActiveWindow()
            } else {
                focused
            }
        };
        let command = unsafe {
            TrackPopupMenuEx(
                *menu,
                (TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_VERTICAL).0,
                click.x,
                click.y,
                owner,
                exclude.as_ref().map(std::ptr::from_ref),
            )
        };
        self.run_command(command.0 as u32)
    }

    fn run_command(&self, command: u32) -> WinResult<()> {
        let mode = match command {
            COMMAND_VIETNAMESE => InputMode::Vietnamese,
            COMMAND_ENGLISH => InputMode::English,
            COMMAND_SETTINGS => return settings_app::open(None),
            _ => return Ok(()),
        };
        if mode != self.mode.get() {
            (self.on_toggle)();
        }
        Ok(())
    }
}

fn is_ui_vietnamese() -> bool {
    match global().snapshot().config.ui_language {
        UiLanguage::Vietnamese => true,
        UiLanguage::English => false,
        // The low 10 bits of a LANGID are the primary language.
        UiLanguage::System => {
            u32::from(unsafe { GetUserDefaultUILanguage() }) & 0x3ff == LANG_VIETNAMESE
        }
    }
}

fn mode_label(mode: InputMode, is_ui_vietnamese: bool) -> &'static str {
    match (mode, is_ui_vietnamese) {
        (InputMode::Vietnamese, true) => "Tiếng Việt",
        (InputMode::Vietnamese, false) => "Vietnamese",
        (InputMode::English, true) => "Tiếng Anh",
        (InputMode::English, false) => "English",
    }
}

/// The right-click menu: the modes, and the settings application if it is installed.
fn build_menu(
    mode: InputMode,
    is_ui_vietnamese: bool,
    has_settings: bool,
) -> WinResult<Owned<HMENU>> {
    unsafe {
        let menu = Owned::new(CreatePopupMenu()?);
        let append = |command: u32, label: &str| {
            AppendMenuW(*menu, MF_STRING, command as usize, &HSTRING::from(label))
        };
        append(
            COMMAND_VIETNAMESE,
            mode_label(InputMode::Vietnamese, is_ui_vietnamese),
        )?;
        append(
            COMMAND_ENGLISH,
            mode_label(InputMode::English, is_ui_vietnamese),
        )?;
        let checked = match mode {
            InputMode::Vietnamese => COMMAND_VIETNAMESE,
            InputMode::English => COMMAND_ENGLISH,
        };
        CheckMenuRadioItem(
            *menu,
            COMMAND_VIETNAMESE,
            COMMAND_ENGLISH,
            checked,
            MF_BYCOMMAND.0,
        )?;
        if has_settings {
            AppendMenuW(*menu, MF_SEPARATOR, 0, None)?;
            append(
                COMMAND_SETTINGS,
                if is_ui_vietnamese {
                    "Cài đặt VKey"
                } else {
                    "VKey settings"
                },
            )?;
        }
        Ok(menu)
    }
}

/// Is the pixel part of the letter? `x` and `y` are relative to a `width` × `height` letter box.
fn is_ink(mode: InputMode, x: i32, y: i32, width: i32, height: i32, stroke: i32) -> bool {
    match mode {
        InputMode::Vietnamese => {
            // Two strokes that start at the top corners and meet at the bottom centre.
            let inset = y * (width - stroke) / (2 * (height - 1).max(1));
            let from_edge = x.min(width - 1 - x);
            (inset..inset + stroke).contains(&from_edge)
        }
        InputMode::English => {
            let middle = (height - stroke) / 2;
            x < stroke
                || y < stroke
                || y >= height - stroke
                || (middle..middle + stroke).contains(&y)
        }
    }
}

/// Bits of a monochrome icon (`ICONINFO::hbmMask` without a colour bitmap): the AND mask above
/// the XOR mask, in rows padded to 16 bits. AND 1 is transparent; AND 0 with XOR 0 is black.
fn icon_bits(mode: InputMode, width: i32, height: i32) -> Vec<u8> {
    let stride = (width as usize).div_ceil(16) * 2;
    let and_size = stride * height as usize;
    let mut bits = vec![0; and_size * 2];
    bits[..and_size].fill(0xff);

    let stroke = (height / 8).max(1);
    let letter_height = height * 3 / 4;
    // Same parity as the icon, so that the letter is centred exactly.
    let letter_width = width * 5 / 8 - (width * 5 / 8 + width) % 2;
    let (left, top) = ((width - letter_width) / 2, (height - letter_height) / 2);
    for y in 0..letter_height {
        for x in 0..letter_width {
            if is_ink(mode, x, y, letter_width, letter_height, stroke) {
                let column = (left + x) as usize;
                bits[(top + y) as usize * stride + column / 8] &= !(0x80 >> (column % 8));
            }
        }
    }
    bits
}

/// Draw the icon at the size Windows uses for the language bar. The caller owns the result.
fn create_icon(mode: InputMode) -> WinResult<HICON> {
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    if width <= 0 || height <= 0 {
        return Err(E_FAIL.into());
    }
    let bits = icon_bits(mode, width, height);
    // `CreateIconIndirect` copies the bitmap, so ours is freed on return.
    let mask = unsafe {
        Owned::new(CreateBitmap(
            width,
            height * 2,
            1,
            1,
            Some(bits.as_ptr().cast()),
        ))
    };
    if mask.is_invalid() {
        return Err(E_FAIL.into());
    }
    unsafe {
        CreateIconIndirect(&ICONINFO {
            fIcon: TRUE,
            hbmMask: *mask,
            hbmColor: HBITMAP::default(),
            ..Default::default()
        })
    }
}

impl ITfLangBarItem_Impl for LanguageBarButton_Impl {
    fn GetInfo(&self, pinfo: *mut TF_LANGBARITEMINFO) -> WinResult<()> {
        if pinfo.is_null() {
            return Err(E_INVALIDARG.into());
        }
        let mut info = TF_LANGBARITEMINFO {
            clsidService: CLSID_VKEY_TEXT_SERVICE,
            guidItem: GUID_LBI_INPUTMODE,
            // With TEXTCOLORICON Windows draws the black pixels in the theme's text colour.
            dwStyle: TF_LBI_STYLE_BTN_BUTTON
                | TF_LBI_STYLE_SHOWNINTRAY
                | TF_LBI_STYLE_TEXTCOLORICON,
            ..Default::default()
        };
        for (slot, unit) in info.szDescription.iter_mut().zip("VKey".encode_utf16()) {
            *slot = unit;
        }
        unsafe { pinfo.write(info) };
        Ok(())
    }

    fn GetStatus(&self) -> WinResult<u32> {
        Ok(0)
    }

    fn Show(&self, _fshow: BOOL) -> WinResult<()> {
        // Only for items with TF_LBI_STYLE_HIDDENSTATUSCONTROL.
        Err(E_NOTIMPL.into())
    }

    fn GetTooltipString(&self) -> WinResult<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(self.label()))
    }
}

impl ITfLangBarItemButton_Impl for LanguageBarButton_Impl {
    fn OnClick(&self, click: TfLBIClick, pt: &POINT, prcarea: *const RECT) -> WinResult<()> {
        // Deactivation can release the button while its menu is open.
        let _keep_alive = self.to_object();
        guard(Err(E_FAIL.into()), || match click {
            TF_LBI_CLK_LEFT => {
                (self.on_toggle)();
                Ok(())
            }
            TF_LBI_CLK_RIGHT => self.show_menu(pt, unsafe { prcarea.as_ref() }),
            _ => Ok(()),
        })
    }

    // Windows calls these for TF_LBI_STYLE_BTN_MENU, where a left click opens the menu as well.
    fn InitMenu(&self, _pmenu: Ref<'_, ITfMenu>) -> WinResult<()> {
        Err(E_NOTIMPL.into())
    }

    fn OnMenuSelect(&self, _wid: u32) -> WinResult<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetIcon(&self) -> WinResult<HICON> {
        guard(Err(E_FAIL.into()), || create_icon(self.mode.get()))
    }

    fn GetText(&self) -> WinResult<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(self.label()))
    }
}

impl ITfSource_Impl for LanguageBarButton_Impl {
    fn AdviseSink(&self, riid: *const GUID, punk: Ref<'_, IUnknown>) -> WinResult<u32> {
        guard(Err(E_FAIL.into()), || {
            if unsafe { riid.as_ref() } != Some(&ITfLangBarItemSink::IID) {
                return Err(Error::from(CONNECT_E_CANNOTCONNECT));
            }
            let sink = punk
                .ok()?
                .cast()
                .map_err(|_| Error::from(CONNECT_E_CANNOTCONNECT))?;
            let mut slot = self.sink.borrow_mut();
            if slot.is_some() {
                return Err(CONNECT_E_ADVISELIMIT.into());
            }
            *slot = Some(sink);
            Ok(SINK_COOKIE)
        })
    }

    fn UnadviseSink(&self, dwcookie: u32) -> WinResult<()> {
        guard(Err(E_FAIL.into()), || {
            if dwcookie != SINK_COOKIE {
                return Err(CONNECT_E_NOCONNECTION.into());
            }
            let sink = self.sink.borrow_mut().take();
            sink.map(drop).ok_or_else(|| CONNECT_E_NOCONNECTION.into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use windows::Win32::UI::TextServices::ITfLangBarItemSink_Impl;
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetMenuItemCount, GetMenuState, GetMenuStringW, MF_BYPOSITION, MF_CHECKED,
    };

    fn draw(mode: InputMode, size: i32) -> Vec<String> {
        let bits = icon_bits(mode, size, size);
        let stride = bits.len() / (2 * size as usize);
        bits.chunks(stride)
            .take(size as usize)
            .map(|row| {
                (0..size as usize)
                    .map(|x| {
                        if row[x / 8] & (0x80 >> (x % 8)) == 0 {
                            '#'
                        } else {
                            '.'
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn letters_are_symmetric_and_inside_the_icon_at_every_size() {
        for size in [16, 20, 24, 28, 32, 40, 48, 64] {
            let blank = ".".repeat(size as usize);
            let v = draw(InputMode::Vietnamese, size);
            let e = draw(InputMode::English, size);
            for icon in [&v, &e] {
                assert_eq!((icon.first(), icon.last()), (Some(&blank), Some(&blank)));
                assert!(icon.iter().any(|row| row.contains('#')));
            }
            assert!(
                v.iter().all(|row| row.chars().rev().eq(row.chars())),
                "V is not symmetric at {size}"
            );
            assert_ne!(v, e);
        }
    }

    #[test]
    fn icon_paints_only_black() {
        let bits = icon_bits(InputMode::Vietnamese, 20, 20);
        assert_eq!(bits.len(), 4 * 20 * 2);
        assert!(bits[4 * 20..].iter().all(|&xor| xor == 0));
    }

    #[test]
    fn labels_follow_the_interface_language() {
        assert_eq!(mode_label(InputMode::Vietnamese, true), "Tiếng Việt");
        assert_eq!(mode_label(InputMode::English, false), "English");
    }

    #[implement(ITfLangBarItemSink, Agile = false)]
    struct CountUpdates(Rc<Cell<u32>>);

    // SAFETY: TSF text services live in a single-threaded apartment (`ThreadingModel` in `dll.rs`), and
    // `Agile = false` keeps COM from handing the object to another one. Only that thread uses it.
    unsafe impl Send for CountUpdates {}
    // SAFETY: as above.
    unsafe impl Sync for CountUpdates {}

    impl ITfLangBarItemSink_Impl for CountUpdates_Impl {
        fn OnUpdate(&self, _dwflags: u32) -> WinResult<()> {
            self.0.set(self.0.get() + 1);
            Ok(())
        }
    }

    fn button(on_toggle: impl Fn() + 'static) -> ComObject<LanguageBarButton> {
        LanguageBarButton::new(InputMode::Vietnamese, on_toggle)
    }

    #[test]
    fn sink_hears_only_real_mode_changes() {
        let button = button(|| {});
        let source: ITfSource = button.to_interface();
        let updates = Rc::new(Cell::new(0));
        let sink: ITfLangBarItemSink = CountUpdates(Rc::clone(&updates)).into();
        unsafe {
            assert!(source.AdviseSink(&ITfSource::IID, &sink).is_err());
            let cookie = source.AdviseSink(&ITfLangBarItemSink::IID, &sink).unwrap();
            assert!(source.AdviseSink(&ITfLangBarItemSink::IID, &sink).is_err());

            button.set_mode(InputMode::Vietnamese);
            assert_eq!(updates.get(), 0);
            button.set_mode(InputMode::English);
            assert_eq!(updates.get(), 1);

            assert!(source.UnadviseSink(cookie + 1).is_err());
            source.UnadviseSink(cookie).unwrap();
            assert!(source.UnadviseSink(cookie).is_err());
            button.set_mode(InputMode::Vietnamese);
            assert_eq!(updates.get(), 1);
        }
    }

    #[test]
    fn a_left_click_and_choosing_the_other_mode_toggle() {
        let toggles = Rc::new(Cell::new(0));
        let counter = Rc::clone(&toggles);
        let button = button(move || counter.set(counter.get() + 1));
        let item: ITfLangBarItemButton = button.to_interface();
        unsafe { item.OnClick(TF_LBI_CLK_LEFT, POINT::default(), &RECT::default()) }.unwrap();
        assert_eq!(toggles.get(), 1);

        const NOTHING: u32 = 0;
        for command in [NOTHING, COMMAND_VIETNAMESE] {
            button.run_command(command).unwrap();
            assert_eq!(toggles.get(), 1);
        }
        button.run_command(COMMAND_ENGLISH).unwrap();
        assert_eq!(toggles.get(), 2);
    }

    /// Label and check mark of every item; a separator has no label.
    fn items(menu: HMENU) -> Vec<(String, bool)> {
        unsafe {
            (0..GetMenuItemCount(Some(menu)) as u32)
                .map(|position| {
                    let mut label = [0u16; 64];
                    let length = GetMenuStringW(menu, position, Some(&mut label), MF_BYPOSITION);
                    (
                        String::from_utf16_lossy(&label[..length as usize]),
                        GetMenuState(menu, position, MF_BYPOSITION) & MF_CHECKED.0 != 0,
                    )
                })
                .collect()
        }
    }

    #[test]
    fn menu_checks_the_current_mode_and_offers_only_installed_settings() {
        let item = |label: &str, checked| (label.to_string(), checked);
        let menu = build_menu(InputMode::English, true, true).unwrap();
        assert_eq!(
            items(*menu),
            [
                item("Tiếng Việt", false),
                item("Tiếng Anh", true),
                item("", false),
                item("Cài đặt VKey", false),
            ]
        );
        let menu = build_menu(InputMode::Vietnamese, false, false).unwrap();
        assert_eq!(
            items(*menu),
            [item("Vietnamese", true), item("English", false)]
        );
    }

    #[test]
    fn icons_do_not_leak_gdi_objects() {
        let item: ITfLangBarItemButton = button(|| {}).to_interface();
        // One leaked object per icon would exceed the default quota of 10,000 per process.
        for _ in 0..10_100 {
            unsafe { DestroyIcon(item.GetIcon().unwrap()).unwrap() };
        }
    }
}
