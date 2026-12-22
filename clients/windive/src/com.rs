//! Word and Outlook through their own automation interface (COM, late
//! bound): "make this word bold" is one call that hits exactly that word,
//! where keys and clicks have to find it on the screen first.

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, CLSIDFromProgID, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, DISPATCH_FLAGS,
    DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPATCH_PROPERTYPUTREF, DISPPARAMS, EXCEPINFO,
    IDispatch,
};
use windows::Win32::System::Ole::GetActiveObject;
use windows::Win32::System::Variant::{VARIANT, VT_BSTR, VT_DISPATCH, VT_EMPTY, VT_NULL, VariantChangeType};
use windows::core::{BSTR, GUID, Interface, PCWSTR};

const LCID: u32 = 0x409;
const DISPID_PROPERTYPUT: i32 = -3;

pub type Res<T> = Result<T, String>;

/// An automation object (a Word document, an Outlook folder).
#[derive(Clone)]
pub struct Obj(IDispatch);

/// One value handed to a call.
pub enum A<'a> {
    I(i32),
    F(f64),
    B(bool),
    S(&'a str),
    O(&'a Obj),
}

impl A<'_> {
    fn variant(&self) -> VARIANT {
        match self {
            A::I(i) => VARIANT::from(*i),
            A::F(f) => VARIANT::from(*f),
            A::B(b) => VARIANT::from(*b),
            A::S(s) => VARIANT::from(BSTR::from(*s)),
            A::O(o) => VARIANT::from(o.0.clone()),
        }
    }
}

/// What came back.
pub struct V(VARIANT);

impl V {
    pub fn obj(&self) -> Res<Obj> {
        if self.0.vt() != VT_DISPATCH {
            return Err("nichts gefunden".into());
        }
        IDispatch::try_from(&self.0).map(Obj).map_err(|e| e.message())
    }

    pub fn str(&self) -> String {
        if self.0.vt() == VT_EMPTY || self.0.vt() == VT_NULL {
            return String::new();
        }
        if self.0.vt() == VT_BSTR {
            return BSTR::try_from(&self.0).map(|b| b.to_string()).unwrap_or_default();
        }
        let mut s = VARIANT::default();
        // SAFETY: both variants live for the call.
        unsafe {
            if VariantChangeType(&mut s, &self.0, Default::default(), VT_BSTR).is_err() {
                return String::new();
            }
        }
        BSTR::try_from(&s).map(|b| b.to_string()).unwrap_or_default()
    }

    pub fn int(&self) -> i32 {
        i32::try_from(&self.0).unwrap_or(0)
    }

    pub fn num(&self) -> f64 {
        f64::try_from(&self.0).unwrap_or(0.0)
    }

    pub fn yes(&self) -> bool {
        bool::try_from(&self.0).unwrap_or(false)
    }
}

/// COM on this thread; once more is fine.
pub fn init() {
    // SAFETY: plain call.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn class(progid: &str) -> Res<GUID> {
    let w: Vec<u16> = progid.encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated string for the call.
    unsafe { CLSIDFromProgID(PCWSTR(w.as_ptr())) }.map_err(|_| format!("{progid} ist auf diesem PC nicht installiert"))
}

impl Obj {
    /// The running program, if it runs.
    pub fn running(progid: &str) -> Option<Obj> {
        init();
        let id = class(progid).ok()?;
        let mut unk = None;
        // SAFETY: valid out pointer.
        unsafe { GetActiveObject(&id, None, &mut unk) }.ok()?;
        unk?.cast::<IDispatch>().ok().map(Obj)
    }

    /// A program of its own (Word starts another one, Outlook gives the one
    /// that runs).
    pub fn start(progid: &str) -> Res<Obj> {
        init();
        let id = class(progid)?;
        // SAFETY: a registered local server.
        unsafe { CoCreateInstance::<_, IDispatch>(&id, None, CLSCTX_LOCAL_SERVER) }
            .map(Obj)
            .map_err(|e| format!("{progid} startete nicht: {}", e.message()))
    }

