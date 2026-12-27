//! COM apartments and late-bound (`IDispatch`) calls.

use std::marker::PhantomData;
use std::mem::ManuallyDrop;

use windows::Win32::Foundation::DISP_E_PARAMNOTFOUND;
use windows::Win32::System::Com::{
    CLSCTX_SERVER, CLSIDFromProgID, COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, DISPATCH_FLAGS,
    DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS, EXCEPINFO, IDispatch,
};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::{
    VAR_CHANGE_FLAGS, VARIANT, VARIANT_0, VARIANT_0_0, VARIANT_0_0_0, VT_DISPATCH, VT_ERROR, VT_I4,
    VariantChangeType,
};
use windows::core::{BSTR, GUID, HSTRING, PCWSTR};

use crate::office::{Arg, ComFailure, ComObject};

/// COM initialised on the current thread until dropped.
///
/// A thread that is already in the other kind of apartment stays there, and
/// dropping the guard then does nothing.
#[derive(Debug)]
pub(crate) struct ComApartment {
    uninitialize: bool,
    // `CoUninitialize` must run on the thread that initialised.
    _not_send: PhantomData<*const ()>,
}

impl ComApartment {
    /// For job threads, as the plain .NET threads of the original.
    pub(crate) fn multithreaded() -> Self {
        Self::new(COINIT_MULTITHREADED)
    }

    /// For the shell and the taskbar.
    pub(crate) fn single_threaded() -> Self {
        Self::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
    }

