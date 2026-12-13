# Preview host theme inputs

Seven exact pinned scaffold registrations passed: `ide_theme_test.dart`
:14, :27, :40 and :49, and `theme_test.dart` :16, :34 and :52. The
IDE query keeps its original parameters but only the foreground,
background, and theme keys affect the neutral preview inputs. Missing
and invalid colors are independent of the chosen mode. Only exact
`light` opts out of the dark default.

The surface resolver accepts an override only when its RGB luminance
fits the selected mode; it preserves the supplied alpha. A matching
white or black surface is accepted and orange is rejected in either
mode. The no-override fallback is supplied by the host, not copied from
the Flutter design system. An authored pinned probe verifies encoded
CSS hash prefixes, shorthand and full alpha, and the adjacent 8-bit
gray levels straddling both 0.12 and 0.88. Eight focused and eight
adjacent preview-composition tests passed.

## IDE colors in the generated browser gallery

The generated WebGPU host now reads the three reserved URL inputs and
uses the existing neutral theme resolver. A matching background is
painted behind the gallery; an unsuitable color uses a neutral surface
for that mode. A transparent supplied color still composites over that
mode's neutral surface. The dark chrome uses contrasting label and
editor colors without changing the previewed widget's inherited text
style or platform brightness. Foreground input remains available as
typed theme data, not an automatic recolor of the preview. With none
of the reserved keys, the existing browser appearance is unchanged.

The browser baseline compiled and rendered the preview but ignored the
light surface parameter. In the fixed CLI-launched Chromium test,
the same tab visits a valid light surface, a valid dark surface, and
an orange override rejected in dark mode. Their actual WebGPU
surface pixels match the expected colors, and each factory paints all
680 card pixels while reading the theme metadata. A mounted native
test changes the gallery chrome, checks its painted labels, and
verifies that the user's text retains its paint color and element.

This exercises the browser path for the already paired host-theme
inputs. It does not add an original registration or claim the
Material/Cupertino scaffold palettes are implemented.
