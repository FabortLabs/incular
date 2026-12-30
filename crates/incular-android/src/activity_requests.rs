//! The answers that callers of other activities wait for, by request code.
//! Here, on every host, tests reach it.

use incular_platform::device::DeviceReply;

/// Apart from the codes of permissions, text actions and those a subclass of
/// the activity is likely to use.
const FIRST: i32 = 0x2000;
const COUNT: i32 = 0x1000;

/// Requests whose activity is open.
#[derive(Debug)]
pub struct ActivityRequests<T> {
    waiting: Vec<(i32, DeviceReply<T>)>,
    next: i32,
}

impl<T> Default for ActivityRequests<T> {
    fn default() -> Self {
        Self {
            waiting: Vec::new(),
            next: 0,
        }
    }
}

impl<T> ActivityRequests<T> {
    /// Keeps `reply` and returns its request code. Codes come round again only
    /// after thousands of requests, so a late result does not reach the
    /// caller after.
    pub fn add(&mut self, reply: DeviceReply<T>) -> i32 {
        loop {
            let code = FIRST + self.next;
            self.next = (self.next + 1) % COUNT;
            if self.waiting.iter().all(|(waiting, _)| *waiting != code) {
                self.waiting.push((code, reply));
                return code;
            }
        }
    }

    /// Who waits for the result of `code`, once.
    pub fn take(&mut self, code: i32) -> Option<DeviceReply<T>> {
        let index = self
            .waiting
            .iter()
            .position(|(waiting, _)| *waiting == code)?;
        Some(self.waiting.swap_remove(index).1)
    }
}
