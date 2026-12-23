//! A shared pointer that carries one flag without growing.

use std::{marker::PhantomData, mem::ManuallyDrop, ops::Deref, ptr::NonNull, rc::Rc};

/// An `Rc<T>` and a `bool` in the space of a pointer. The flag belongs to the
/// handle, not to the shared value, and a clone keeps it.
pub(crate) struct FlaggedRc<T> {
    /// From [`Rc::into_raw`], with the flag in the lowest address bit.
    tagged: NonNull<T>,
    _owns: PhantomData<Rc<T>>,
}

impl<T> FlaggedRc<T> {
    const LOWEST_ADDRESS_BIT_IS_FREE: () = assert!(align_of::<T>() >= 2);

    pub(crate) fn new(shared: Rc<T>, flag: bool) -> Self {
        let () = Self::LOWEST_ADDRESS_BIT_IS_FREE;
        let tagged = Rc::into_raw(shared).map_addr(|address| address | usize::from(flag));
        Self {
            // SAFETY: `Rc::into_raw` is never null, and setting a bit of the
            // address keeps it so.
            tagged: unsafe { NonNull::new_unchecked(tagged.cast_mut()) },
            _owns: PhantomData,
        }
    }

    pub(crate) fn flag(&self) -> bool {
        self.tagged.addr().get() & 1 != 0
    }

    /// The same shared value under a handle with this `flag`.
    pub(crate) fn with_flag(&self, flag: bool) -> Self {
        Self::new(Rc::clone(&self.shared()), flag)
    }

    pub(crate) fn ptr_eq(&self, other: &Self) -> bool {
        self.pointer() == other.pointer()
    }

    pub(crate) fn strong_count(&self) -> usize {
        Rc::strong_count(&self.shared())
    }

    /// What `Rc::into_raw` returned.
    fn pointer(&self) -> *const T {
        self.tagged
            .as_ptr()
            .cast_const()
            .map_addr(|address| address & !1)
    }

    /// The count this handle holds, lent out as an `Rc`.
    fn shared(&self) -> ManuallyDrop<Rc<T>> {
        // SAFETY: the pointer came from `Rc::into_raw`, and this handle keeps
        // its count until it drops. `ManuallyDrop` leaves that count alone.
        ManuallyDrop::new(unsafe { Rc::from_raw(self.pointer()) })
    }
}

impl<T> Deref for FlaggedRc<T> {
    type Target = T;

    fn deref(&self) -> &T {
        // SAFETY: the count this handle holds keeps the value alive for as
        // long as `self` is borrowed, and an `Rc` hands out shared access only.
        unsafe { &*self.pointer() }
    }
}

impl<T> Clone for FlaggedRc<T> {
    fn clone(&self) -> Self {
        self.with_flag(self.flag())
    }
}

impl<T> Drop for FlaggedRc<T> {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `Rc::into_raw`, whose count this
        // handle owns and gives back once, here.
        drop(unsafe { Rc::from_raw(self.pointer()) });
    }
}
