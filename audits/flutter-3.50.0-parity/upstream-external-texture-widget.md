# External texture widget

All four unchanged `widgets/texture_test.dart` originals passed on
pinned Flutter. They verify that ID 1 and the freeze or filter option
reach the mounted TextureBox and the emitted TextureLayer. Flutter's
default is FilterQuality.low; explicit FilterQuality.none is forwarded
without being changed to that default. These cases inspect layer
configuration, not sample real video pixels.

Incular has no corresponding view-scoped external texture registry,
retained TextureBox, or TextureLayer that updates and freezes a
host-owned input frame. Retained WGPU image filters and host-owned
platform view placements are not substitutes for that contract.
The four cases remain reference-only; the renderer stays WGPU.
