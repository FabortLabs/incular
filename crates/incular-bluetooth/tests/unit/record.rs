use crate::{Advertisement, DeviceId, Uuid, record::advertisement};

const UART: Uuid = Uuid::from_u128(0x6E400001_B5A3_F393_E0A9_E50E24DCCA9E);

fn read(record: &[u8]) -> Advertisement {
    advertisement(DeviceId::new("a"), -50, record)
}

#[test]
fn reads_every_field() {
    let mut record = vec![2, 0x01, 0x06];
    record.extend([5, 0x03, 0x0D, 0x18, 0x0F, 0x18]);
    record.extend([17, 0x07]);
    record.extend(UART.as_u128().to_le_bytes());
    record.extend([4, 0x08, b'P', b'u', b'l']);
    record.extend([6, 0x09, b'P', b'u', b'l', b's', b'e']);
    record.extend([2, 0x0A, 0xFC]);
    record.extend([4, 0x16, 0x0F, 0x18, 99]);
    record.extend([5, 0xFF, 0x4C, 0x00, 1, 2]);
    record.extend([0; 10]);

    let read = read(&record);
    assert_eq!(
        read.services,
        [Uuid::short(0x180D), Uuid::short(0x180F), UART]
    );
    assert_eq!(read.name.as_deref(), Some("Pulse"));
    assert_eq!(read.rssi, Some(-50));
    assert_eq!(read.tx_power, Some(-4));
    assert_eq!(read.service_data, [(Uuid::short(0x180F), vec![99])]);
    assert_eq!(read.manufacturer_data, [(0x004C, vec![1, 2])]);
}

/// Anyone may send anything.
#[test]
fn takes_any_bytes() {
    for record in [
        &[][..],
        &[0],
        &[1],
        &[1, 0xFF],
        &[2, 0xFF, 1],
        &[2, 0x16, 1],
        &[4, 0x03, 0x0D, 0x18, 0x0F],
        &[1, 0x0A],
        &[200, 0x09, b'P'],
        &[3, 0x09, 0xFF, 0xFE],
    ] {
        read(record);
    }
    assert_eq!(read(&[200, 0x09, b'P']).name, None);
}
