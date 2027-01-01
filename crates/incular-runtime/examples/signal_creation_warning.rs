//! A headless reproduction of the debug warning. Hoist the count outside the
//! Application builder to retain the user's state and remove the warning.
use incular_config::Constraints;
use incular_core::Size;
use incular_runtime::{Application, Signal};
use incular_widgets::{GestureDetector, SizedBox};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let refresh = Signal::new(0_u32);
    let mut runtime = Application::new({
        let refresh = refresh.clone();
        move |_| {
            let _ = refresh.get();
            // Intentionally wrong: the mounted callback holds this state,
            // but the next build creates a new count at the same source line.
            let count = Signal::new(0_u32);
            GestureDetector::new(SizedBox::square(20.))
                .on_tap(move || {
                    count.update(|n| *n += 1);
                })
                .into()
        }
    })?
    .into_runtime();

    let bounds = Constraints::tight(Size::new(100., 100.));
    runtime.run_frame(bounds)?;
    refresh.set(1);
    runtime.run_frame(bounds)?;
    Ok(())
}
