//! Reads advertisements as they come from the air: fields of a length, a type
//! and data, by the Supplement to the Bluetooth Core Specification.

use crate::{Advertisement, DeviceId, Uuid};

pub(crate) fn advertisement(id: DeviceId, rssi: i16, record: &[u8]) -> Advertisement {
    let mut advertisement = Advertisement::new(id);
    advertisement.rssi = Some(rssi);
    let mut rest = record;
    while let Some((&length, following)) = rest.split_first() {
        // Zeros fill the end.
        let Some((field, following)) = following.split_at_checked(length.into()) else {
            break;
        };
        rest = following;
        if let Some((&kind, data)) = field.split_first() {
            add(&mut advertisement, kind, data);
        }
    }
    advertisement
}

fn add(advertisement: &mut Advertisement, kind: u8, data: &[u8]) {
    match kind {
        0x02 | 0x03 => add_services(advertisement, data, 2),
        0x04 | 0x05 => add_services(advertisement, data, 4),
        0x06 | 0x07 => add_services(advertisement, data, 16),
        // The shortened name, unless the whole one was there.
        0x08 if advertisement.name.is_some() => {}
        0x08 | 0x09 => advertisement.name = Some(String::from_utf8_lossy(data).into_owned()),
        0x0A => {
            advertisement.tx_power = data
                .first()
                .map(|power| i16::from(i8::from_le_bytes([*power])));
        }
        0x16 => add_service_data(advertisement, data, 2),
        0x20 => add_service_data(advertisement, data, 4),
        0x21 => add_service_data(advertisement, data, 16),
        0xFF => {
            if let Some((company, data)) = data.split_first_chunk() {
                let company = u16::from_le_bytes(*company);
                advertisement
                    .manufacturer_data
                    .push((company, data.to_vec()));
            }
        }
        _ => {}
    }
}

fn add_services(advertisement: &mut Advertisement, data: &[u8], size: usize) {
    advertisement
        .services
        .extend(data.chunks_exact(size).map(uuid));
}

fn add_service_data(advertisement: &mut Advertisement, data: &[u8], size: usize) {
    if let Some((service, data)) = data.split_at_checked(size) {
        advertisement
            .service_data
            .push((uuid(service), data.to_vec()));
    }
}

/// `bytes` are 2, 4 or 16, the last one first.
fn uuid(bytes: &[u8]) -> Uuid {
    let number = bytes
        .iter()
        .rev()
        .fold(0, |number, byte| number << 8 | u128::from(*byte));
    match u32::try_from(number) {
        Ok(number) if bytes.len() < 16 => Uuid::short(number),
        _ => Uuid::from_u128(number),
    }
}
