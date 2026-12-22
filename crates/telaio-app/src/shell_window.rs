//! Being the file manager that "Show in folder" finds on Windows.
//!
//! An application that shows a file in its folder calls `SHOpenFolderAndSelectItems`. Windows opens
//! the folder with the command of the registry, which gets the folder alone, and then looks for the
//! new window in `IShellWindows` to ask it to select the file. Without a window there, the
//! application waits for 20 seconds. [`answer`] registers one, without showing anything: the file
//! manager opens its own window at once and selects what arrives here.

// COM has no safe way in: this module and `cli` are the only ones with an exception.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::{IOleWindow_Impl, OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{
    BOOL, BSTR, GUID, HRESULT, IUnknownImpl as _, Interface as _, PCWSTR, Ref, Result, implement, w,
};

/// A file that another application asks to select.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub path: PathBuf,
    /// Besides the ones already selected, for an application that shows several.
    pub add: bool,
}

/// Registers a window for `folder` and calls `select` with each file it is asked to select, for
/// `time`. It blocks: call it on a thread of its own.
pub fn answer(folder: &Path, time: Duration, select: impl Fn(Asked) + 'static) -> io::Result<()> {
    // Dropped in the opposite order: the registrations end before COM does.
    let _apartment = Apartment::enter()?;
    let select: Rc<dyn Fn(Asked)> = Rc::new(select);
    let _registered = ItemId::all_of(folder)?
        .into_iter()
        .map(|item| Registered::new(item, select.clone()))
        .collect::<Result<Vec<_>>>()?;
    serve(time);
    Ok(())
}

/// COM on this thread, until dropped.
struct Apartment;

impl Apartment {
    fn enter() -> Result<Self> {
        // SAFETY: no arguments to get wrong; `Drop` balances it on the same thread.
        unsafe { OleInitialize(None)? };
        Ok(Apartment)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: only made by a successful `OleInitialize` on this thread.
        unsafe { OleUninitialize() };
    }
}

/// An item of the shell, given back to COM when dropped.
struct ItemId(*mut ITEMIDLIST);

impl ItemId {
    /// The ways in which Windows names the folder `path`. What is inside the folder of the user has
    /// two, from the disk and from the user, which are not equal for `IShellWindows`: each
    /// application asks with one or the other.
    fn all_of(path: &Path) -> Result<Vec<Self>> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let name = PCWSTR(wide.as_ptr());
        let mut item = std::ptr::null_mut();
        // SAFETY: `wide` ends in zero and outlives the calls, and `item` receives a list. The
        // second list may be null, which is only compared after checking it.
        unsafe {
            SHParseDisplayName(name, None, &mut item, 0, None)?;
            let mut all = vec![ItemId(item)];
            let from_disk = ItemId(ILCreateFromPathW(name));
            if !from_disk.0.is_null() && !ILIsEqual(from_disk.0, item).as_bool() {
                all.push(from_disk);
            }
            Ok(all)
        }
    }

    /// The path of `child`, an item inside this one.
    fn path_of(&self, child: *const ITEMIDLIST) -> Result<PathBuf> {
        // SAFETY: both lists are valid for the call. The new list and the name belong to this
        // function, which frees them, and the name is read before that.
        unsafe {
            let whole = ItemId(ILCombine(Some(self.0), Some(child)));
            let name = SHGetNameFromIDList(whole.0, SIGDN_DESKTOPABSOLUTEPARSING)?;
            let path = std::ffi::OsString::from_wide(name.as_wide());
            CoTaskMemFree(Some(name.0 as *const c_void));
            Ok(path.into())
        }
    }

    fn variant(&self) -> Result<VARIANT> {
        // SAFETY: `ILGetSize` is the length in bytes of this valid list, which is copied.
        unsafe { InitVariantFromBuffer(self.0 as *const c_void, ILGetSize(Some(self.0))) }
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell for the caller, and freed only here. Null is fine.
        unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
    }
}

/// A window in `IShellWindows`, until dropped.
struct Registered {
    windows: IShellWindows,
    window: HWND,
    cookies: Vec<i32>,
}