    fn new(model: COINIT) -> Self {
        // SAFETY: no reserved pointer; a successful call is balanced in `drop`.
        let result = unsafe { CoInitializeEx(None, model) };
        Self {
            uninitialize: result.is_ok(),
            _not_send: PhantomData,
        }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.uninitialize {
            // SAFETY: balances the successful `CoInitializeEx` of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// English (United States): the culture NetOffice passes on every call, so
/// that Office reads arguments the same way whatever the user's locale.
const LCID: u32 = 0x0409;

/// The member id that stands for the object itself in type information.
const MEMBERID_NIL: i32 = -1;

/// An automation object. Must only live while a [`ComApartment`] does.
#[derive(Debug)]
pub(crate) struct Dispatch(IDispatch);

impl Dispatch {
    /// `Activator.CreateInstance(Type.GetTypeFromProgID(prog_id))`.
    pub(crate) fn create(prog_id: &str) -> windows::core::Result<Self> {
        let prog_id = HSTRING::from(prog_id);
        // SAFETY: `prog_id` is NUL terminated and outlives the call.
        let class = unsafe { CLSIDFromProgID(&prog_id) }?;
        // SAFETY: `class` is a live GUID and no aggregation is requested.
        let object = unsafe { CoCreateInstance(&class, None, CLSCTX_SERVER) }?;
        Ok(Self(object))
    }

    fn invoke(
        &self,
        name: &str,
        flags: DISPATCH_FLAGS,
        args: &[Arg<'_>],
    ) -> windows::core::Result<VARIANT> {
        let name = HSTRING::from(name);
        let names = [PCWSTR(name.as_ptr())];
        let mut member = 0;
        // SAFETY: one name and room for one id; the name outlives the call.
        unsafe {
            self.0
                .GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, LCID, &mut member)
        }?;

        // `DISPPARAMS` lists arguments from last to first. The VARIANTs own
        // their strings and release them when dropped.
        let mut values: Vec<VARIANT> = args.iter().rev().map(variant).collect();
        let mut property_put = DISPID_PROPERTYPUT;
        let named = flags == DISPATCH_PROPERTYPUT;
        let parameters = DISPPARAMS {
            rgvarg: values.as_mut_ptr(),
            rgdispidNamedArgs: if named {
                &mut property_put
            } else {
                std::ptr::null_mut()
            },
            cArgs: values.len() as u32,
            cNamedArgs: u32::from(named),
        };
        let mut result = VARIANT::default();
        let mut exception = EXCEPINFO::default();
        // SAFETY: `parameters` points at `cArgs` initialised VARIANTs and
        // `cNamedArgs` ids, all alive across the call; `result` and
        // `exception` are live and owned here.
        let status = unsafe {
            self.0.Invoke(
                member,
                &GUID::zeroed(),
                LCID,
                flags,
                &parameters,
                Some(&mut result),
                Some(&mut exception),
                None,
            )
        };
        // The exception strings belong to the caller.
        drop(ManuallyDrop::into_inner(std::mem::take(
            &mut exception.bstrSource,
        )));
        drop(ManuallyDrop::into_inner(std::mem::take(
            &mut exception.bstrDescription,
        )));
        drop(ManuallyDrop::into_inner(std::mem::take(
            &mut exception.bstrHelpFile,
        )));
        status.map(|()| result)
    }

    /// A method, or a parameterised property, as `InvokeMember` with
    /// `InvokeMethod | GetProperty`.
    fn run(&self, name: &str, args: &[Arg<'_>]) -> Result<VARIANT, ComFailure> {
        self.invoke(name, DISPATCH_METHOD | DISPATCH_PROPERTYGET, args)
            .map_err(|_| ComFailure)
    }
}

fn variant(arg: &Arg<'_>) -> VARIANT {
    match *arg {
        Arg::Text(text) => VARIANT::from(BSTR::from(text)),
        Arg::Int(number) => VARIANT::from(number),
        Arg::Bool(flag) => VARIANT::from(flag),
        // `System.Reflection.Missing.Value`: an omitted optional argument.
        Arg::Missing => VARIANT {
            Anonymous: VARIANT_0 {
                Anonymous: ManuallyDrop::new(VARIANT_0_0 {
                    vt: VT_ERROR,
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: VARIANT_0_0_0 {
                        scode: DISP_E_PARAMNOTFOUND.0,
                    },
                }),
            },
        },
    }
}

/// The object in `value`; `None` for `Nothing` and empty values.
fn object(value: &VARIANT) -> Result<Option<Dispatch>, ComFailure> {
    if value.is_empty() {
        return Ok(None);
    }
    match IDispatch::try_from(value) {
        Ok(dispatch) => Ok(Some(Dispatch(dispatch))),
        // A null interface pointer.
        Err(_) if value.vt() == VT_DISPATCH => Ok(None),
        Err(_) => Err(ComFailure),
    }
}

/// Coerces a numeric result to a 32-bit integer.
fn integer(value: &VARIANT) -> Result<i32, ComFailure> {
    let mut converted = VARIANT::default();
    // SAFETY: both are initialised VARIANTs owned by this function or its
    // caller, and the destination does not alias the source.
    unsafe { VariantChangeType(&mut converted, value, VAR_CHANGE_FLAGS(0), VT_I4) }
        .map_err(|_| ComFailure)?;
    // SAFETY: a successful conversion to VT_I4 makes `lVal` the active field.
    Ok(unsafe { converted.Anonymous.Anonymous.Anonymous.lVal })
}

impl ComObject for Dispatch {
    fn call(&self, method: &str, args: &[Arg<'_>]) -> Result<(), ComFailure> {
        self.invoke(method, DISPATCH_METHOD, args)
            .map(drop)
            .map_err(|_| ComFailure)
    }

    fn call_object(&self, method: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure> {
        object(&self.run(method, args)?)
    }

    fn call_integer(&self, method: &str, args: &[Arg<'_>]) -> Result<i32, ComFailure> {
        integer(&self.run(method, args)?)
    }

    fn property(&self, name: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure> {
        let value = self
            .invoke(name, DISPATCH_PROPERTYGET, args)
            .map_err(|_| ComFailure)?;
        object(&value)
    }

    fn integer_property(&self, name: &str) -> Result<i32, ComFailure> {
        let value = self
            .invoke(name, DISPATCH_PROPERTYGET, &[])
            .map_err(|_| ComFailure)?;
        integer(&value)
    }

    fn set_property(&self, name: &str, value: Arg<'_>) -> Result<(), ComFailure> {
        self.invoke(name, DISPATCH_PROPERTYPUT, &[value])
            .map(drop)
            .map_err(|_| ComFailure)
    }

    fn type_name(&self) -> Option<String> {
        // SAFETY: index 0 is the only type information an object can have.
        let info = unsafe { self.0.GetTypeInfo(0, LCID) }.ok()?;
        let mut name = BSTR::new();
        let mut context = 0;
        // SAFETY: the out pointers are live; the unused ones are null.
        unsafe { info.GetDocumentation(MEMBERID_NIL, Some(&mut name), None, &mut context, None) }
            .ok()?;
        Some(String::from_utf16_lossy(&name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Scripting.Dictionary` is an automation object every Windows (and Wine)
    /// installation has, so the marshalling can be exercised without Office.
    fn dictionary() -> Dispatch {
        Dispatch::create("Scripting.Dictionary").expect("scripting runtime")
    }

    #[test]
    fn properties_and_argument_order() {
        let _apartment = ComApartment::multithreaded();
        let dictionary = dictionary();
        // vbTextCompare: keys become case-insensitive, proving the put.
        dictionary
            .set_property("CompareMode", Arg::Int(1))
            .expect("put");
        dictionary
            .call("Add", &[Arg::Text("Key é ☃"), Arg::Int(41)])
            .expect("add");
        assert_eq!(dictionary.integer_property("Count"), Ok(1));
        assert_eq!(
            dictionary.call_integer("Item", &[Arg::Text("kEY é ☃")]),
            Ok(41)
        );
        assert_eq!(dictionary.call_integer("Exists", &[Arg::Text("41")]), Ok(0));
    }

    #[test]
    fn booleans_and_missing_arguments_are_marshalled() {
        let _apartment = ComApartment::multithreaded();
        let dictionary = dictionary();
        dictionary
            .call("Add", &[Arg::Text("flag"), Arg::Bool(true)])
            .expect("add");
        // VARIANT_TRUE reads back as -1.
        assert_eq!(
            dictionary.call_integer("Item", &[Arg::Text("flag")]),
            Ok(-1)
        );
        dictionary
            .call("Add", &[Arg::Text("omitted"), Arg::Missing])
            .expect("add");
        assert_eq!(dictionary.integer_property("Count"), Ok(2));
    }

    #[test]
    fn failures_are_reported() {
        let _apartment = ComApartment::multithreaded();
        let dictionary = dictionary();
        dictionary
            .call("Add", &[Arg::Text("a"), Arg::Int(1)])
            .expect("add");
        // Raises a dispatch exception.
        assert_eq!(
            dictionary.call("Add", &[Arg::Text("a"), Arg::Int(2)]),
            Err(ComFailure)
        );
        assert_eq!(dictionary.call("NoSuchMember", &[]), Err(ComFailure));
        assert!(Dispatch::create("FileConverter.NoSuchProgId").is_err());
    }

    #[test]
    fn apartment_of_another_kind_is_left_alone() {
        let outer = ComApartment::multithreaded();
        let inner = ComApartment::single_threaded();
        assert!(outer.uninitialize);
        assert!(!inner.uninitialize);
    }
}
