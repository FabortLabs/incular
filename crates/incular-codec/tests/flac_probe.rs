#![cfg(windows)]
use std::{sync::mpsc, thread, time::Duration};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::*},
    core::{GUID, HSTRING, Interface as _, Result},
};

fn packets(mut file: &[u8]) -> Vec<Vec<u8>> {
    let mut packets = Vec::new();
    while let Some((header, rest)) = file.split_first_chunk::<8>() {
        let length = u32::from_le_bytes(header[4..].try_into().unwrap());
        let (data, rest) = rest.split_at(length as usize);
        packets.push(data.to_vec());
        file = rest;
    }
    packets
}

unsafe fn show(kind: &IMFMediaType) {
    unsafe {
        for index in 0..kind.GetCount().unwrap() {
            let mut key = GUID::zeroed();
            kind.GetItemByIndex(index, &mut key, None).unwrap();
            let blob = kind.GetBlobSize(&key).ok().map(|size| {
                let mut bytes = vec![0; size as usize];
                kind.GetBlob(&key, &mut bytes, None).unwrap();
                bytes
            });
            println!("  {key:?} int {:?} guid {:?} blob {blob:02x?}", kind.GetUINT32(&key).ok(), kind.GetGUID(&key).ok());
        }
    }
}

unsafe fn sample(data: &[u8], time: i64) -> Result<IMFSample> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut start = std::ptr::null_mut();
        buffer.Lock(&mut start, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), start, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(data.len() as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(1)?;
        Ok(sample)
    }
}

unsafe fn try_with(name: &str, native: Option<IMFMediaType>, headers: &[u8], packets: &[Vec<u8>], drain: bool) -> Result<()> {
    unsafe {
        let info = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Audio, guidSubtype: MFAudioFormat_FLAC };
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFTEnumEx(MFT_CATEGORY_AUDIO_DECODER, MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT | MFT_ENUM_FLAG_SORTANDFILTER, Some(&info), None, &mut list, &mut count)?;
        println!("{name}: {count} decoders");
        let activate = (*list).clone().unwrap();
        let transform: IMFTransform = activate.ActivateObject()?;
        if let Ok(traits) = transform.GetAttributes() {
            println!("{name}: async {:?}", traits.GetUINT32(&MF_TRANSFORM_ASYNC).ok());
        }
        let kind = match native {
            Some(kind) => kind,
            None => {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_FLAC)?;
                kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, u32::from(packets[0][18]) << 12 | u32::from(packets[0][19]) << 4 | u32::from(packets[0][20]) >> 4)?;
                kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
                kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
                if !headers.is_empty() {
                    kind.SetBlob(&MF_MT_USER_DATA, headers)?;
                }
                kind
            }
        };
        println!("{name}: input {:?}", transform.SetInputType(0, &kind, 0));
        let mut index = 0;
        while let Ok(kind) = transform.GetOutputAvailableType(0, index) {
            println!("{name}: output {index} bits {:?} rate {:?} channels {:?}", kind.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE).ok(), kind.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).ok(), kind.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).ok());
            index += 1;
            if index > 8 { break; }
        }
        let output = transform.GetOutputAvailableType(0, 0)?;
        println!("{name}: set output {:?}", transform.SetOutputType(0, &output, 0));
        println!("{name}: stream info {:?}", transform.GetOutputStreamInfo(0));
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        let mut outputs = |when: &str| -> Result<()> {
            for _ in 0..5 {
                let traits = transform.GetOutputStreamInfo(0)?;
                let ours = if traits.dwFlags & 0x100 != 0 { None } else {
                    let ours = MFCreateSample()?;
                    ours.AddBuffer(&MFCreateMemoryBuffer(traits.cbSize.max(1 << 16))?)?;
                    Some(ours)
                };
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: std::mem::ManuallyDrop::new(ours), dwStatus: 0, pEvents: std::mem::ManuallyDrop::new(None) }];
                let mut status = 0;
                println!("{name}: {when} asks");
                let made = transform.ProcessOutput(0, &mut buffers, &mut status);
                let [buffer] = buffers;
                let length = buffer.pSample.as_ref().map(|sample| (sample.GetTotalLength().ok(), sample.GetSampleTime().ok()));
                println!("{name}: {when} output {made:?} {length:?} status {:?}", buffer.dwStatus);
                if made.is_err() { break; }
            }
            Ok(())
        };
        for (index, data) in packets[1..].iter().enumerate() {
            println!("{name}: gives {index}, {} bytes", data.len());
            println!("{name}: input {:?}", transform.ProcessInput(0, &sample(data, index as i64 * 100_000)?, 0));
            outputs("after input")?;
        }
        if drain {
            println!("{name}: end {:?}", transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0));
            println!("{name}: drain {:?}", transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0));
            outputs("after drain")?;
        }
        Ok(())
    }
}

#[test]
fn probe() {
    let packets = packets(include_bytes!("media/tone.flac"));
    println!("headers {:02x?}", packets[0]);
    unsafe {
        CoIncrementMTAUsage().unwrap();
        MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
        let path = std::env::temp_dir().join("tone.flac");
        std::fs::write(&path, packets.concat()).unwrap();
        match MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None) {
            Ok(reader) => {
                println!("native type:");
                show(&reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0).unwrap());
                for _ in 0..3 {
                    let (mut flags, mut time, mut sample) = (0, 0, None);
                    let read = reader.ReadSample(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample));
                    println!("read {read:?} flags {flags} time {time} length {:?}", sample.map(|sample: IMFSample| sample.GetTotalLength()));
                }
            }
            Err(error) => println!("no reader: {error:?}"),
        }
    }
    let all = packets[0].clone();
    for (name, headers) in [
        ("none", Vec::new()),
        ("streaminfo 34", all[8..42].to_vec()),
        ("block 38", all[4..42].to_vec()),
        ("flac 42", all[..42].to_vec()),
        ("all", all.clone()),
    ] {
        for drain in [false, true] {
            let packets = packets.clone();
            let headers = headers.clone();
            let (sender, receiver) = mpsc::channel();
            thread::spawn(move || {
                println!("{name} ended {:?}", unsafe { try_with(name, None, &headers, &packets, drain) });
                let _ = sender.send(());
            });
            println!("== {name} drain {drain}: {:?}", receiver.recv_timeout(Duration::from_secs(5)));
        }
    }
    let _: Option<IUnknownAlias> = None;
}
type IUnknownAlias = windows::core::IUnknown;
#[allow(unused)]
fn unused(kind: IMFMediaType) -> Result<windows::core::IUnknown> { kind.cast() }
