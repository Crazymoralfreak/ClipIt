//! Windows: the drag of OLE, the one Explorer starts.

use std::mem::{size_of, ManuallyDrop};
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;

use clipit_core::{Error, Result};
use windows::core::{BOOL, HRESULT, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, S_OK,
};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, OleInitialize, OleUninitialize, CF_UNICODETEXT,
    DROPEFFECT, DROPEFFECT_COPY,
};
use windows::Win32::System::SystemServices::{MK_LBUTTON, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, ILCreateFromPathW, ILFree, SHCreateDataObject,
    SHCreateShellItemArrayFromIDLists,
};

use super::Dragged;

fn failed(error: windows::core::Error) -> Error {
    Error::new("dragFailed").detail(error)
}

/// The source of the drag. In a module of its own because the code the
/// `implement` macro writes does not pass the lints of this workspace.
#[allow(clippy::ref_as_ptr, clippy::inline_always)]
mod source {
    use windows::core::implement;
    use windows::Win32::System::Ole::IDropSource;

    /// What the system asks while the drag goes on.
    #[implement(IDropSource)]
    pub struct Source;
}

use source::{Source, Source_Impl};

impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape_pressed: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape_pressed.as_bool() {
            DRAGDROP_S_CANCEL
        } else if keys.0 & MK_LBUTTON.0 == 0 {
            // The button was let go: what is under the pointer gets the drop.
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// The identifiers the shell gives to files, freed when the list goes away.
struct Ids(Vec<*mut ITEMIDLIST>);

impl Drop for Ids {
    fn drop(&mut self) {
        for id in &self.0 {
            // SAFETY: every pointer came from `ILCreateFromPathW` and is freed once.
            unsafe { ILFree(Some(id.cast_const())) };
        }
    }
}

/// The files as Explorer would drag them.
fn files_object(files: &[PathBuf]) -> Result<IDataObject> {
    let mut ids = Ids(Vec::with_capacity(files.len()));
    for file in files {
        let path: Vec<u16> = file.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: the path ends in a zero and lives for the call.
        let id = unsafe { ILCreateFromPathW(PCWSTR(path.as_ptr())) };
        // A file that is gone has no identifier.
        if !id.is_null() {
            ids.0.push(id);
        }
    }
    if ids.0.is_empty() {
        return Err(Error::new("notFound"));
    }
    let list: Vec<*const ITEMIDLIST> = ids.0.iter().map(|id| id.cast_const()).collect();
    // SAFETY: the identifiers are valid until `ids` is dropped, after the calls.
    unsafe {
        SHCreateShellItemArrayFromIDLists(&list)
            .and_then(|items| items.BindToHandler(None, &BHID_DataObject))
            .map_err(failed)
    }
}

/// A text as an editor would drag it.
fn text_object(text: &str) -> Result<IDataObject> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the memory is as large as the text copied into it; it is
    // unlocked before it is handed over and freed when nobody took it.
    unsafe {
        let object: IDataObject =
            SHCreateDataObject(None, None, None::<&IDataObject>).map_err(failed)?;
        let memory = GlobalAlloc(GMEM_MOVEABLE, wide.len() * size_of::<u16>()).map_err(failed)?;
        let target = GlobalLock(memory).cast::<u16>();
        if target.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(Error::new("dragFailed").detail("GlobalLock failed"));
        }
        ptr::copy_nonoverlapping(wide.as_ptr(), target, wide.len());
        let _ = GlobalUnlock(memory);

        let format = text_format();
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: memory },
            pUnkForRelease: ManuallyDrop::new(None),
        };
        // With `true` the object owns the memory from here on.
        if let Err(error) = object.SetData(&raw const format, &raw const medium, true) {
            let _ = GlobalFree(Some(memory));
            return Err(failed(error));
        }
        Ok(object)
    }
}

fn text_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_UNICODETEXT.0,
        ptd: ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn object_of(what: &Dragged) -> Result<IDataObject> {
    match what {
        Dragged::Files(files) => files_object(files),
        Dragged::Text(text) if text.is_empty() => Err(Error::new("notFound")),
        Dragged::Text(text) => text_object(text),
    }
}

pub fn start(what: Dragged) -> Result<()> {
    // SAFETY: no preconditions. Every call that succeeds is paired with
    // `OleUninitialize` below; on the main thread of a window OLE is
    // initialised already and this only counts one more user of it.
    let initialised = unsafe { OleInitialize(None) }.is_ok();
    let dragged = (|| {
        let object = object_of(&what)?;
        let source: IDropSource = Source.into();
        let mut effect = DROPEFFECT(0);
        // SAFETY: the object and the source live for the call, which returns
        // when the drag has ended; `effect` is a valid place for the answer.
        let outcome = unsafe { DoDragDrop(&object, &source, DROPEFFECT_COPY, &raw mut effect) };
        // A drop and a cancelled drag are both answers, not failures.
        outcome.ok().map_err(failed)
    })();
    if initialised {
        // SAFETY: pairs with the successful `OleInitialize` above.
        unsafe { OleUninitialize() };
    }
    dragged
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::slice;

    use windows::Win32::System::Memory::GlobalSize;
    use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};

    use super::*;

    /// OLE for the thread of a test.
    struct Ole(bool);

    impl Ole {
        fn new() -> Self {
            // SAFETY: no preconditions; paired with `OleUninitialize` in `drop`.
            Self(unsafe { OleInitialize(None) }.is_ok())
        }
    }

    impl Drop for Ole {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: pairs with the successful `OleInitialize` of `new`.
                unsafe { OleUninitialize() };
            }
        }
    }

    #[test]
    fn a_text_is_offered_as_it_is() {
        let _ole = Ole::new();
        let text = "строка и line\r\nsecond";
        let object = text_object(text).unwrap();
        let format = text_format();
        // SAFETY: the object answers with memory it owns until the medium
        // is released; the memory is read within its size.
        let offered = unsafe {
            let mut medium = object.GetData(&raw const format).unwrap();
            let memory = medium.u.hGlobal;
            let units = GlobalSize(memory) / size_of::<u16>();
            let start = GlobalLock(memory).cast::<u16>();
            let wide = slice::from_raw_parts(start, units).to_vec();
            let _ = GlobalUnlock(memory);
            ReleaseStgMedium(&raw mut medium);
            wide
        };
        let end = offered.iter().position(|unit| *unit == 0).unwrap();
        assert_eq!(String::from_utf16(&offered[..end]).unwrap(), text);
    }

    #[test]
    fn files_are_offered_as_a_list_of_files() {
        let _ole = Ole::new();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("note.txt");
        fs::write(&file, "text").unwrap();
        let gone = folder.path().join("gone.txt");

        let object = files_object(&[file, gone.clone()]).unwrap();
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ..text_format()
        };
        // SAFETY: the format lives for the call.
        assert_eq!(unsafe { object.QueryGetData(&raw const format) }, S_OK);

        assert_eq!(files_object(&[gone]).unwrap_err().code, "notFound");
        assert_eq!(files_object(&[]).unwrap_err().code, "notFound");
    }

    #[test]
    fn nothing_is_not_dragged() {
        assert_eq!(
            object_of(&Dragged::Text(String::new())).unwrap_err().code,
            "notFound"
        );
    }
}
