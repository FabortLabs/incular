# Form validation accessibility announcements

All four selected pinned `widgets/form_test.dart` originals passed:
the two runtime expansions at registration :186, plus :401 and :457.
The native form, autocomplete, and editing announcement controls passed.

- **:186:** Explicit validation displays both errors. A view that
  advertises announcement support sends exactly one assertive message,
  the first non-empty error in registration order. A view that does not
  advertise support sends none, without suppressing either rendered
  error. The source's dynamically named registration is counted once.
- **:401:** Granular validation returns only the failing field, shows
  its error, and sends one assertive announcement to the mounted view
  with its text direction.
- **:457:** A malformed accessibility reply produces a structured
  report with the original message and validation-announcement context.
  The actual standard-message codec is used; the failure does not
  clear the error or mark the form valid.

A retained handle cannot announce after its form unmounts. These
paired cases use the non-iOS announcement path (the failure original
explicitly selects macOS). Flutter's separate one-second iOS delay
is not implemented or claimed by this comparison.
