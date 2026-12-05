# Replaying a Canvas picture

A Flutter picture is replayed twice at different offsets inside
a caller-owned clip. The recorded picture clears a narrow local
region and paints a red mark. Each replay clears pixels already
painted blue by the caller, rather than clearing an isolated
transparent layer. The clip and transform from one replay do not
leak into the next, or into the green mark drawn after restore.

Incular replays a balanced Canvas display list under the caller's
current state without an extra layer. The original recording can
be released once both replays have been recorded. The authored
pinned Flutter test and required Vulkan capture agree at every
pixel of the 16×12 scene. The three neighboring wgpu tests also
passed. There is no additional original registration credit.