impl Registered {
    fn new(folder: ItemId, select: Rc<dyn Fn(Asked)>) -> Result<Self> {
        let place = folder.variant()?;
        let nowhere = VARIANT::default();
        // SAFETY: plain Win32 and COM calls on this thread, which has an apartment. Every pointer
        // is to a local that outlives its call.
        unsafe {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
            // Never shown, and of a class of the system: it only has to exist.
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?;
            // From here on, `Drop` undoes what was done if something fails.
            let mut registered = Registered {
                windows,
                window,
                cookies: Vec::new(),
            };
            let browser: IWebBrowserApp = Browser {
                window,
                folder,
                select,
            }
            .into();
            let windows = registered.windows.clone();
            // With the place from the start: it is looked at as soon as the window registers.
            let thread = GetCurrentThreadId() as i32;
            let pending = windows.RegisterPending(thread, &place, &nowhere, SWC_BROWSER)?;
            registered.cookies.push(pending);
            let browser: IDispatch = browser.cast()?;
            // A handle always fits in 32 bits.
            let cookie = windows.Register(&browser, window.0 as usize as i32, SWC_BROWSER)?;
            // The pending one becomes this one, usually under the same number.
            if cookie != pending {
                registered.cookies.push(cookie);
            }
            windows.OnNavigate(cookie, &place)?;
            Ok(registered)
        }
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        // SAFETY: the cookies and the window are of this value, made on this same thread.
        unsafe {
            for cookie in &self.cookies {
                let _ = self.windows.Revoke(*cookie);
            }
            let _ = DestroyWindow(self.window);
        }
    }
}

/// Runs the messages of this thread for `time`: COM calls arrive as messages.
fn serve(time: Duration) {
    // SAFETY: the timer is of this thread and `message` is a local.
    unsafe {
        let timer = SetTimer(None, 0, time.as_millis() as u32, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_TIMER && message.wParam.0 == timer {
                break;
            }
            DispatchMessageW(&message);
        }
        let _ = KillTimer(None, timer);
    }
}

/// What the shell sees: a browser window whose view selects files.
#[implement(IWebBrowserApp, IServiceProvider, IShellView)]
struct Browser {
    window: HWND,
    folder: ItemId,
    select: Rc<dyn Fn(Asked)>,
}

fn not_here<T>() -> Result<T> {
    Err(E_NOTIMPL.into())
}

impl Browser_Impl {
    /// This object, for the properties that lead from a window to its parts.
    fn dispatch(&self) -> Result<IDispatch> {
        self.to_interface::<IWebBrowserApp>().cast()
    }
}

impl IServiceProvider_Impl for Browser_Impl {
    /// The shell asks for the browser of the window and then for its view: both are this object.
    fn QueryService(
        &self,
        _service: *const GUID,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        // SAFETY: the caller follows the rules of COM: both pointers are valid for the call.
        unsafe { self.QueryInterface(interface, object).ok() }
    }
}

impl IOleWindow_Impl for Browser_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.window)
    }

    fn ContextSensitiveHelp(&self, _enter: BOOL) -> Result<()> {
        not_here()
    }
}

impl IShellView_Impl for Browser_Impl {
    fn SelectItem(&self, item: *const ITEMIDLIST, flags: u32) -> Result<()> {
        let flags = _SVSIF(flags as i32);
        if item.is_null() || flags.0 & SVSI_SELECT.0 == 0 {
            return Ok(());
        }
        (self.select)(Asked {
            path: self.folder.path_of(item)?,
            add: flags.0 & SVSI_DESELECTOTHERS.0 == 0,
        });
        Ok(())
    }

    fn TranslateAccelerator(&self, _message: *const MSG) -> HRESULT {
        E_NOTIMPL
    }

    fn EnableModeless(&self, _enable: BOOL) -> Result<()> {
        Ok(())
    }

    fn UIActivate(&self, _state: u32) -> Result<()> {
        Ok(())
    }

    fn Refresh(&self) -> Result<()> {
        Ok(())
    }

    fn CreateViewWindow(
        &self,
        _previous: Ref<IShellView>,
        _settings: *const FOLDERSETTINGS,
        _browser: Ref<IShellBrowser>,
        _area: *const RECT,
    ) -> Result<HWND> {
        not_here()
    }

    fn DestroyViewWindow(&self) -> Result<()> {
        Ok(())
    }

    fn GetCurrentInfo(&self) -> Result<FOLDERSETTINGS> {
        Ok(FOLDERSETTINGS::default())
    }

    fn AddPropertySheetPages(
        &self,
        _reserved: u32,
        _add: LPFNSVADDPROPSHEETPAGE,
        _value: LPARAM,
    ) -> Result<()> {
        not_here()
    }

    fn SaveViewState(&self) -> Result<()> {
        Ok(())
    }

    fn GetItemObject(
        &self,
        _item: &_SVGIO,
        _interface: *const GUID,
        _object: *mut *mut c_void,
    ) -> Result<()> {
        Err(E_NOINTERFACE.into())
    }
}

