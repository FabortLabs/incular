//! What every system's code shares, against devices that the tests play.

use futures_util::FutureExt as _;
use incular_bluetooth::{
    self as bluetooth, Advertisement, BluetoothCapabilities, BluetoothRequest, Characteristic,
    ChosenDevice, Connection, ConnectionLink, ConnectionRequest, DeviceId, Disconnecting,
    OperationReply, Properties, ScanFilter, ScanSink, Uuid,
};
use incular_platform::device::{DeviceError, DeviceEvents, FakeHost};
use std::{
    future::Future,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

const HEART_RATE: Uuid = Uuid::short(0x180D);
const MEASUREMENT: Uuid = Uuid::short(0x2A37);
const CONTROL: Uuid = Uuid::short(0x2A39);
const COMPANY: u16 = 0x004C;

fn now<T>(future: impl Future<Output = T>) -> T {
    future.now_or_never().expect("the answer is there")
}

fn next<T>(events: &mut DeviceEvents<T>) -> Result<Option<T>, DeviceError> {
    now(events.try_next())
}

fn waits<T>(events: &mut DeviceEvents<T>) -> bool {
    events.try_next().now_or_never().is_none()
}

/// A scan and the host's end of it.
fn scan(filter: ScanFilter) -> (ScanSink, DeviceEvents<Advertisement>) {
    let sink = Arc::new(Mutex::new(None));
    let _radio = {
        let sink = sink.clone();
        bluetooth::fake(move |request| {
            if let BluetoothRequest::Scan { sink: new } = request {
                *sink.lock().unwrap() = Some(new);
            }
        })
    };
    let events = bluetooth::scan(filter);
    let sink = sink.lock().unwrap().take().expect("the scan started");
    (sink, events)
}

fn heard(id: &str) -> Advertisement {
    Advertisement::new(DeviceId::new(id))
}

#[test]
fn uuids_read_what_they_write() {
    let uuid = Uuid::from_u128(0x6E400001_B5A3_F393_E0A9_E50E24DCCA9E);
    assert_eq!(uuid.to_string().parse(), Ok(uuid));
    assert_eq!("0000180D".parse(), Ok(HEART_RATE));
    for wrong in [
        "",
        "180",
        "180G",
        "6e400001-b5a3-f393-e0a9-e50e24dcca9e0",
        "+80d",
    ] {
        assert!(wrong.parse::<Uuid>().is_err(), "{wrong}");
    }
}

#[test]
fn a_scan_adds_up_what_a_device_says_in_parts() {
    let filter = ScanFilter::new().service(HEART_RATE).name_prefix("Pulse");
    let (sink, mut events) = scan(filter);

    let mut first = heard("a");
    first.services = vec![HEART_RATE];
    first.rssi = Some(-60);
    sink.found(first);
    assert!(waits(&mut events), "it has no name yet");

    let mut second = heard("a");
    second.name = Some("Pulse 3".into());
    sink.found(second);
    let found = next(&mut events).unwrap().unwrap();
    assert_eq!(found.name.as_deref(), Some("Pulse 3"));
    assert_eq!(found.services, [HEART_RATE]);
    assert_eq!(found.rssi, Some(-60));
}

#[test]
fn a_scan_reports_news_only_unless_asked() {
    let mut advertisement = heard("a");
    advertisement.manufacturer_data = vec![(COMPANY, vec![1])];
    advertisement.name = Some("Thermometer".into());

    let (sink, mut events) = scan(ScanFilter::new().manufacturer(COMPANY));
    sink.found(advertisement.clone());
    assert!(next(&mut events).unwrap().is_some());
    let mut repeated = advertisement.clone();
    repeated.rssi = Some(-40);
    repeated.name = Some("Thermo".into());
    sink.found(repeated);
    assert!(waits(&mut events), "only the strength changed");
    advertisement.manufacturer_data[0].1 = vec![2];
    sink.found(advertisement.clone());
    let news = next(&mut events).unwrap().unwrap();
    assert_eq!(news.manufacturer_data, [(COMPANY, vec![2])]);
    assert_eq!(news.name.as_deref(), Some("Thermometer"));

    let (sink, mut events) = scan(ScanFilter::new().every_advertisement());
    sink.found(advertisement.clone());
    sink.found(advertisement);
    assert!(next(&mut events).unwrap().is_some());
    assert!(next(&mut events).unwrap().is_some());
}

#[test]
fn a_long_scan_forgets_devices_it_no_longer_hears() {
    let (sink, mut events) = scan(ScanFilter::new());
    for id in 0..5000 {
        sink.found(heard(&id.to_string()));
        sink.found(heard("here"));
        while !waits(&mut events) {}
    }
    sink.found(heard("0"));
    assert!(!waits(&mut events), "it is news again");
    sink.found(heard("here"));
    assert!(waits(&mut events), "it was heard all the time");
}

#[test]
fn dropping_a_scan_turns_the_radio_off() {
    let (sink, events) = scan(ScanFilter::new());
    let stopped = Arc::new(AtomicBool::new(false));
    let stop = {
        let stopped = stopped.clone();
        move || stopped.store(true, Ordering::Relaxed)
    };
    sink.on_stop(stop.clone());
    assert!(!sink.is_stopped());
    drop(events);
    assert!(stopped.swap(false, Ordering::Relaxed));
    assert!(sink.is_stopped());
    sink.found(heard("a"));
    sink.on_stop(stop);
    assert!(stopped.load(Ordering::Relaxed), "the host came too late");
}

#[test]
fn a_failed_scan_says_why_after_what_it_found() {
    let (sink, mut events) = scan(ScanFilter::new());
    sink.found(heard("a"));
    sink.fail(DeviceError::Unavailable);
    assert!(next(&mut events).unwrap().is_some());
    assert_eq!(next(&mut events), Err(DeviceError::Unavailable));
    assert_eq!(next(&mut events), Ok(None));
}

#[test]
fn a_test_can_play_a_browser() {
    let chosen = ChosenDevice {
        id: DeviceId::new("a"),
        name: None,
    };
    let answers = Mutex::new(vec![None, Some(chosen.clone())]);
    let _browser = bluetooth::fake(move |request| match request {
        BluetoothRequest::Capabilities { reply } => {
            reply.send(Ok(BluetoothCapabilities::new(false, true)));
        }
        BluetoothRequest::Choose { reply, .. } => {
            reply.send(Ok(answers.lock().unwrap().pop().unwrap()));
        }
        request => request.refuse(DeviceError::Unsupported),
    });
    let capabilities = bluetooth::capabilities();
    assert!(capabilities.choose.is_supported() && capabilities.connect.is_supported());
    assert!(!capabilities.scan.is_supported());
    assert_eq!(now(bluetooth::choose(ScanFilter::new())), Ok(Some(chosen)));
    assert_eq!(now(bluetooth::choose(ScanFilter::new())), Ok(None));
    let mut events = bluetooth::scan(ScanFilter::new());
    assert_eq!(next(&mut events), Err(DeviceError::Unsupported));
}

/// A heart rate monitor that leaves the answers to the test.
#[derive(Default)]
struct Monitor {
    link: Mutex<Option<ConnectionLink>>,
    /// What the device was asked, in words.
    log: Mutex<Vec<String>>,
    reads: Mutex<Vec<OperationReply<Vec<u8>>>>,
    /// The device is not disconnected while this is there.
    ending: Mutex<Option<Disconnecting>>,
}

impl Monitor {
    fn install(self: &Arc<Self>) -> FakeHost {
        let monitor = self.clone();
        bluetooth::fake(move |request| {
            let BluetoothRequest::Connect { reply, .. } = request else {
                return request.refuse(DeviceError::Unsupported);
            };
            let measurement = Characteristic::new(HEART_RATE, MEASUREMENT, Properties::NOTIFY);
            let control = Characteristic::new(
                HEART_RATE,
                CONTROL,
                Properties::READ | Properties::WRITE | Properties::WRITE_WITHOUT_RESPONSE,
            );
            reply.connected([measurement, control], 23, |link| {
                *monitor.link.lock().unwrap() = Some(link);
                let monitor = monitor.clone();
                move |request| monitor.answer(request)
            });
        })
    }

    fn answer(&self, request: ConnectionRequest) {
        let entry = match request {
            ConnectionRequest::Read { reply, .. } => {
                self.reads.lock().unwrap().push(reply);
                "read".into()
            }
            ConnectionRequest::Write {
                value,
                with_response,
                reply,
                ..
            } => {
                reply.send(Ok(()));
                format!("write {value:?} {with_response}")
            }
            ConnectionRequest::Notify { enabled, reply, .. } => {
                reply.send(Ok(()));
                format!("notify {enabled}")
            }
            ConnectionRequest::Disconnect(until_done) => {
                *self.ending.lock().unwrap() = Some(until_done);
                "disconnect".into()
            }
        };
        self.log.lock().unwrap().push(entry);
    }

    fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.lock().unwrap())
    }

    fn link(&self) -> ConnectionLink {
        self.link.lock().unwrap().clone().unwrap()
    }
}

