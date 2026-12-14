//! One command encoder for all of a frame's passes.
//!
//! Every offscreen group, effect chain and the window pass used to record
//! into a command encoder of its own. Finishing an encoder costs tens of
//! microseconds of driver work on DX12 however little it holds, so a frame
//! of twenty blurred groups spent more time finishing encoders than
//! recording passes. Passes now borrow the frame's encoder through a
//! [`CommandLease`], which hands it back when dropped, also on an early
//! `?` return: a lost encoder would take the earlier groups' passes with
//! it, while caches already name the targets those passes fill.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(incular_d3d11)]
use crate::d3d11 as wgpu;

/// The frame's open encoder and the command buffers finished before it, in
/// the order the GPU must run them.
#[derive(Default)]
pub(super) struct FrameCommands {
    open: Option<wgpu::CommandEncoder>,
    finished: Vec<wgpu::CommandBuffer>,
}

/// Where leases return the frame's encoder.
#[derive(Clone, Default)]
pub(super) struct CommandSlot(Arc<Mutex<FrameCommands>>);

impl CommandSlot {
    /// Lends the open encoder, or a new one when none is open (the first
    /// pass since the last submission, or a lease taken while another is
    /// out).
    pub(super) fn lease(&self, device: &wgpu::Device) -> CommandLease {
        let open = self.lock().open.take();
        let encoder = open.unwrap_or_else(|| {
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("incular frame commands"),
            })
        });
        CommandLease {
            encoder: Some(encoder),
            slot: self.clone(),
        }
    }

    /// Takes every recorded command buffer, the open encoder finished
    /// last. Leases still out keep recording and return to the next batch.
    pub(super) fn take(&self) -> Vec<wgpu::CommandBuffer> {
        let mut commands = self.lock();
        if let Some(open) = commands.open.take() {
            let open = open.finish();
            commands.finished.push(open);
        }
        std::mem::take(&mut commands.finished)
    }

    /// Whether nothing was recorded since the last [`Self::take`].
    pub(super) fn is_empty(&self) -> bool {
        let commands = self.lock();
        commands.open.is_none() && commands.finished.is_empty()
    }

    /// An empty slot alone does not rule out an encoder still on loan.
    /// Every lease holds a clone; the renderer owns the only other handle.
    pub(super) fn fully_submitted(&self) -> bool {
        Arc::strong_count(&self.0) == 1 && self.is_empty()
    }

    pub(super) fn has_lease(&self) -> bool {
        Arc::strong_count(&self.0) != 1
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FrameCommands> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The frame's encoder, lent to one recording. Dropping it hands the
/// encoder back.
pub(super) struct CommandLease {
    encoder: Option<wgpu::CommandEncoder>,
    slot: CommandSlot,
}

impl Deref for CommandLease {
    type Target = wgpu::CommandEncoder;

    fn deref(&self) -> &wgpu::CommandEncoder {
        self.encoder
            .as_ref()
            .expect("a lease holds its encoder until dropped")
    }
}

impl DerefMut for CommandLease {
    fn deref_mut(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder
            .as_mut()
            .expect("a lease holds its encoder until dropped")
    }
}

impl Drop for CommandLease {
    fn drop(&mut self) {
        let Some(encoder) = self.encoder.take() else {
            return;
        };
        let mut commands = self.slot.lock();
        // A lease taken while another was out returns first: its encoder
        // runs before the one returned after it, as separate encoders
        // submitted in that order did.
        if let Some(earlier) = commands.open.replace(encoder) {
            let earlier = earlier.finish();
            commands.finished.push(earlier);
        }
    }
}
