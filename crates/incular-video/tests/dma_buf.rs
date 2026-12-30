//! Frames in dma-bufs, for the CPU. Ordinary memory with a descriptor reads the
//! same way, and needs no driver.
#![cfg(target_os = "linux")]

use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::VideoFrame;
use incular_wgpu::{DmaBuf, DmaBufPlane};
use pollster::block_on;
use std::{fs::File, os::unix::fs::FileExt as _, sync::Arc};

/// A file of these bytes that has no name any more.
fn memory(bytes: &[u8]) -> File {
    let path = std::env::temp_dir().join(format!("incular-dma-buf-{}", std::process::id()));
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(&path)
        .unwrap();
    std::fs::remove_file(path).unwrap();
    file.write_all_at(bytes, 0).unwrap();
    file
}

fn frame(modifier: u64, keep: Arc<()>) -> VideoFrame {
    // Two rows of two pixels after four bytes, with a gap behind each row.
    let mut bytes = vec![9; 4];
    for row in [[1, 2, 3, 0, 4, 5, 6, 0], [7, 8, 9, 0, 10, 11, 12, 0]] {
        bytes.extend(row);
        bytes.extend([9; 4]);
    }
    let buffer = DmaBuf {
        width: 2,
        height: 2,
        format: u32::from_le_bytes(*b"XR24"),
        modifier,
        planes: vec![DmaBufPlane {
            fd: memory(&bytes).into(),
            stride: 12,
            offset: 4,
        }],
    };
    VideoFrame::from_dma_buf(Arc::new(buffer), keep)
}

#[test]
fn a_linear_buffer_can_be_read() {
    let keep = Arc::new(());
    let frame = frame(0, keep.clone());
    let pixels = block_on(frame.read()).unwrap();
    // The producer must not have it back while it is read.
    drop(frame);
    assert_eq!(Arc::strong_count(&keep), 2);
    assert_eq!(pixels.size(), PhysicalSize::new(2, 2));
    let rgba = [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255];
    assert_eq!(pixels.to_rgba(), rgba);
    drop(pixels);
    assert_eq!(Arc::strong_count(&keep), 1);
}

#[test]
fn only_the_driver_reads_tiles() {
    let tiled = frame(1, Arc::default());
    let read = block_on(tiled.read()).map(drop);
    assert_eq!(read, Err(DeviceError::Unsupported));
}
