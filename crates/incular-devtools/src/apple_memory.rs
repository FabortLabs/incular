//! Memory of this process on macOS and iOS, from the Mach kernel's
//! `task_info`. These few declarations are all it takes, so the crate
//! depends on no binding of the system library, which `std` links anyway.

use incular_devtools_protocol::ProcessMemory;

/// `TASK_VM_INFO` in `<mach/task_info.h>`.
const TASK_VM_INFO: u32 = 22;
/// `KERN_SUCCESS` in `<mach/kern_return.h>`.
const KERN_SUCCESS: i32 = 0;

/// `struct task_vm_info` in `<mach/task_info.h>`, up to and with the field of
/// its first revision (macOS 10.11 and iOS 9). Later revisions only add
/// fields after these, and the kernel fills as many as the caller's count has
/// room for. The header packs the structure to 4 bytes, which moves nothing
/// here: every 8-byte field already starts at a multiple of 8.
#[repr(C)]
#[derive(Default)]
struct TaskVmInfo {
    virtual_size: u64,
    region_count: i32,
    page_size: i32,
    resident_size: u64,
    resident_size_peak: u64,
    /// `device` to `compressed_lifetime`, which nothing here reads.
    breakdown: [u64; 14],
    phys_footprint: u64,
}

/// The size of [`TaskVmInfo`] in `natural_t`, as `task_info` counts it:
/// `TASK_VM_INFO_REV1_COUNT`.
const TASK_VM_INFO_COUNT: u32 = (size_of::<TaskVmInfo>() / size_of::<u32>()) as u32;
const _: () = assert!(TASK_VM_INFO_COUNT == 38);

unsafe extern "C" {
    /// The send right to this task's own port, which `mach_task_self()` reads.
    #[link_name = "mach_task_self_"]
    static TASK_SELF: u32;

    fn task_info(task: u32, flavor: u32, info: *mut i32, count: *mut u32) -> i32;
}

/// The physical footprint, which Activity Monitor and Xcode show and iOS
/// limits, with the resident bytes and their peak. `None` when the kernel
/// refuses the question.
pub(crate) fn process_memory() -> Option<ProcessMemory> {
    let mut info = TaskVmInfo::default();
    let mut count = TASK_VM_INFO_COUNT;
    // SAFETY: the port of this task is set before `main` and stays valid.
    // `info` holds the `count` naturals that the call may write, all of them
    // plain integers, and both pointers live through the call.
    let result = unsafe {
        task_info(
            TASK_SELF,
            TASK_VM_INFO,
            (&raw mut info).cast(),
            &raw mut count,
        )
    };
    (result == KERN_SUCCESS).then(|| ProcessMemory {
        private_bytes: info.phys_footprint,
        resident_bytes: info.resident_size,
        peak_resident_bytes: info.resident_size_peak,
        ..ProcessMemory::default()
    })
}
