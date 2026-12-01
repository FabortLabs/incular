# Child semantics configuration delegates

The six unchanged registrations in
`widgets/semantics_child_configs_delegate_test.dart` passed. They
distinguish three destinations for a child configuration: merge upward,
join a separately emitted sibling group, or be omitted. The assignment
is by configuration instance, not label or tag equality. The original
duplicate cases reject both a repeated upward assignment and assigning
the same instance upward and into a sibling group.

## Validating the delegate result

Incular's result builder preserves both ordered result lists and
rejects a reused configuration instance before returning an arrangement.
Separately created configurations with identical labels are allowed.
Tags intended for children remain distinct from the configuration's
own node metadata, and cloned tags retain their identity.

Three focused builder tests and seven adjacent configuration and
detached-tree checks passed. These are partial comparisons for duplicate
validation only. The mounted widget delegate, publication of sibling
groups and omissions, and exact dirty-boundary behavior remain open.
