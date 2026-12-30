use super::support::{unpacked, use_inter, widget};
use incular_config::EdgeInsets;
use incular_core::{Color, Size};
use incular_pdf::{Document, PageFormat, PageNumber, PdfError};
use incular_runtime::Runtime;
use incular_widgets::{Builder, Container, SizedBox, Text, Widget};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn block(height: f32) -> Widget {
    SizedBox::new().height(height).into()
}

fn page_count(format: PageFormat, heights: &[f32]) -> usize {
    Document::new("Flow")
        .flow(format, heights.iter().map(|height| block(*height)))
        .build()
        .expect("the document is valid")
        .page_count()
}

#[test]
fn paper_is_measured_in_logical_pixels() {
    assert_eq!(PageFormat::LETTER.size(), Size::new(816., 1056.));
    let a4 = PageFormat::A4.landscape().margin(EdgeInsets::all(10.));
    assert!(a4.size().width > a4.size().height);
    assert_eq!(a4.landscape(), a4);
    assert_eq!(a4.content_size().width, a4.size().width - 20.);
    // 210 mm are 595.28 points.
    assert!(unpacked(&widget(block(1.))).contains("/MediaBox[0 0 419.5"));
}

#[test]
fn a_document_names_itself() {
    let pdf = Document::new("Invoice 42")
        .author("Ada")
        .language("en-GB")
        .page(PageFormat::A4, block(1.))
        .build()
        .expect("the document is valid");
    assert_eq!(pdf.title(), "Invoice 42");
    assert_eq!(pdf.page_count(), 1);
    assert!(pdf.bytes().starts_with(b"%PDF-"));
    let text = unpacked(&pdf);
    assert!(text.contains("Invoice 42") && text.contains("Ada") && text.contains("en-GB"));
}

#[test]
fn the_same_document_gives_the_same_file() {
    let build = || widget(Container::new().color(Color::BLACK).child(block(20.)));
    assert_eq!(build(), build());
}

#[test]
fn blocks_that_do_not_fit_move_to_the_next_page() {
    let format = PageFormat::new(Size::new(200., 100.)).margin(EdgeInsets::ZERO);
    assert_eq!(page_count(format, &[]), 1);
    assert_eq!(page_count(format, &[50., 50.]), 1);
    assert_eq!(page_count(format, &[50., 51.]), 2);
    assert_eq!(page_count(format, &[60., 60., 60.]), 3);
    // Taller than a page: cut, and what follows shares its last one.
    assert_eq!(page_count(format, &[250., 40.]), 3);
    assert_eq!(page_count(format, &[250., 60.]), 4);
    assert_eq!(page_count(format, &[200.]), 2);
    assert_eq!(page_count(format, &[10., 200.]), 3);
}

#[test]
fn headers_and_footers_count_all_pages_and_take_their_room() {
    let format = PageFormat::new(Size::new(200., 100.)).margin(EdgeInsets::ZERO);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let numbers = seen.clone();
    let pdf = Document::new("Numbered")
        .header(move |page: PageNumber| {
            numbers.borrow_mut().push((page.number, page.total));
            block(20.)
        })
        .footer(|_| block(30.))
        .flow(format, [block(50.), block(1.)])
        .build()
        .expect("the document is valid");
    assert_eq!(pdf.page_count(), 2);
    assert!(seen.borrow().ends_with(&[(1, 2), (2, 2)]));
}

#[test]
fn a_wrapper_goes_around_every_widget() {
    let count = Rc::new(RefCell::new(0));
    let wrapped = count.clone();
    Document::new("Wrapped")
        .wrap(move |widget| {
            *wrapped.borrow_mut() += 1;
            widget
        })
        .page(PageFormat::A5, block(1.))
        .flow(PageFormat::A5, [block(1.), block(1.)])
        .build()
        .expect("the document is valid");
    assert_eq!(*count.borrow(), 3);
}

#[test]
fn impossible_documents_are_errors() {
    assert!(matches!(
        Document::new("Empty").build(),
        Err(PdfError::Empty)
    ));
    let no_room = PageFormat::new(Size::new(90., 90.));
    assert!(matches!(
        Document::new("Tiny").page(no_room, block(1.)).build(),
        Err(PdfError::PageTooSmall)
    ));
    for (width, height) in [(f32::INFINITY, 90.), (f32::NAN, 90.), (200., f32::NAN)] {
        let endless = PageFormat::inches(width, height);
        assert!(matches!(
            Document::new("Endless").flow(endless, [block(1.)]).build(),
            Err(PdfError::PageFormat)
        ));
    }
    let roll = PageFormat::millimeters(80., f32::INFINITY);
    assert!(matches!(
        Document::new("Roll").page(roll, block(1.)).build(),
        Err(PdfError::PageFormat)
    ));
    let band = Document::new("Band")
        .header(|_| block(5000.))
        .page(PageFormat::A4, block(1.));
    assert!(matches!(band.build(), Err(PdfError::PageTooSmall)));
}

