//! How applications draw the composition: underlined, or indistinguishable from committed text.

use crate::guids::{GUID_VKEY_ATTR_PLAIN, GUID_VKEY_ATTR_UNDERLINE};
use crate::tsf::guard;
use std::cell::Cell;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_POINTER, S_FALSE};
use windows::Win32::UI::TextServices::{
    IEnumTfDisplayAttributeInfo, IEnumTfDisplayAttributeInfo_Impl, ITfDisplayAttributeInfo,
    ITfDisplayAttributeInfo_Impl, TF_ATTR_INPUT, TF_DISPLAYATTRIBUTE, TF_LS_NONE, TF_LS_SOLID,
};
use windows_core::{BSTR, GUID, Result as WinResult, implement};

const ATTRIBUTES: [GUID; 2] = [GUID_VKEY_ATTR_UNDERLINE, GUID_VKEY_ATTR_PLAIN];

pub fn attribute_guid(show_underline: bool) -> GUID {
    if show_underline {
        GUID_VKEY_ATTR_UNDERLINE
    } else {
        GUID_VKEY_ATTR_PLAIN
    }
}

pub fn attribute_info(guid: &GUID) -> WinResult<ITfDisplayAttributeInfo> {
    if ATTRIBUTES.contains(guid) {
        Ok(AttributeInfo { guid: *guid }.into())
    } else {
        Err(E_INVALIDARG.into())
    }
}

pub fn enumerate() -> IEnumTfDisplayAttributeInfo {
    AttributeEnum { next: Cell::new(0) }.into()
}

#[implement(ITfDisplayAttributeInfo, Agile = false)]
struct AttributeInfo {
    guid: GUID,
}

impl ITfDisplayAttributeInfo_Impl for AttributeInfo_Impl {
    fn GetGUID(&self) -> WinResult<GUID> {
        Ok(self.guid)
    }

    fn GetDescription(&self) -> WinResult<BSTR> {
        guard(Err(E_FAIL.into()), || Ok(BSTR::from("VKey composition")))
    }

    fn GetAttributeInfo(&self, pda: *mut TF_DISPLAYATTRIBUTE) -> WinResult<()> {
        if pda.is_null() {
            return Err(E_POINTER.into());
        }
        // Default colours (`TF_CT_NONE`) keep the application's own text colours.
        let info = TF_DISPLAYATTRIBUTE {
            lsStyle: if self.guid == GUID_VKEY_ATTR_UNDERLINE {
                TF_LS_SOLID
            } else {
                TF_LS_NONE
            },
            bAttr: TF_ATTR_INPUT,
            ..Default::default()
        };
        unsafe { pda.write(info) };
        Ok(())
    }

    fn SetAttributeInfo(&self, _pda: *const TF_DISPLAYATTRIBUTE) -> WinResult<()> {
        Ok(())
    }

    fn Reset(&self) -> WinResult<()> {
        Ok(())
    }
}

#[implement(IEnumTfDisplayAttributeInfo, Agile = false)]
struct AttributeEnum {
    next: Cell<usize>,
}

// SAFETY: TSF text services live in a single-threaded apartment (`ThreadingModel` in `dll.rs`), and
// `Agile = false` keeps COM from handing the object to another one. Only that thread uses it.
unsafe impl Send for AttributeEnum {}
// SAFETY: as above.
unsafe impl Sync for AttributeEnum {}

impl IEnumTfDisplayAttributeInfo_Impl for AttributeEnum_Impl {
    fn Clone(&self) -> WinResult<IEnumTfDisplayAttributeInfo> {
        guard(Err(E_FAIL.into()), || {
            Ok(AttributeEnum {
                next: Cell::new(self.next.get()),
            }
            .into())
        })
    }

    fn Next(
        &self,
        ulcount: u32,
        rginfo: *mut Option<ITfDisplayAttributeInfo>,
        pcfetched: *mut u32,
    ) -> WinResult<()> {
        if rginfo.is_null() {
            return Err(E_POINTER.into());
        }
        guard(Err(E_FAIL.into()), || {
            let mut fetched = 0u32;
            while fetched < ulcount
                && let Some(guid) = ATTRIBUTES.get(self.next.get())
            {
                unsafe {
                    rginfo
                        .add(fetched as usize)
                        .write(Some(AttributeInfo { guid: *guid }.into()));
                }
                self.next.set(self.next.get() + 1);
                fetched += 1;
            }
            if !pcfetched.is_null() {
                unsafe { pcfetched.write(fetched) };
            }
            if fetched == ulcount {
                Ok(())
            } else {
                // An `Err` carrying S_FALSE reaches the caller as the S_FALSE the contract asks for.
                Err(S_FALSE.into())
            }
        })
    }

    fn Reset(&self) -> WinResult<()> {
        self.next.set(0);
        Ok(())
    }

    fn Skip(&self, ulcount: u32) -> WinResult<()> {
        self.next
            .set(self.next.get().saturating_add(ulcount as usize));
        Ok(())
    }
}