fn connect(id: &str) -> Result<Connection, DeviceError> {
    now(bluetooth::connect(&DeviceId::new(id)))
}

#[test]
fn operations_run_one_after_another() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    let connection = connect("queue").unwrap();
    let control = connection.characteristic(HEART_RATE, CONTROL).unwrap();

    let read = connection.read(control);
    let written = connection.write(control, [1]);
    drop(connection.read(control));
    let sent = connection.write_without_response(control, vec![2]);
    assert_eq!(monitor.take_log(), ["read"]);

    let reply = monitor.reads.lock().unwrap().pop().unwrap();
    reply.send(Ok(vec![7]));
    assert_eq!(now(read), Ok(vec![7]));
    assert_eq!(now(written), Ok(()));
    assert_eq!(now(sent), Ok(()));
    // Nobody waited for the second read, so it never happened.
    assert_eq!(monitor.take_log(), ["write [1] true", "write [2] false"]);
}

#[test]
fn a_host_that_drops_an_operation_does_not_block_the_next() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    let connection = connect("dropped").unwrap();
    let control = connection.characteristic(HEART_RATE, CONTROL).unwrap();
    let read = connection.read(control);
    let written = connection.write(control, [1]);
    monitor.reads.lock().unwrap().clear();
    assert_eq!(now(read), Err(DeviceError::Stopped));
    assert_eq!(now(written), Ok(()));
}

