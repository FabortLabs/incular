# Bounded reactive rebuild work

A pre-existing performance test called one application root builder a
three-subscriber fixture and expected at most four rebuilds. A temporary
trace measured the actual five: hosted ConstrainedBox, Flex, and the
three changed Text leaves. The second scale also reused the first
scale's signal and assigned the same value, which does not invalidate
it. No cold siblings rebuild; this fixture does reconstruct the root's
child descriptors, so it is not proof of constant reconciliation work.

The root case now independently changes the signal at 1,000 and
10,000 children and verifies exactly one subscriber, one scheduled
element update and five rebuilt descriptors. A separate mounted test
registers three independent leaf builders and verifies exactly three
subscriptions, calls, updates and rebuilds at both scales. Their render
objects survive. The small number of empty-list reconciliation calls
is bounded; there are no sibling matches or reused child entries.
All 12 focused structural performance tests passed. No product code
or upstream registration count changes in this test correction.
