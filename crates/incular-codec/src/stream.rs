//! What the four streams have in common, and a stream for lists.

use crate::{Feed, pipe::Input};
use futures_core::Stream;
use incular_platform::device::DeviceError;
use std::{
    fmt,
    marker::PhantomData,
    pin::Pin,
    task::{Context, Poll},
};

/// A stream type around a [`Pipe`](crate::pipe::Pipe).
macro_rules! codec_stream {
    (
        $(#[$about:meta])*
        $name:ident $({ $($field:ident: $kind:ty),* })?: $input:ty => $output:ty
    ) => {
        $(#[$about])*
        #[must_use = "nothing happens until it is read"]
        pub struct $name {
            pipe: $crate::pipe::Pipe<$input, $output>,
            $($($field: $kind,)*)?
        }

        impl $name {
            /// Waits for the next one. `None` means that there are no more.
            ///
            /// # Errors
            ///
            /// Why it stopped, once. `None` follows.
            pub async fn try_next(
                &mut self,
            ) -> Result<Option<$output>, ::incular_platform::device::DeviceError> {
                ::std::future::poll_fn(|context| self.pipe.poll_next(context))
                    .await
                    .transpose()
            }

            /// How often something was left out: a damaged packet with what
            /// depends on it, or what the system refused while the app was in
            /// the background.
            ///
            /// The stream goes on meanwhile. At its end an error comes in place
            /// of `None` if this is not 0, so that nobody takes a part for the
            /// whole.
            #[must_use]
            pub const fn lost(&self) -> u64 {
                self.pipe.lost()
            }

            /// Takes no more input, and lets go of the stream it came from. What
            /// went in still comes out, before the `None`.
            ///
            /// This is how to stop without losing the last moments. Dropping it
            /// throws them away.
            pub fn finish(&mut self) {
                self.pipe.finish();
            }
        }

        impl ::futures_core::Stream for $name {
            type Item = Result<$output, ::incular_platform::device::DeviceError>;

            fn poll_next(
                mut self: ::std::pin::Pin<&mut Self>,
                context: &mut ::std::task::Context<'_>,
            ) -> ::std::task::Poll<Option<Self::Item>> {
                self.pipe.poll_next(context)
            }
        }

        impl ::std::fmt::Debug for $name {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter.write_str(stringify!($name))
            }
        }
    };
}
pub(crate) use codec_stream;

/// The app's stream, whose items become results.
struct Fed<T, S>(Pin<Box<S>>, PhantomData<fn() -> T>);

impl<T, S: Stream<Item: Feed<T>>> Stream for Fed<T, S> {
    type Item = Result<T, DeviceError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let next = self.0.as_mut().poll_next(context);
        next.map(|item| item.map(Feed::feed))
    }
}

pub(crate) fn input<T, S>(stream: S) -> Input<T>
where
    S: Stream<Item: Feed<T>> + Send + 'static,
    T: 'static,
{
    Box::pin(Fed(Box::pin(stream), PhantomData))
}

/// A stream of what is there already, from [`from_iter`].
#[derive(Clone)]
pub struct FromIter<I>(I);

/// Makes a list or an iterator the input of an encoder or a decoder.
pub fn from_iter<I: IntoIterator>(items: I) -> FromIter<I::IntoIter> {
    FromIter(items.into_iter())
}

impl<I> Unpin for FromIter<I> {}

impl<I: Iterator> Stream for FromIter<I> {
    type Item = I::Item;

    fn poll_next(mut self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<Option<I::Item>> {
        Poll::Ready(self.0.next())
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl<I> fmt::Debug for FromIter<I> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FromIter")
    }
}
