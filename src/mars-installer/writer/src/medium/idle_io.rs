use std::io;

const IOPRIO_WHO_PROCESS: libc::c_int = 1;
const CALLING_THREAD: libc::c_int = 0;
const IOPRIO_CLASS_IDLE: libc::c_int = 3;
const IOPRIO_CLASS_SHIFT: libc::c_int = 13;

pub(super) fn lower_this_thread_to_idle() -> io::Result<()> {
    let idle = IOPRIO_CLASS_IDLE << IOPRIO_CLASS_SHIFT;
    // SAFETY: ioprio_set takes three integers and reads or writes no memory of ours; with
    // IOPRIO_WHO_PROCESS and 0 it changes only the calling thread's I/O priority.
    let result = unsafe {
        libc::syscall(
            libc::SYS_ioprio_set,
            IOPRIO_WHO_PROCESS,
            CALLING_THREAD,
            idle,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