    /// The object model behind a window (Word's document area, "_WwG").
    pub fn of_window(h: HWND) -> Option<Obj> {
        const OBJID_NATIVEOM: u32 = 0xFFFF_FFF0;
        init();
        let mut p = std::ptr::null_mut();
        // SAFETY: on success p holds one reference to an IDispatch.
        unsafe {
            windows::Win32::UI::Accessibility::AccessibleObjectFromWindow(h, OBJID_NATIVEOM, &IDispatch::IID, &mut p)
                .ok()?;
            (!p.is_null()).then(|| Obj(IDispatch::from_raw(p)))
        }
    }

    fn invoke(&self, name: &str, kind: DISPATCH_FLAGS, args: &[A]) -> Res<V> {
        let w: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let pw = PCWSTR(w.as_ptr());
        // Arguments go last to first.
        let mut v: Vec<VARIANT> = args.iter().rev().map(A::variant).collect();
        let put = kind == DISPATCH_PROPERTYPUT || kind == DISPATCH_PROPERTYPUTREF;
        let mut named = DISPID_PROPERTYPUT;
        // Office answers "busy" while a menu is open or it still starts.
        let start = std::time::Instant::now();
        loop {
            let mut id = 0i32;
            let mut out = VARIANT::default();
            let mut ex = EXCEPINFO::default();
            let p = DISPPARAMS {
                rgvarg: v.as_mut_ptr(),
                rgdispidNamedArgs: if put { &mut named } else { std::ptr::null_mut() },
                cArgs: v.len() as u32,
                cNamedArgs: u32::from(put),
            };
            // SAFETY: every pointer outlives the call; the arguments are
            // owned by `v`.
            let r = unsafe {
                self.0
                    .GetIDsOfNames(&GUID::zeroed(), &pw, 1, LCID, &mut id)
                    .and_then(|()| {
                        self.0
                            .Invoke(id, &GUID::zeroed(), LCID, kind, &p, Some(&mut out), Some(&mut ex), None)
                    })
            };
            let Err(e) = r else { return Ok(V(out)) };
            let busy = [0x8001_0001u32, 0x8001_010A].contains(&(e.code().0 as u32));
            if busy && start.elapsed() < std::time::Duration::from_secs(4) {
                std::thread::sleep(std::time::Duration::from_millis(60));
                continue;
            }
            let why = ex.bstrDescription.to_string();
            return Err(if busy {
                "Das Programm ist beschäftigt (ein Fenster oder Menü ist dort offen).".into()
            } else if why.trim().is_empty() {
                format!("{name}: {}", e.message())
            } else {
                why
            });
        }
    }

    pub fn get(&self, name: &str) -> Res<V> {
        self.invoke(name, DISPATCH_PROPERTYGET, &[])
    }

    /// A property with arguments, or a method: Office mixes the two.
    pub fn call(&self, name: &str, args: &[A]) -> Res<V> {
        self.invoke(name, DISPATCH_FLAGS(DISPATCH_METHOD.0 | DISPATCH_PROPERTYGET.0), args)
    }

    pub fn set(&self, name: &str, v: A) -> Res<()> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &[v]).map(|_| ())
    }

    pub fn set_ref(&self, name: &str, o: &Obj) -> Res<()> {
        self.invoke(name, DISPATCH_PROPERTYPUTREF, &[A::O(o)]).map(|_| ())
    }

    pub fn obj(&self, name: &str) -> Res<Obj> {
        self.get(name)?.obj()
    }

    /// `path` of objects: "Session.Accounts".
    pub fn at(&self, path: &str) -> Res<Obj> {
        let mut o = self.clone();
        for p in path.split('.') {
            o = o.obj(p)?;
        }
        Ok(o)
    }

    pub fn item(&self, i: i32) -> Res<Obj> {
        self.call("Item", &[A::I(i)])?.obj()
    }

    pub fn count(&self) -> i32 {
        self.get("Count").map(|v| v.int()).unwrap_or(0)
    }

    /// Every element of a collection.
    pub fn each(&self) -> impl Iterator<Item = Obj> + '_ {
        (1..=self.count()).filter_map(|i| self.item(i).ok())
    }

    pub fn text(&self, name: &str) -> String {
        self.get(name).map(|v| v.str()).unwrap_or_default()
    }
}
