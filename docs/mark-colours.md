# The mark: colours and geometry

The mark is a T in three pieces: the left arm, the right arm and the stem. The two arms are the inputs to a merge, and the stem is its result. The mark has one set of colours for light backgrounds and one set for dark backgrounds. The plate of the icon is `#F7F7F9`. In the dark appearance of the macOS icon, it is `#1F2430`. The wordmark is `#1F2430` on light and `#F2F3F5` on dark.

`script/gen-images.swift` holds these colours, as `onLight` and `onDark`. It writes all images from them: `swift script/gen-images.swift`.

## Colours

Graphite and signal: an almost black arm and a light grey arm, with a saturated green stem. The large difference in lightness makes the two arms easy to see as two shapes at 16 px.

| Theme | Left arm | Right arm | Stem |
|---|---|---|---|
| Light | `#2A2F3A` | `#A9B0BC` | `#00B140` |
| Dark | `#E4E7EC` | `#5A6170` | `#3EE07A` |

## Geometry

The mark is on a 256-unit grid. Each piece has a fill and a stroke in its own colour. The stroke has width 10 and round joins, which make the corners round.

| Piece | SVG path |
|---|---|
| Left arm | `M32 42H118V130L32 84Z` |
| Right arm | `M224 42H138V130L224 84Z` |
| Stem | `M98 142L128 158L158 142V214H98Z` |

The ink, with the stroke, is from x 27 to 229 and from y 37 to 219. The icon puts the mark at 80% scale, at the centre of a 256-unit plate with corner radius 56. The macOS icon follows the grid of Apple: the plate fills 824 of 1024 units, with corner radius 185.4.

`images/triad.icon` is in the format of Icon Composer. It holds the light and dark appearances of the macOS icon. It has one flat layer for each piece on the plate. Each layer has its light and its dark colour. macOS makes the tinted appearance from the layers. `triad.icns` holds only the light icon.

The name is always lowercase `triad`, in the wordmark and in all places where the logo shows it. The wordmark is Schibsted Grotesk SemiBold (600), with letter spacing −0.02 em. It is kerned and converted to outlines at 284 units, so no file must have the font. This is its outline, 596 units wide, with the origin on the baseline at the left edge:

```svg
<path fill="TEXT" d="M59.2 0Q45.6 0 37.6 -7.3Q29.5 -14.6 29.5 -27.3L29.5 -123.7L7.1 -123.7L7.1 -149.8L29.5 -149.8L29.5 -179.9L63.8 -187.9L63.8 -149.8L92.4 -149.8L92.4 -123.7L63.8 -123.7L63.8 -33.8Q63.8 -29.1 65.1 -27.6Q66.4 -26.1 70.7 -26.1L93.6 -26.1L93.6 0ZM118.7 0L118.7 -149.8L151.6 -149.8L151.6 -116.8L150.3 -120.9Q157.3 -137.1 170.3 -145.2Q183.3 -153.2 198 -153.2Q202.2 -153.2 206.4 -152.5Q210.6 -151.8 214.5 -150.2L211.5 -120.1Q203 -122.6 195 -122.6Q189 -122.6 181.7 -120.4Q174.5 -118.3 167.9 -112.5Q161.4 -106.6 157.2 -95.8Q153 -84.9 153 -67.5L153 0ZM234.4 0L234.4 -149.8L268.6 -149.8L268.6 0ZM251.4 -170.4Q240.7 -170.4 234 -177.2Q227.2 -184 227.2 -194.7Q227.2 -205.5 234 -212.2Q240.7 -219 251.4 -219Q262.2 -219 269 -212.2Q275.7 -205.5 275.7 -194.7Q275.7 -184 269 -177.2Q262.2 -170.4 251.4 -170.4ZM345.4 3.5Q330.9 3.5 319.2 -1.8Q307.6 -7.1 300.8 -17.1Q294 -27.2 294 -41.2Q294 -56.3 302.8 -67.6Q311.6 -78.9 328.9 -85.1Q346.1 -91.4 371.7 -91.4L394.1 -91.4L391.6 -88.1L391.6 -96.5Q391.6 -112.6 385.5 -120.8Q379.4 -129 365.3 -129Q351.8 -129 344.6 -121.9Q337.4 -114.8 336.3 -102.3L300.4 -109.1Q302.2 -121.5 310.4 -131.5Q318.7 -141.4 333 -147.4Q347.3 -153.4 367.4 -153.4Q386.5 -153.4 399.4 -146.9Q412.3 -140.3 418.7 -126.7Q425.2 -113 425.2 -91.4L425.2 -33.8Q425.2 -29.1 426.5 -27.6Q427.8 -26.1 432.1 -26.1L439.6 -26.1L439.6 0L421.7 0Q408.1 0 400.5 -7.3Q392.9 -14.6 392.9 -27.3L392.9 -35.8L398.7 -34.1Q396.8 -28.2 393 -21.6Q389.3 -15.1 383 -9.4Q376.8 -3.7 367.6 -0.1Q358.3 3.5 345.4 3.5ZM354.9 -21.4Q365.3 -21.4 373.7 -26.3Q382.1 -31.2 387 -41.4Q391.9 -51.6 391.9 -67.1L391.9 -69.6L372.2 -69.6Q356 -69.6 346.8 -65.4Q337.7 -61.2 333.9 -55Q330.2 -48.8 330.2 -42.7Q330.2 -37.4 332.6 -32.5Q335 -27.6 340.5 -24.5Q345.9 -21.4 354.9 -21.4ZM514.2 3.5Q495.8 3.5 481.8 -6Q467.9 -15.4 460.3 -33.1Q452.8 -50.8 452.8 -75.2Q452.8 -99.6 460.4 -117Q468 -134.5 482 -143.9Q495.9 -153.2 514.6 -153.2Q530.4 -153.2 544 -145.7Q557.6 -138.3 565.4 -120.8L561.8 -120.2L561.8 -208L596.2 -208L596.2 0L563.6 0L563.6 -30.5L564.1 -28.4Q557.2 -12.1 543.8 -4.3Q530.4 3.5 514.2 3.5ZM525.9 -23.2Q536.4 -23.2 544.9 -28.7Q553.3 -34.3 558.3 -45.7Q563.3 -57.1 563.3 -74.6Q563.3 -100.8 552.5 -113.7Q541.7 -126.6 526.1 -126.6Q509.8 -126.6 499.6 -112.9Q489.4 -99.3 489.4 -74.3Q489.4 -50.2 499.2 -36.7Q509.1 -23.2 525.9 -23.2Z"/>
```

In the logo, the wordmark is 38 units to the right of the ink of the mark, at scale 0.83. Its baseline is on the bottom edge of the ink (y 219). The viewBox of the logo is `27 37 734.68 186`: the ink and the wordmark, with 4 units below for the overshoot of the round letters.
