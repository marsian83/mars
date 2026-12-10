# mars-camera

Owns the cameras on the machine. Today that is the built-in camera's stream, its picture
settings (Settings > Camera), its effects and the camera key. The gate and the indicator are
design that has no code yet; their entries start with "Planned:".

## Words that exist today

**Camera**:
A real picture source: the built-in camera, a USB device (webcam or capture card), or a linked
phone or tablet (a mars-link Device that offers its camera). Apps see each camera once, under
its own name.
_Avoid_: source, device (for the picture source), System Camera

**Built-in camera**:
The laptop's own camera. On Intel IPU7 machines it is the camera Mars sets up and names
"Built-in Camera" to apps.
_Avoid_: webcam, internal camera

**Camera key**:
The keyboard key, Fn+F11, that switches the camera off and on. While it is off Settings >
Camera says "The camera is switched off. Fn+F11 switches it back on." and calls show "Camera
key off". The Settings switch is planned (see Gate).
_Avoid_: camera toggle, privacy switch

**Preset**:
A named set of picture settings on Settings > Camera (Natural, Warm, Extra warm, Cool...), one
of which is picked. Changing any setting afterwards shows "Edited from <preset>"; picking it
again goes back.
_Avoid_: profile, filter, theme

**Look** (Settings > Camera's group):
The colour and tone sliders under the Look header: saturation, contrast, brightness, skin tone
and sharpness. The same word as the shell's Saved look (the theme) but another thing.
_Avoid_: look alone outside the camera; effects

**Mirror**:
The switch that flips the picture left to right for every app.
_Avoid_: flip

**Frame rate**:
How many pictures a second the camera makes: Smooth (30) or Less grain (15). Fewer frames let
each take in more light.
_Avoid_: fps (in text for people)

**Noise reduction**:
The slider that averages the still parts of the picture over several frames, so grain
shrinks. It costs some processor time; Off at zero.
_Avoid_: denoise (the code word), grain removal

**Effects**:
One switch per camera: everything done to a camera's picture (the look, noise reduction, Auto
framing), on by default for the built-in camera and phones, off for USB devices.
_Avoid_: enhancements, filters, processing

**Auto framing**:
The effect that keeps the people in view centred by slowly panning and zooming a crop of the
picture every app gets (the preview shows it on its half with the look). A switch inside
Effects.
_Avoid_: follow me, framing (in text for people)

**Face finder**:
The small model Auto framing uses to find faces, a few times a second on a small copy of the
picture. Without it Auto framing is unavailable and the picture stays whole.
_Avoid_: face detector, AI, YuNet (the code's word)

**Usage**:
The Settings > Camera readout of what the camera stream costs: processor, memory and, where the
machine can tell, laptop power.
_Avoid_: stats, load

## Planned words (no code yet)

**Gate**:
Planned: the service, run as its own system user, that owns every camera device and is the only
way an app gets a camera's picture. It would make the camera key and the indicator true.
_Avoid_: proxy, broker

**Indicator**:
Planned: the camera icon on the bar, and on the lock screen, shown whenever any camera's
picture reaches an app. The light that cannot be hidden, for cameras without one.
_Avoid_: dot, LED, privacy dot