impl IDispatch_Impl for Browser_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(0)
    }

    fn GetTypeInfo(&self, _index: u32, _language: u32) -> Result<ITypeInfo> {
        not_here()
    }

    fn GetIDsOfNames(
        &self,
        _interface: *const GUID,
        _names: *const PCWSTR,
        _count: u32,
        _language: u32,
        _ids: *mut i32,
    ) -> Result<()> {
        Err(DISP_E_UNKNOWNNAME.into())
    }

    fn Invoke(
        &self,
        _member: i32,
        _interface: *const GUID,
        _language: u32,
        _flags: DISPATCH_FLAGS,
        _parameters: *const DISPPARAMS,
        _result: *mut VARIANT,
        _exception: *mut EXCEPINFO,
        _wrong: *mut u32,
    ) -> Result<()> {
        Err(DISP_E_MEMBERNOTFOUND.into())
    }
}

impl IWebBrowser_Impl for Browser_Impl {
    fn GoBack(&self) -> Result<()> {
        not_here()
    }

    fn GoForward(&self) -> Result<()> {
        not_here()
    }

    fn GoHome(&self) -> Result<()> {
        not_here()
    }

    fn GoSearch(&self) -> Result<()> {
        not_here()
    }

    fn Navigate(
        &self,
        _address: &BSTR,
        _flags: *const VARIANT,
        _frame: *const VARIANT,
        _data: *const VARIANT,
        _headers: *const VARIANT,
    ) -> Result<()> {
        not_here()
    }

    fn Refresh(&self) -> Result<()> {
        Ok(())
    }

    fn Refresh2(&self, _level: *const VARIANT) -> Result<()> {
        Ok(())
    }

    fn Stop(&self) -> Result<()> {
        Ok(())
    }

    fn Application(&self) -> Result<IDispatch> {
        self.dispatch()
    }

    fn Parent(&self) -> Result<IDispatch> {
        self.dispatch()
    }

    fn Container(&self) -> Result<IDispatch> {
        self.dispatch()
    }

    fn Document(&self) -> Result<IDispatch> {
        self.dispatch()
    }

    fn TopLevelContainer(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_TRUE)
    }

    fn Type(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn Left(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetLeft(&self, _left: i32) -> Result<()> {
        not_here()
    }

    fn Top(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetTop(&self, _top: i32) -> Result<()> {
        not_here()
    }

    fn Width(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetWidth(&self, _width: i32) -> Result<()> {
        not_here()
    }

    fn Height(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetHeight(&self, _height: i32) -> Result<()> {
        not_here()
    }

    fn LocationName(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn LocationURL(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn Busy(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }
}

impl IWebBrowserApp_Impl for Browser_Impl {
    fn Quit(&self) -> Result<()> {
        Ok(())
    }

    fn ClientToWindow(&self, _x: *mut i32, _y: *mut i32) -> Result<()> {
        Ok(())
    }

    fn PutProperty(&self, _name: &BSTR, _value: &VARIANT) -> Result<()> {
        not_here()
    }

    fn GetProperty(&self, _name: &BSTR) -> Result<VARIANT> {
        not_here()
    }

    fn Name(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.window.0 as isize))
    }

    fn FullName(&self) -> Result<BSTR> {
        let program = std::env::current_exe().map_err(|_| E_FAIL)?;
        Ok(BSTR::from(program.to_string_lossy().as_ref()))
    }

    fn Path(&self) -> Result<BSTR> {
        self.FullName()
    }

    fn Visible(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetVisible(&self, _visible: VARIANT_BOOL) -> Result<()> {
        not_here()
    }

    fn StatusBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetStatusBar(&self, _shown: VARIANT_BOOL) -> Result<()> {
        not_here()
    }

    fn StatusText(&self) -> Result<BSTR> {
        Ok(BSTR::new())
    }

    fn SetStatusText(&self, _text: &BSTR) -> Result<()> {
        not_here()
    }

    fn ToolBar(&self) -> Result<i32> {
        Ok(0)
    }

    fn SetToolBar(&self, _shown: i32) -> Result<()> {
        not_here()
    }

    fn MenuBar(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetMenuBar(&self, _shown: VARIANT_BOOL) -> Result<()> {
        not_here()
    }

    fn FullScreen(&self) -> Result<VARIANT_BOOL> {
        Ok(VARIANT_FALSE)
    }

    fn SetFullScreen(&self, _full: VARIANT_BOOL) -> Result<()> {
        not_here()
    }
}
