use std::ffi::CStr;
use std::ffi::c_char;
use std::ffi::c_int;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem;
use std::os::fd::BorrowedFd;
use std::os::fd::FromRawFd;
use std::os::fd::IntoRawFd;
use std::os::fd::OwnedFd;
use std::ptr;

use rustix::event::PollFd;
use rustix::event::PollFlags;
use rustix::fs::Mode;
use rustix::fs::OFlags;
use thiserror::Error;

use super::dynamic_library::DynamicLibrary;
use super::dynamic_library::LoadError;

const LIBINPUT: &CStr = c"libinput.so.10";
const LIBUDEV: &CStr = c"libudev.so.1";
const ASSIGNED: c_int = 0;

pub type Handle = *mut c_void;

#[repr(C)]
struct Interface {
    open_restricted: unsafe extern "C" fn(*const c_char, c_int, *mut c_void) -> c_int,
    close_restricted: unsafe extern "C" fn(c_int, *mut c_void),
}

unsafe extern "C" fn open_restricted(
    path: *const c_char,
    flags: c_int,
    _user_data: *mut c_void,
) -> c_int {
    // SAFETY: libinput passes a NUL-terminated path that lives for this call.
    let path = unsafe { CStr::from_ptr(path) };
    let flags = OFlags::from_bits_retain(flags.cast_unsigned()) | OFlags::CLOEXEC;
    match rustix::fs::open(path, flags, Mode::empty()) {
        Ok(fd) => fd.into_raw_fd(),
        Err(error) => -error.raw_os_error(),
    }
}

unsafe extern "C" fn close_restricted(fd: c_int, _user_data: *mut c_void) {
    // SAFETY: libinput hands back, once, an fd that open_restricted opened and gave away.
    drop(unsafe { OwnedFd::from_raw_fd(fd) });
}

static INTERFACE: Interface = Interface {
    open_restricted,
    close_restricted,
};

type PathCreateContext = unsafe extern "C" fn(*const Interface, *mut c_void) -> Handle;
type UdevCreateContext = unsafe extern "C" fn(*const Interface, *mut c_void, Handle) -> Handle;
type AddDevice = unsafe extern "C" fn(Handle, *const c_char) -> Handle;
type AssignSeat = unsafe extern "C" fn(Handle, *const c_char) -> c_int;
type NewUdev = unsafe extern "C" fn() -> Handle;
type ToHandle = unsafe extern "C" fn(Handle) -> Handle;
type ToInt = unsafe extern "C" fn(Handle) -> c_int;
type Destroy = unsafe extern "C" fn(Handle);

#[derive(Debug, Error)]
pub enum SeatError {
    #[error(transparent)]
    Load(#[from] LoadError),
    #[error("libudev made no context")]
    NoUdev,
    #[error("libinput made no context")]
    NoContext,
    #[error("libinput can't take seat {0}")]
    Seat(String),
}

pub struct Libinput {
    path_create_context: PathCreateContext,
    path_add_device: AddDevice,
    udev_create_context: UdevCreateContext,
    udev_assign_seat: AssignSeat,
    unref: ToHandle,
    get_fd: ToInt,
    dispatch: ToInt,
    get_event: ToHandle,
    event_type: ToInt,
    event_destroy: Destroy,
    library: DynamicLibrary,
}

impl Libinput {
    pub fn load() -> Result<Libinput, LoadError> {
        let library = DynamicLibrary::open(LIBINPUT)?;
        let found = |name: &CStr| library.symbol(name);
        // SAFETY: each symbol has the C signature libinput.h gives it: the type transmuted to.
        unsafe {
            Ok(Libinput {
                path_create_context: mem::transmute::<*mut c_void, PathCreateContext>(found(
                    c"libinput_path_create_context",
                )?),
                path_add_device: mem::transmute::<*mut c_void, AddDevice>(found(
                    c"libinput_path_add_device",
                )?),
                udev_create_context: mem::transmute::<*mut c_void, UdevCreateContext>(found(
                    c"libinput_udev_create_context",
                )?),
                udev_assign_seat: mem::transmute::<*mut c_void, AssignSeat>(found(
                    c"libinput_udev_assign_seat",
                )?),
                unref: mem::transmute::<*mut c_void, ToHandle>(found(c"libinput_unref")?),
                get_fd: mem::transmute::<*mut c_void, ToInt>(found(c"libinput_get_fd")?),
                dispatch: mem::transmute::<*mut c_void, ToInt>(found(c"libinput_dispatch")?),
                get_event: mem::transmute::<*mut c_void, ToHandle>(found(c"libinput_get_event")?),
                event_type: mem::transmute::<*mut c_void, ToInt>(found(
                    c"libinput_event_get_type",
                )?),
                event_destroy: mem::transmute::<*mut c_void, Destroy>(found(
                    c"libinput_event_destroy",
                )?),
                library,
            })
        }
    }