/// An app exports from an event handler, or even while it builds.
#[test]
fn a_document_can_be_built_inside_a_running_app() {
    use_inter();
    let made = Rc::new(RefCell::new(None));
    let result = made.clone();
    let app = Builder::new(move |_| {
        *result.borrow_mut() = Some(widget(Text::new("Inside")));
        block(10.)
    });
    let mut runtime = Runtime::new(app.into()).expect("the app is valid");
    runtime
        .run_frame(incular_config::Constraints::tight(Size::new(100., 100.)))
        .expect("the app draws after the export");
    let made = made.borrow();
    assert!(unpacked(made.as_ref().expect("the document was built")).contains("/ToUnicode"));
}

#[test]
fn an_endless_roll_ends_after_its_last_block() {
    let format = PageFormat::inches(1., f32::INFINITY).margin(EdgeInsets::all(10.));
    let receipt = Document::new("Receipt")
        .header(|_| block(20.))
        .flow(format, (0..50).map(|_| block(30.)))
        .build()
        .expect("the document is valid");
    assert_eq!(receipt.page_count(), 1);
    // 1540 pixels are 1155 points.
    assert!(unpacked(&receipt).contains("/MediaBox[0 0 72 1155]"));
}

#[test]
fn bands_of_different_heights_keep_their_room() {
    let format = PageFormat::new(Size::new(200., 100.)).margin(EdgeInsets::ZERO);
    let count = |header: fn(PageNumber) -> f32, blocks: usize| {
        Document::new("Letter")
            .header(move |page| block(header(page)))
            .flow(format, (0..blocks).map(|_| block(20.)))
            .build()
            .expect("the document is valid")
            .page_count()
    };
    // One block beside the letterhead, then five on each page.
    let letterhead: fn(PageNumber) -> f32 = |page| if page.number == 1 { 80. } else { 0. };
    assert_eq!(count(letterhead, 6), 2);
    assert_eq!(count(letterhead, 7), 3);
    // The sum fits beside no more than one block of the last page.
    let sum: fn(PageNumber) -> f32 = |page| if page.number == page.total { 80. } else { 0. };
    assert_eq!(count(sum, 6), 2);
    // Five fill a page without the sum, which then has one of its own.
    assert_eq!(count(sum, 5), 2);
}

#[test]
fn a_block_over_several_pages_is_written_once() {
    use_inter();
    let lines: Vec<String> = (0..60).map(|line| format!("line {line}")).collect();
    let pdf = Document::new("Long")
        .flow(PageFormat::A5.landscape(), [Text::new(lines.join("\n"))])
        .build()
        .expect("the document is valid");
    let pages = pdf.page_count();
    assert!(pages >= 2, "{pages}");
    // A page may end within a line, which is then on both.
    let written = unpacked(&pdf).matches("]TJ").count();
    assert!((60..60 + pages).contains(&written), "{written} lines");
}

/// The app's own callbacks wait for the app's frame, and its animations do
/// not make the document take longer.
#[test]
fn a_document_runs_no_frame_of_the_app() {
    use incular_animation::{Ticker, scheduler};
    let called = Rc::new(Cell::new(0));
    let count = called.clone();
    scheduler::add_post_frame_callback(move |_| count.set(count.get() + 1));
    let ticks = Rc::new(Cell::new(0));
    let count = ticks.clone();
    let ticker = Ticker::new(move |_| count.set(count.get() + 1));
    let _running = ticker.start();
    let builds = Rc::new(Cell::new(0));
    let count = builds.clone();
    let late = Rc::new(RefCell::new(None));
    let started = late.clone();
    widget(Builder::new(move |_| {
        count.set(count.get() + 1);
        // An animation of the app may start in here and has to go on.
        started.borrow_mut().get_or_insert_with(|| {
            let ticker = Ticker::new(|_| {});
            drop(ticker.start());
            ticker
        });
        block(10.)
    }));
    assert_eq!((called.get(), ticks.get(), builds.get()), (0, 0, 1));
    assert_eq!(scheduler::transient_callback_count(), 2);
    let now = incular_core::time::Instant::now();
    scheduler::begin_frame(now);
    scheduler::end_frame(now);
    assert_eq!((called.get(), ticks.get()), (1, 1));
}

/// A callback for every frame is still waiting after the document's last one.
/// It is dropped then, and what it holds may use the scheduler.
#[test]
fn callbacks_left_behind_may_stop_their_animations() {
    use incular_animation::{Ticker, scheduler};
    fn every_frame(held: (Ticker, Rc<()>)) {
        scheduler::schedule_frame_callback(move |_| {
            assert!(held.0.is_active());
            every_frame(held);
        });
    }
    let alive = Rc::new(());
    let held = alive.clone();
    widget(Builder::new(move |_| {
        let ticker = Ticker::new(|_| {});
        drop(ticker.start());
        every_frame((ticker, held.clone()));
        block(10.)
    }));
    assert_eq!(Rc::strong_count(&alive), 1, "nothing is left");
    assert_eq!(scheduler::transient_callback_count(), 0);
}
