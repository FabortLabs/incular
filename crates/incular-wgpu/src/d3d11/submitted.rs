//! Tells when the GPU has finished what was submitted to it. Direct3D 11 has
//! no callback for that, so whoever asks also looks after the earlier ones, and
//! so does each frame that is presented.

use std::collections::VecDeque;

use windows::{
    Win32::Graphics::Direct3D11::{
        D3D11_ASYNC_GETDATA_DONOTFLUSH, D3D11_QUERY_DESC, D3D11_QUERY_EVENT, ID3D11Query,
    },
    core::BOOL,
};

use super::Device;

type Done = Box<dyn FnOnce() + Send>;

/// In the order they were submitted in, which is the one they finish in.
#[derive(Default)]
pub(super) struct Submitted(VecDeque<(ID3D11Query, Done)>);

impl std::fmt::Debug for Submitted {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("Submitted")
            .field(&self.0.len())
            .finish()
    }
}

impl Device {
    pub(crate) fn on_submitted_work_done(&self, done: Done) {
        let mut query = None;
        // SAFETY: an initialized description, and an owned output.
        let created = unsafe {
            self.0.raw.CreateQuery(
                &D3D11_QUERY_DESC {
                    Query: D3D11_QUERY_EVENT,
                    MiscFlags: 0,
                },
                Some(&mut query),
            )
        };
        match query {
            Some(query) if created.is_ok() => {
                let mut submitted = self.submitted();
                // SAFETY: the query belongs to this device, whose context is
                // protected against use on several threads at once.
                unsafe { self.0.immediate.End(&query) };
                submitted.0.push_back((query, done));
            }
            // Only a lost device makes no queries: it reads nothing more.
            _ => return done(),
        }
        self.finish_submitted();
    }

    fn submitted(&self) -> std::sync::MutexGuard<'_, Submitted> {
        self.0
            .submitted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Tells those whose work the GPU has finished meanwhile.
    pub(super) fn finish_submitted(&self) {
        let finished = {
            let mut submitted = self.submitted();
            let mut finished = Vec::new();
            while let Some((query, _)) = submitted.0.front()
                && self.is_finished(query)
            {
                finished.extend(submitted.0.pop_front().map(|(_, done)| done));
            }
            finished
        };
        // Not under the lock: they may call back in.
        finished.into_iter().for_each(|done| done());
    }

    /// A lost device counts as finished.
    fn is_finished(&self, query: &ID3D11Query) -> bool {
        let mut finished = BOOL(0);
        // SAFETY: the query was ended on this context, and the answer goes
        // into a `BOOL` of the size that is given. While the GPU is busy the
        // call succeeds and leaves it at false.
        unsafe {
            let asked = self.0.immediate.GetData(
                query,
                Some((&raw mut finished).cast()),
                size_of::<BOOL>() as u32,
                D3D11_ASYNC_GETDATA_DONOTFLUSH.0.cast_unsigned(),
            );
            asked.is_err() || finished.as_bool()
        }
    }
}