#[test]
fn a_device_hears_of_the_first_subscription_and_the_last_end() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    let connection = connect("subscribe").unwrap();
    let measurement = connection.characteristic(HEART_RATE, MEASUREMENT).unwrap();

    let mut first = connection.subscribe(measurement);
    let mut second = connection.subscribe(measurement);
    monitor.link().changed(measurement, vec![72]);
    assert_eq!(next(&mut first), Ok(Some(vec![72])));
    assert_eq!(next(&mut second), Ok(Some(vec![72])));
    drop(first);
    assert_eq!(monitor.take_log(), ["notify true"]);
    drop(second);
    assert_eq!(monitor.take_log(), ["notify false"]);
}

#[test]
fn a_lost_device_ends_everything_and_can_be_connected_again() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    let connection = connect("lost").unwrap();
    assert_eq!(connect("lost").unwrap_err(), DeviceError::Busy);
    let control = connection.characteristic(HEART_RATE, CONTROL).unwrap();
    let measurement = connection.characteristic(HEART_RATE, MEASUREMENT).unwrap();
    let mut values = connection.subscribe(measurement);
    let read = connection.read(control);
    let waiting = connection.write(control, [1]);
    let mut disconnected = connection.disconnected();
    assert!((&mut disconnected).now_or_never().is_none());

    monitor.link().disconnected();
    monitor.reads.lock().unwrap().clear();
    assert_eq!(now(read), Err(DeviceError::Unavailable));
    assert_eq!(now(waiting), Err(DeviceError::Unavailable));
    assert_eq!(next(&mut values), Err(DeviceError::Unavailable));
    assert_eq!(now(disconnected), Ok(()));
    assert_eq!(now(connection.disconnected()), Ok(()));
    assert!(!connection.is_connected());
    assert_eq!(
        now(connection.write(control, [1])),
        Err(DeviceError::Unavailable)
    );

    let again = connect("lost").unwrap();
    monitor.take_log();
    drop(connection);
    assert!(monitor.take_log().is_empty(), "it was gone already");
    drop(again);
    assert_eq!(monitor.take_log(), ["disconnect"]);
}