    pub fn symbol(&self, name: &CStr) -> Result<*mut c_void, LoadError> {
        self.library.symbol(name)
    }

    #[must_use]
    pub fn open_device(&self, device_path: &CStr) -> Option<(Context<'_>, Device<'_>)> {
        // SAFETY: the interface is static, so it outlives the context.
        let raw = unsafe { (self.path_create_context)(&raw const INTERFACE, ptr::null_mut()) };
        let context = self.adopt(raw)?;
        // SAFETY: the context is a live path context and device_path a C string.
        let device = unsafe { (self.path_add_device)(context.raw, device_path.as_ptr()) };
        if device.is_null() {
            return None;
        }
        Some((
            context,
            Device {
                raw: device,
                library: PhantomData,
            },
        ))
    }

    pub fn open_seat(&self, seat: &CStr) -> Result<Context<'_>, SeatError> {
        let udev_library = DynamicLibrary::open(LIBUDEV)?;
        // SAFETY: udev_new and udev_unref have these signatures in libudev.h.
        let (new_udev, unref_udev) = unsafe {
            (
                mem::transmute::<*mut c_void, NewUdev>(udev_library.symbol(c"udev_new")?),
                mem::transmute::<*mut c_void, ToHandle>(udev_library.symbol(c"udev_unref")?),
            )
        };
        // SAFETY: udev_new takes nothing and returns a new reference or null.
        let udev = unsafe { new_udev() };
        if udev.is_null() {
            return Err(SeatError::NoUdev);
        }
        // SAFETY: the interface is static and udev live; libinput takes its own reference.
        let raw =
            unsafe { (self.udev_create_context)(&raw const INTERFACE, ptr::null_mut(), udev) };
        // SAFETY: our reference to udev is no longer used; libinput holds its own.
        unsafe { unref_udev(udev) };
        let context = self.adopt(raw).ok_or(SeatError::NoContext)?;
        // SAFETY: the context is a live udev context and seat a C string.
        let assigned = unsafe { (self.udev_assign_seat)(context.raw, seat.as_ptr()) };
        if assigned != ASSIGNED {
            return Err(SeatError::Seat(seat.to_string_lossy().into_owned()));
        }
        Ok(context)
    }

    fn adopt(&self, raw: Handle) -> Option<Context<'_>> {
        if raw.is_null() {
            return None;
        }
        Some(Context { library: self, raw })
    }
}

pub struct Device<'lib> {
    raw: Handle,
    library: PhantomData<&'lib Libinput>,
}

impl Device<'_> {
    #[must_use]
    pub fn as_raw(&self) -> Handle {
        self.raw
    }
}

pub struct Context<'lib> {
    library: &'lib Libinput,
    raw: Handle,
}

impl Context<'_> {
    #[must_use]
    pub fn as_fd(&self) -> BorrowedFd<'_> {
        // SAFETY: the context is live as long as self.
        let fd = unsafe { (self.library.get_fd)(self.raw) };
        // SAFETY: libinput keeps this fd open until the context is unreffed, which needs self.
        unsafe { BorrowedFd::borrow_raw(fd) }
    }

    #[must_use]
    pub fn wait_until_readable(&self) -> bool {
        let fd = self.as_fd();
        let mut readable = [PollFd::new(&fd, PollFlags::IN)];
        rustix::event::poll(&mut readable, None).is_ok_and(|ready| ready > 0)
    }

    pub fn dispatch(&self) {
        // SAFETY: the context is live as long as self.
        unsafe { (self.library.dispatch)(self.raw) };
    }

    #[must_use]
    pub fn next_event(&self) -> Option<Event<'_>> {
        // SAFETY: the context is live as long as self.
        let raw = unsafe { (self.library.get_event)(self.raw) };
        if raw.is_null() {
            return None;
        }
        Some(Event {
            library: self.library,
            raw,
        })
    }
}

impl Drop for Context<'_> {
    fn drop(&mut self) {
        // SAFETY: the context is ours and nothing of it is used after this.
        unsafe { (self.library.unref)(self.raw) };
    }
}

pub struct Event<'ctx> {
    library: &'ctx Libinput,
    raw: Handle,
}

impl Event<'_> {
    #[must_use]
    pub fn kind(&self) -> c_int {
        // SAFETY: the event is live until its drop.
        unsafe { (self.library.event_type)(self.raw) }
    }

    #[must_use]
    pub fn as_raw(&self) -> Handle {
        self.raw
    }
}

impl Drop for Event<'_> {
    fn drop(&mut self) {
        // SAFETY: the event was handed to us by libinput_get_event and is destroyed once.
        unsafe { (self.library.event_destroy)(self.raw) };
    }
}