#[test]
fn mistakes_are_refused_before_they_reach_the_device() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    let connection = connect("mistakes").unwrap();
    let control = connection.characteristic(HEART_RATE, CONTROL).unwrap();
    let measurement = connection.characteristic(HEART_RATE, MEASUREMENT).unwrap();
    let foreign = Characteristic::new(CONTROL, CONTROL, Properties::all());

    assert!(connection.characteristic(CONTROL, HEART_RATE).is_err());
    assert!(now(connection.read(measurement)).is_err());
    assert!(now(connection.read(foreign)).is_err());
    assert!(next(&mut connection.subscribe(control)).is_err());
    assert_eq!(connection.max_write_without_response(), 23);
    assert!(now(connection.write_without_response(control, [0; 24])).is_err());
    assert!(now(connection.write(control, [0; 513])).is_err());
    assert!(monitor.take_log().is_empty());
}

#[test]
fn a_connection_nobody_waits_for_is_closed() {
    let request = Arc::new(Mutex::new(None));
    let _radio = {
        let request = request.clone();
        bluetooth::fake(move |new| *request.lock().unwrap() = Some(new))
    };
    drop(bluetooth::connect(&DeviceId::new("late")));
    let Some(BluetoothRequest::Connect { reply, .. }) = request.lock().unwrap().take() else {
        panic!("a request to connect");
    };
    assert!(reply.is_abandoned());
    let closed = Arc::new(AtomicBool::new(false));
    reply.connected([], 0, |_| {
        let closed = closed.clone();
        move |request| {
            let is_end = matches!(request, ConnectionRequest::Disconnect(_));
            closed.store(is_end, Ordering::Relaxed);
        }
    });
    assert!(closed.load(Ordering::Relaxed));
}

#[test]
fn a_new_connection_waits_for_the_end_of_the_last() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    drop(connect("ending").unwrap());
    let mut next = bluetooth::connect(&DeviceId::new("ending"));
    assert!((&mut next).now_or_never().is_none());
    assert_eq!(connect("ending").unwrap_err(), DeviceError::Busy);
    // The device is disconnected now.
    monitor.ending.lock().unwrap().take();
    let next = now(next).unwrap();
    assert!(next.is_connected());
}

#[test]
fn an_attempt_that_the_app_gave_up_does_not_block_the_next() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let _radio = {
        let requests = requests.clone();
        bluetooth::fake(move |request| {
            if let BluetoothRequest::Connect { reply, .. } = request {
                requests.lock().unwrap().push(reply);
            }
        })
    };
    let device = DeviceId::new("again");
    drop(bluetooth::connect(&device));
    // Nor does one that waited.
    drop(bluetooth::connect(&device));
    let next = bluetooth::connect(&device);
    let given_up = requests.lock().unwrap().pop().unwrap();
    assert!(requests.lock().unwrap().is_empty());
    given_up.fail(DeviceError::Stopped);
    let reply = requests.lock().unwrap().pop().unwrap();
    reply.connected([], 0, |_| |_| {});
    assert!(now(next).is_ok());
}

#[test]
fn one_device_has_one_connection_however_its_id_is_written() {
    let monitor = Arc::new(Monitor::default());
    let _radio = monitor.install();
    for (saved, found) in [
        (
            "6E400001-B5A3-F393-E0A9-E50E24DCCA9E",
            "6e400001-b5a3-f393-e0a9-e50e24dcca9e",
        ),
        ("c0:ff:ee:00:00:01-random", "C0:FF:EE:00:00:01-random"),
    ] {
        let connection = connect(saved).unwrap();
        assert_eq!(connection.device().as_str(), found);
        assert_eq!(connect(found).unwrap_err(), DeviceError::Busy);
    }
    // A browser's ids mean something else in another case.
    let connection = connect("aBcDeFgHiJkLmNoPqRsTuA==").unwrap();
    assert_eq!(connection.device().as_str(), "aBcDeFgHiJkLmNoPqRsTuA==");
}
